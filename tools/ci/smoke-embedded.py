#!/usr/bin/env python3
"""Native smoke test of the static binary; no real media or FFmpeg dependency."""
import json
import os
from pathlib import Path
import socket
import subprocess
import sys
import tempfile
import time
from urllib.error import HTTPError, URLError
from urllib.request import Request, build_opener, ProxyHandler


def smoke(binary, root):
    media = root / "media"
    media.mkdir()
    payload = b"0123456789abcdefghijklmnopqrstuvwxyz"
    (media / "Sample (2020).mp4").write_bytes(payload)
    marker = root / "ffmpeg-called"
    probe = root / "ffprobe"
    ffmpeg = root / "ffmpeg"
    ffmpeg.write_text('#!/bin/sh\n: > "$SMOKE_MARKER"\nexit 1\n')
    probe.write_text("""#!/bin/sh
cat <<'JSON'
{"format":{"duration":"10.5","format_name":"mov,mp4,m4a,3gp,3g2,mj2"},"streams":[{"index":0,"codec_type":"video","codec_name":"h264","width":1280,"height":720},{"index":1,"codec_type":"audio","codec_name":"aac","channels":2}]}
JSON
""")
    for executable in (probe, ffmpeg):
        executable.chmod(0o700)
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    env = {k: v for k, v in os.environ.items()
           if not (k.startswith("RUSTYFIN_") or k in ("TMDB_API_KEY", "DATABASE_URL"))}
    env.update(
        RUSTYFIN_HOST="127.0.0.1", RUSTYFIN_PORT=str(port),
        RUSTYFIN_DATA_DIR=str(root / "data"), RUSTYFIN_MEDIA_DIRS=str(media),
        RUSTYFIN_FFMPEG=str(ffmpeg), RUSTYFIN_FFPROBE=str(probe),
        RUSTYFIN_DIRECT_PLAY_ONLY="1", RUSTYFIN_DB_MAX_CONNECTIONS="4",
        TOKIO_WORKER_THREADS="2", RUSTYFIN_SCAN_CONCURRENCY="1",
        RUSTYFIN_WATCH="0", RUSTYFIN_SCAN_INTERVAL_SECS="0",
        RUSTYFIN_ANILIST="0", RUSTYFIN_DISCOVERY="0",
        RUSTYFIN_TRICKPLAY="1", SMOKE_MARKER=str(marker),
    )
    opener = build_opener(ProxyHandler({}))

    def call(route, body=None, token=None, headers=None):
        auth = 'MediaBrowser Client="Smoke", Device="CI", DeviceId="ci-embedded", Version="1"'
        if token:
            auth += f', Token="{token}"'
        h = {"Authorization": auth, **(headers or {})}
        data = None if body is None else json.dumps(body).encode()
        if data is not None:
            h["Content-Type"] = "application/json"
        request = Request(f"http://127.0.0.1:{port}{route}", data=data, headers=h)
        try:
            with opener.open(request, timeout=4) as result:
                return result.status, result.headers, result.read()
        except HTTPError as result:
            return result.code, result.headers, result.read()

    def get_json(route, body=None, token=None):
        status, _, result = call(route, body, token)
        assert status == 200, (route, status, result)
        return json.loads(result)

    log = root / "server.log"
    with log.open("wb") as output:
        process = subprocess.Popen([str(binary)], cwd=root, env=env, stdout=output, stderr=output)
        try:
            deadline = time.monotonic() + 90
            while time.monotonic() < deadline:
                assert process.poll() is None, "server exited unexpectedly"
                try:
                    status = get_json("/admin/api/status")
                except (URLError, TimeoutError):
                    time.sleep(0.25)
                    continue
                assert status["ffmpeg"]["directPlayOnly"] is True
                assert status["ffmpeg"]["available"] is False
                if status["items"]["movies"] == 1 and status["scan"]["lastFinished"] and not status["scan"]["running"]:
                    break
                time.sleep(0.25)
            else:
                raise AssertionError("initial scan did not finish")
            token = get_json("/Users/AuthenticateByName", {"Username": "Admin", "Pw": ""})["AccessToken"]
            items = get_json("/admin/api/reproducao/titulos?busca=Sample")
            assert len(items) == 1, items
            item_id = items[0]["id"]
            playback = get_json(f"/Items/{item_id}/PlaybackInfo", {
                "DeviceProfile": {"DirectPlayProfiles": [
                    {"Type": "Video", "Container": "mp4", "VideoCodec": "h264", "AudioCodec": "aac"}
                ]}
            }, token)
            source = playback["MediaSources"][0]
            assert source["SupportsDirectPlay"] is True, source
            assert source["SupportsDirectStream"] is False, source
            assert source["SupportsTranscoding"] is False, source
            assert source["RunTimeTicks"] == 105_000_000, source
            status, headers, result = call(f"/Videos/{item_id}/stream", token=token, headers={"Range": "bytes=2-5"})
            assert status == 206, status
            assert headers["Content-Range"] == f"bytes 2-5/{len(payload)}", headers
            assert result == payload[2:6], result
            assert call("/admin/api/preparos/smoke", {})[0] == 503
            assert not marker.exists(), "FFmpeg executed in Direct Play only mode"
            process.terminate()
            assert process.wait(timeout=15) == 0, "server did not shut down cleanly"
            assert not marker.exists(), "FFmpeg executed during shutdown"
        except Exception:
            print(log.read_text(errors="replace")[-12000:], file=sys.stderr)
            raise
        finally:
            if process.poll() is None:
                process.kill()
                process.wait()


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="rustyfin-embedded-") as folder:
        smoke(Path(sys.argv[1]).resolve(strict=True), Path(folder))
    print("ARM64 embedded smoke test passed (Direct Play, scan, HTTP Range, no FFmpeg).")
