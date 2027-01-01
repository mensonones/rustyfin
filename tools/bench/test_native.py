"""Testes locais do harness: servidor HTTP efêmero e fixture real (quando disponível)."""
import json
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
import shutil
import subprocess
import tempfile
import threading
import unittest
from unittest.mock import patch

import native as bench


PAYLOAD = bytes(range(256)) * 512


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *_args):
        pass

    def reply(self, status, body=b"", headers=None):
        self.send_response(status)
        for name, value in (headers or {}).items():
            self.send_header(name, value)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        if self.path == "/redirect":
            self.reply(302, headers={"Location": "/target"})
        elif self.path.endswith("/stream"):
            first, last = map(int, self.headers["Range"].split("=")[1].split("-"))
            data = PAYLOAD[first:last + 1]
            if "/bad/" in self.path:
                data = bytes(len(data))
            self.reply(206, data, {"Content-Range": f"bytes {first}-{last}/{len(PAYLOAD)}"})
        elif self.path.startswith("/Videos/item/main.m3u8?"):
            self.reply(200, b"#EXTM3U\n#EXTINF:6,\n/Videos/item/hls/session/0.ts?api_key=test\n")
        elif self.path.startswith("/Videos/item/hls/"):
            self.reply(200, b"segment")
        elif self.path.startswith("/Videos/item/stream.mp4?"):
            self.reply(200, b"progressive")
        elif self.path == "/admin/api/diagnostico":
            self.reply(200, b'{"resources":{"rssBytes":123,"cpuPercent":null},'
                       b'"sessions":{"hls":0},"failureCount":2}')
        else:
            self.reply(200, PAYLOAD)

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        self.server.last_post = (self.path, body, self.headers["Authorization"])
        self.reply(204)


class NativeTests(unittest.TestCase):
    def setUp(self):
        self.root = tempfile.TemporaryDirectory()
        self.addCleanup(self.root.cleanup)
        self.folder = Path(self.root.name)
        self.clip = self.folder / "clip.mp4"
        self.clip.write_bytes(PAYLOAD)
        self.server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.thread = threading.Thread(target=self.server.serve_forever, daemon=True)
        self.thread.start()
        self.addCleanup(self.server.server_close)
        self.addCleanup(self.thread.join, 2)
        self.addCleanup(self.server.shutdown)
        self.http = bench.Http(self.server.server_port)

    def test_range(self):
        for index in (0, 1, 18):
            self.assertGreaterEqual(bench.check_range(self.http, "item", self.clip, index), 0)
        with self.assertRaisesRegex(bench.BenchError, "conteúdo"):
            bench.check_range(self.http, "bad", self.clip, 0)

    def test_redirect_and_limit(self):
        for path in ("//example.invalid", "http://example.invalid", "/redirect"):
            with self.assertRaises(bench.BenchError):
                self.http.request("request", path)
        with self.assertRaisesRegex(bench.BenchError, "limite"):
            self.http.request("request", "/target", limit=16)

    def test_hls_and_progressive(self):
        self.http.token = "test"
        for mode in ("remux", "full"):
            self.assertGreaterEqual(bench.check_hls(self.http, "item", mode), 0)
            route, body, auth = self.server.last_post
            self.assertEqual(route, "/Sessions/Playing/Stopped")
            self.assertEqual(body["ItemId"], "item")
            self.assertEqual(len(body["PlaySessionId"]), 32)
            self.assertIn('Token="test"', auth)
        bench.assert_hls_clean(self.http)
        self.assertGreaterEqual(bench.check_progressive(self.http, "item"), 0)

    def test_playlist_scope(self):
        self.assertEqual(bench.first_segment(b"#EXTM3U\n/Videos/abc/hls/x/0.ts\n", "A-BC"),
                         "/Videos/abc/hls/x/0.ts")
        for playlist in (b"#EXTM3U\n", b"http://example.invalid/0.ts\n",
                         b"/Videos/other/hls/x/0.ts\n"):
            with self.assertRaises(bench.BenchError):
                bench.first_segment(playlist, "abc")

    def test_metric(self):
        metric = bench.Metric()
        for value in (None, True, float("nan"), float("inf")):
            metric.add(value)
        self.assertIsNone(metric.report()["mean"])
        for n in range(bench.WINDOW + 10):
            metric.add(n)
        result = metric.report()
        self.assertEqual(result["count"], bench.WINDOW + 10)
        self.assertEqual(result["percentile_samples"], bench.WINDOW)
        self.assertEqual(result["first"], 0)
        self.assertEqual(result["max"], bench.WINDOW + 9)
        self.assertEqual(result["mean"], (bench.WINDOW + 9) / 2)
        self.assertGreater(result["p95_recent"], result["p50_recent"])

    def test_report(self):
        target = self.folder / "reports" / "result.json"
        for value in ("running", "passed"):
            bench.save_report(target, {"status": value})
            self.assertEqual(json.loads(target.read_text()), {"status": value})
        self.assertEqual(list(target.parent.iterdir()), [target])

    def test_sampler(self):
        sampler = bench.Sampler(self.server.server_port, 0.05)
        sampler.thread.start()
        try:
            for phase in ("idle", "workload", "recovery"):
                sampler.set_phase(phase)
                # Espera limitado, sem assumir que a thread roda imediatamente.
                for _ in range(100):
                    if sampler.snapshot()["phases"].get(phase):
                        break
                    threading.Event().wait(0.01)
                else:
                    self.fail(f"missing {phase}")
            result = sampler.snapshot()
            self.assertEqual(result["sample_errors"], 0)
            self.assertEqual(result["server_failure_count"], 2)
            for phase in result["phases"].values():
                self.assertEqual(phase["rssBytes"]["first"], 123)
                self.assertIsNone(phase["cpuPercent"]["first"])
        finally:
            sampler.finish()

    def test_isolation(self):
        with patch.dict("os.environ", {"RUSTYFIN_ADMIN_PASSWORD": "old",
                                      "DATABASE_URL": "old", "TMDB_API_KEY": "old",
                                      "OPENSUBTITLES_PASSWORD": "old",
                                      "TOKIO_WORKER_THREADS": "9"}):
            env = bench.isolated_env(self.folder, 1234, "ffmpeg", "ffprobe", True, "test-id")
        for key in ("RUSTYFIN_ADMIN_PASSWORD", "DATABASE_URL", "TMDB_API_KEY",
                    "OPENSUBTITLES_PASSWORD"):
            self.assertNotIn(key, env)
        self.assertEqual(env["RUSTYFIN_HOST"], "127.0.0.1")
        self.assertEqual(env["RUSTYFIN_SERVER_ID"], "test-id")
        self.assertEqual(env["TOKIO_WORKER_THREADS"], "2")
        self.assertEqual(env["RUSTYFIN_DIRECT_PLAY_ONLY"], "1")
        self.assertEqual(env["RUSTYFIN_DATA_DIR"], str(self.folder / "data"))

    @unittest.skipUnless(shutil.which("ffmpeg") and shutil.which("ffprobe"), "FFmpeg ausente")
    def test_real_fixture(self):
        clip = bench.make_fixture(shutil.which("ffmpeg"), self.folder / "media")
        data = json.loads(subprocess.check_output([
            "ffprobe", "-v", "error", "-show_streams", "-show_format", "-of", "json", str(clip)
        ]))
        self.assertEqual({s["codec_name"] for s in data["streams"]}, {"h264", "aac"})
        self.assertAlmostEqual(float(data["format"]["duration"]), 12, delta=0.1)


if __name__ == "__main__":
    unittest.main()
