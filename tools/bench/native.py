#!/usr/bin/env python3
"""Benchmark/soak test de uma instância nativa isolada do Rustyfin (Python 3.8+, POSIX)."""
import argparse
from collections import deque
import hashlib
from http.client import HTTPException
import json
import math
import os
from pathlib import Path
import platform
import shutil
import signal
import socket
import statistics
import subprocess
import tempfile
import threading
import time
from urllib.error import HTTPError, URLError
from urllib.parse import urlencode, urlsplit
from urllib.request import HTTPRedirectHandler, ProxyHandler, Request, build_opener
import uuid


AUTH = 'MediaBrowser Client="RustyfinBench", Device="Bench", DeviceId="native-bench", Version="1"'
MEDIA_LIMIT = 8 * 1024 * 1024
RESOURCE_FIELDS = ("rssBytes", "cpuPercent", "diskFreeBytes", "regenerableCacheBytes", "trickplayBytes")
WINDOW = 2048


class BenchError(Exception):
    pass


def require(ok, message):
    if not ok:
        raise BenchError(message)


class Metric:
    """Totais integrais, percentis da janela mais recente (memória limitada)."""
    def __init__(self):
        self.count = 0
        self.total = 0
        self.first = self.last = self.low = self.high = None
        self.window = deque(maxlen=WINDOW)

    def add(self, value):
        if not isinstance(value, (int, float)) or isinstance(value, bool) or not math.isfinite(value):
            return
        if self.count == 0:
            self.first = self.low = self.high = value
        self.count += 1
        self.total += value
        self.last = value
        self.low = min(self.low, value)
        self.high = max(self.high, value)
        self.window.append(value)

    def report(self):
        data = sorted(self.window)
        return {"count": self.count, "first": self.first, "last": self.last,
                "min": self.low, "max": self.high,
                "mean": self.total / self.count if self.count else None,
                "p50_recent": statistics.median(data) if data else None,
                "p95_recent": data[math.ceil(0.95 * len(data)) - 1] if data else None,
                "percentile_samples": len(data)}


class NoRedirect(HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        return None


class Http:
    def __init__(self, port):
        self.base = f"http://127.0.0.1:{port}"
        self.token = None
        self.opener = build_opener(ProxyHandler({}), NoRedirect())

    def request(self, label, path, expected=200, body=None, headers=None,
                *, limit=MEDIA_LIMIT, collect=True, timeout=45):
        # Não segue URL de outra origem nem redirecionamento, inclusive em playlists.
        parsed = urlsplit(path)
        require(path.startswith("/") and not path.startswith("//")
                and not parsed.scheme and not parsed.netloc, "URL fora do servidor de teste")
        auth = AUTH + (f', Token="{self.token}"' if self.token else "")
        h = {"Authorization": auth, **(headers or {})}
        if body is not None:
            h["Content-Type"] = "application/json"
        data = None if body is None else json.dumps(body).encode()
        req = Request(self.base + path, data=data, headers=h)
        t0 = time.monotonic()
        try:
            with self.opener.open(req, timeout=timeout) as response:
                require(response.status == expected, f"{label}: HTTP {response.status}")
                got = 0
                chunks = []
                while True:
                    chunk = response.read(min(65536, limit + 1 - got))
                    if not chunk:
                        break
                    got += len(chunk)
                    require(got <= limit, f"{label}: resposta excede limite")
                    if collect:
                        chunks.append(chunk)
                return response.headers, b"".join(chunks) if collect else got, (
                    time.monotonic() - t0) * 1000
        except HTTPError as error:
            error.close()
            raise BenchError(f"{label}: HTTP {error.code}") from None
        except (OSError, URLError, HTTPException) as error:
            # Não inclui URLs, cabeçalhos ou tokens na saída.
            raise BenchError(f"{label}: {type(error).__name__}") from None

    def object(self, label, path, body=None, *, timeout=5):
        _, data, _ = self.request(label, path, body=body, limit=1024 * 1024, timeout=timeout)
        try:
            return json.loads(data)
        except ValueError:
            raise BenchError(f"{label}: JSON inválido") from None


def digest(path):
    sha = hashlib.sha256()
    with path.open("rb") as handle:
        while True:
            chunk = handle.read(1024 * 1024)
            if not chunk:
                return sha.hexdigest()
            sha.update(chunk)


def make_fixture(ffmpeg, media):
    """12 s, vídeo sintético, AAC silencioso, keyframes a cada 2 s; sem arquivos pessoais."""
    media.mkdir()
    clip = media / "Benchmark (2020).mp4"
    subprocess.run([ffmpeg, "-nostdin", "-v", "error", "-y",
                    "-f", "lavfi", "-i", "testsrc2=size=320x180:rate=24",
                    "-f", "lavfi", "-i", "anullsrc=channel_layout=stereo:sample_rate=48000",
                    "-t", "12", "-c:v", "libx264", "-threads", "1", "-preset", "veryfast",
                    "-pix_fmt", "yuv420p", "-g", "48", "-keyint_min", "48", "-sc_threshold", "0",
                    "-c:a", "aac", "-movflags", "+faststart", str(clip)],
                   check=True, timeout=60)
    require(0 < clip.stat().st_size < MEDIA_LIMIT, "tamanho inesperado da mídia sintética")
    return clip


def isolated_env(root, port, ffmpeg, ffprobe, direct_only, server_id):
    env = {k: v for k, v in os.environ.items() if not (
        k.startswith("RUSTYFIN_") or k.startswith("OPENSUBTITLES_")
        or k in ("TMDB_API_KEY", "DATABASE_URL", "TOKIO_WORKER_THREADS", "RUST_LOG"))}
    env.update(RUSTYFIN_HOST="127.0.0.1", RUSTYFIN_PORT=str(port),
               RUSTYFIN_SERVER_ID=server_id,
               RUSTYFIN_DATA_DIR=str(root / "data"), RUSTYFIN_MEDIA_DIRS=str(root / "media"),
               RUSTYFIN_FFMPEG=ffmpeg, RUSTYFIN_FFPROBE=ffprobe,
               RUSTYFIN_VIDEO_ENCODER="libx264", RUSTYFIN_MAX_TRANSCODES="2",
               RUSTYFIN_DISCOVERY="0", RUSTYFIN_WATCH="0", RUSTYFIN_SCAN_INTERVAL_SECS="0",
               RUSTYFIN_ANILIST="0", RUSTYFIN_TRICKPLAY="0", RUST_LOG="warn",
               RUSTYFIN_DIRECT_PLAY_ONLY="1" if direct_only else "0")
    if direct_only:
        env.update(TOKIO_WORKER_THREADS="2", RUSTYFIN_DB_MAX_CONNECTIONS="4",
                   RUSTYFIN_SCAN_CONCURRENCY="1")
    return env


def free_port():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


def start_and_scan(process, http, start, direct_only, server_id):
    deadline = start + 90
    first_http = None
    while time.monotonic() < deadline:
        require(process.poll() is None, "servidor saiu durante a inicialização")
        try:
            if first_http is None:
                http.object("startup", "/System/Info/Public", timeout=2)
                first_http = time.monotonic() - start
            status = http.object("scan", "/admin/api/status", timeout=2)
        except BenchError:
            time.sleep(0.25)
            continue
        require(status["serverId"] == server_id, "instância de teste inesperada")
        scan = status["scan"]
        if scan["lastFinished"] and not scan["running"] and not scan["pending"]:
            require(scan["lastComplete"] is True and scan["lastFiles"] == 1
                    and status["items"]["movies"] == 1, "scan inicial incompleto")
            require(status["ffmpeg"]["directPlayOnly"] == direct_only, "perfil inesperado")
            if direct_only:
                require(status["ffmpeg"]["available"] is False, "FFmpeg ativo no perfil embarcado")
            else:
                require(status["ffmpeg"]["available"] is True, "FFmpeg indisponível")
                require(status["ffmpeg"]["encoder"] == "libx264", "encoder inesperado")
            return status, first_http, time.monotonic() - start
        time.sleep(0.25)
    raise BenchError("timeout de inicialização/scan")


class Sampler:
    def __init__(self, port, period):
        self.http = Http(port)
        self.period = period
        self.phase = "idle"
        self.lock = threading.Lock()
        self.stop_event = threading.Event()
        self.wake = threading.Event()
        self.metrics = {}
        self.errors = 0
        self.failure_count = None
        self.thread = threading.Thread(target=self.run, daemon=True)

    def set_phase(self, phase):
        with self.lock:
            self.phase = phase
            self.wake.set()

    def run(self):
        while not self.stop_event.is_set():
            with self.lock:
                phase = self.phase
            try:
                data = self.http.object("diagnóstico", "/admin/api/diagnostico", timeout=3)
                resources = data["resources"]
                with self.lock:
                    metrics = self.metrics.setdefault(phase, {key: Metric() for key in RESOURCE_FIELDS})
                    for key in RESOURCE_FIELDS:
                        metrics[key].add(resources.get(key))
                    self.failure_count = data.get("failureCount")
            except (BenchError, KeyError, TypeError):
                with self.lock:
                    self.errors += 1
            self.wake.wait(self.period)
            self.wake.clear()

    def snapshot(self):
        with self.lock:
            return {"phases": {phase: {k: v.report() for k, v in metrics.items()}
                               for phase, metrics in self.metrics.items()},
                    "sample_errors": self.errors, "server_failure_count": self.failure_count}

    def finish(self):
        self.stop_event.set()
        self.wake.set()
        self.thread.join(timeout=5)
        require(not self.thread.is_alive(), "amostrador não encerrou")


def check_range(http, item, clip, index):
    size = clip.stat().st_size
    length = min(65536, size)
    offset = (index * 7919) % (size - length + 1)
    with clip.open("rb") as handle:
        handle.seek(offset)
        expected = handle.read(length)
    end = offset + length - 1
    headers, payload, ms = http.request("range", f"/Videos/{item}/stream", expected=206,
                                        headers={"Range": f"bytes={offset}-{end}"}, limit=length)
    require(headers.get("Content-Range") == f"bytes {offset}-{end}/{size}", "Content-Range incorreto")
    require(headers.get("Content-Length") == str(length), "Content-Length incorreto")
    require(payload == expected, "conteúdo HTTP Range incorreto")
    return ms


def first_segment(playlist, item):
    normalized = item.replace("-", "").lower()
    prefix = f"/Videos/{normalized}/hls/"
    for line in playlist.decode("utf-8").splitlines():
        if line and not line.startswith("#"):
            require(line.startswith(prefix), "segmento fora da sessão de teste")
            return line
    raise BenchError("playlist sem segmentos")


def check_hls(http, item, mode):
    session = uuid.uuid4().hex
    query = urlencode({"transcode": mode, "audioCodec": "copy" if mode == "remux" else "aac",
                       "PlaySessionId": session, "videoBitrate": "700000"})
    start = time.monotonic()
    try:
        _, playlist, _ = http.request(mode + " playlist", f"/Videos/{item}/main.m3u8?{query}",
                                      limit=1024 * 1024)
        segment = first_segment(playlist, item)
        _, size, _ = http.request(mode + " segmento", segment, collect=False)
        require(size > 0, mode + ": segmento vazio")
        return (time.monotonic() - start) * 1000
    finally:
        http.request("fim da sessão", "/Sessions/Playing/Stopped", expected=204,
                     body={"ItemId": item, "PlaySessionId": session, "PositionTicks": 0},
                     timeout=10)


def check_progressive(http, item):
    query = urlencode({"transcode": "full", "audioCodec": "aac", "videoBitrate": "700000"})
    _, size, ms = http.request("progressivo", f"/Videos/{item}/stream.mp4?{query}", collect=False)
    require(size > 0, "stream progressivo vazio")
    return ms


def assert_hls_clean(http):
    deadline = time.monotonic() + 10
    while time.monotonic() < deadline:
        data = http.object("limpeza HLS", "/admin/api/diagnostico")
        if data["sessions"]["hls"] == 0:
            return
        time.sleep(0.2)
    raise BenchError("sessão HLS não foi liberada após Stopped")


def save_report(path, report):
    """Checkpoint atômico. O relatório não carrega logs, URLs da sessão ou credenciais."""
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary = None
    try:
        with tempfile.NamedTemporaryFile(mode="w", encoding="utf-8", dir=path.parent,
                                         prefix=".rustyfin-bench-", delete=False) as handle:
            temporary = Path(handle.name)
            json.dump(report, handle, indent=2, ensure_ascii=False, allow_nan=False)
            handle.write("\n")
        os.replace(temporary, path)
    finally:
        if temporary is not None and temporary.exists():
            temporary.unlink()


def shutdown(process):
    if process.poll() is None:
        process.terminate()
        try:
            return process.wait(timeout=15) == 0
        except subprocess.TimeoutExpired:
            return False
    return False


def kill_group(process):
    """O grupo foi criado só para esta instância; não toca em servidores existentes."""
    try:
        os.killpg(process.pid, signal.SIGKILL)
    except ProcessLookupError:
        pass
    process.wait(timeout=10)


def run(args, root, report):
    ffmpeg = shutil.which("ffmpeg")
    ffprobe = shutil.which("ffprobe")
    require(ffmpeg and ffprobe, "ffmpeg e ffprobe são obrigatórios")
    clip = make_fixture(ffmpeg, root / "media")
    report["fixture"] = {"sha256": digest(clip), "bytes": clip.stat().st_size,
                         "seconds": 12, "resolution": "320x180", "fps": 24}
    report["ffmpeg"] = subprocess.check_output([ffmpeg, "-version"], text=True, timeout=5).splitlines()[0]
    port = free_port()
    server_id = uuid.uuid4().hex
    http = Http(port)
    sampler = Sampler(port, args.sample_seconds)
    ops = {key: Metric() for key in ("range_ms", "remux_first_segment_ms",
                                     "transcode_first_segment_ms", "progressive_ms")}
    process = None
    report["stage"] = "startup"
    save_report(args.out, report)
    try:
        start = time.monotonic()
        process = subprocess.Popen([str(args.binary)], cwd=root, env=isolated_env(
            root, port, ffmpeg, ffprobe, args.direct_play_only, server_id), stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL, start_new_session=True)
        status, first, scan = start_and_scan(process, http, start, args.direct_play_only, server_id)
        report.update(version=status["version"], encoder=status["ffmpeg"]["encoder"],
                      startup_seconds=first, initial_scan_seconds=scan, stage="idle")
        http.token = http.object("login", "/Users/AuthenticateByName",
                                 {"Username": "Admin", "Pw": ""})["AccessToken"]
        items = http.object("catálogo", "/admin/api/reproducao/titulos?busca=Benchmark")
        require(len(items) == 1, "catálogo sintético inesperado")
        item = items[0]["id"]
        sampler.thread.start()
        time.sleep(args.idle_seconds)
        require(process.poll() is None, "servidor saiu em repouso")
        sampler.set_phase("workload")
        report["stage"] = "workload"
        begin = time.monotonic()
        cycle = 0
        while cycle == 0 or time.monotonic() - begin < args.duration_seconds:
            tick = time.monotonic()
            require(process.poll() is None, "servidor saiu durante a carga")
            ops["range_ms"].add(check_range(http, item, clip, cycle))
            if not args.direct_play_only and cycle % args.media_every == 0:
                ops["remux_first_segment_ms"].add(check_hls(http, item, "remux"))
                assert_hls_clean(http)
                ops["transcode_first_segment_ms"].add(check_hls(http, item, "full"))
                assert_hls_clean(http)
                ops["progressive_ms"].add(check_progressive(http, item))
            cycle += 1
            report.update(cycles=cycle, elapsed_seconds=time.monotonic() - begin,
                          operations={k: v.report() for k, v in ops.items()},
                          resources=sampler.snapshot())
            save_report(args.out, report)
            remaining = args.duration_seconds - (time.monotonic() - begin)
            if remaining > 0:
                time.sleep(min(remaining, max(0, args.period_seconds - (time.monotonic() - tick))))
        report["elapsed_seconds"] = time.monotonic() - begin
        report["stage"] = "recovery"
        sampler.set_phase("recovery")
        time.sleep(args.idle_seconds)
        assert_hls_clean(http)
        sampler.finish()
        snapshot = sampler.snapshot()
        require(snapshot["sample_errors"] == 0, "falhas ao coletar diagnóstico")
        require(all(snapshot["phases"].get(phase) for phase in ("idle", "workload", "recovery")),
                "faltam amostras de uma fase; aumente duração/repouso ou reduza o intervalo")
        require(shutdown(process), "encerramento do servidor não foi gracioso")
        report["graceful_shutdown"] = True
    finally:
        try:
            if sampler.thread.ident is not None:
                sampler.finish()
            report["resources"] = sampler.snapshot()
            report["operations"] = {k: v.report() for k, v in ops.items()}
        finally:
            if process is not None:
                try:
                    shutdown(process)
                finally:
                    kill_group(process)


def positive(value):
    number = float(value)
    if not math.isfinite(number) or number <= 0:
        raise argparse.ArgumentTypeError("informe um número positivo e finito")
    return number


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--duration-seconds", type=positive, default=60)
    parser.add_argument("--idle-seconds", type=positive, default=10)
    parser.add_argument("--period-seconds", type=positive, default=2)
    parser.add_argument("--sample-seconds", type=positive, default=5)
    parser.add_argument("--media-every", type=int, default=15)
    parser.add_argument("--direct-play-only", action="store_true")
    args = parser.parse_args()
    if (os.name != "posix" or args.media_every < 1 or args.idle_seconds < args.sample_seconds
            or args.duration_seconds < args.sample_seconds):
        parser.error("requer POSIX, media-every >= 1 e fases >= sample-seconds")
    args.binary = args.binary.resolve(strict=True)
    args.out = args.out.resolve()
    if args.out.exists():
        parser.error("o relatório já existe; escolha outro --out")
    if not args.binary.is_file() or not os.access(args.binary, os.X_OK):
        parser.error("--binary deve ser um executável Rustyfin")
    report = {"schema": 1, "status": "running", "stage": "fixture",
              "binary_sha256": digest(args.binary), "system": platform.system(),
              "architecture": platform.machine(), "logical_cpus": os.cpu_count(),
              "profile": "embedded" if args.direct_play_only else "software",
              "requested_seconds": args.duration_seconds, "idle_seconds": args.idle_seconds,
              "period_seconds": args.period_seconds, "sample_seconds": args.sample_seconds,
              "media_every_cycles": args.media_every, "cycles": 0, "graceful_shutdown": False}
    # SIGTERM (por exemplo ao interromper uma CI) também aciona o finally.
    def interrupted(_signum, _frame):
        raise KeyboardInterrupt
    signal.signal(signal.SIGTERM, interrupted)
    save_report(args.out, report)
    try:
        with tempfile.TemporaryDirectory(prefix="rustyfin-native-bench-") as folder:
            run(args, Path(folder), report)
        report.update(status="passed", stage="finished")
    except KeyboardInterrupt:
        report.update(status="interrupted", error="interrompido")
    except BenchError as error:
        report.update(status="failed", error=str(error))
    except Exception as error:
        report.update(status="failed", error=type(error).__name__)
    finally:
        save_report(args.out, report)
    print(f"Benchmark {report['status']}: {report['cycles']} ciclos; relatório em {args.out}")
    if report["status"] != "passed":
        print("Etapa:", report["stage"], "-", report.get("error", "falha"))
    return 0 if report["status"] == "passed" else 1


if __name__ == "__main__":
    raise SystemExit(main())
