"""Test the init script's policy and generated procd arguments without a router."""
import os
from pathlib import Path
import subprocess
import unittest

SCRIPT = Path(__file__).resolve().parents[1] / "packaging/openwrt/rustyfin.init"

# Override mount and user lookups only in this shell, never in the installed init.
MOCK = r'''
. "$1"
config_load() { :; }
config_get() {
    case "$3" in
        storage_root) value="$ROOT" ;;
        host) value="$HOST_IP" ;;
        port) value="$PORT" ;;
        server_id) value="$SERVER_ID" ;;
        admin_password) value="$PASSWORD" ;;
        media_dirs) value="" ;;
        *) value="${4:-}" ;;
    esac
    export "$1=$value"
}
config_get_bool() {
    case "$3" in enabled) export "$1=$ENABLED" ;; discovery) export "$1=0" ;; require_marker) export "$1=$REQUIRE_MARKER" ;; esac
}
montado() { [ "$MOUNTED" = 1 ]; }
id() { printf '%s\n' "$UID_MOCK"; }
logger() { printf '%s\n' "$*"; }
procd_open_instance() { echo OPEN; }
procd_close_instance() { echo CLOSE; }
procd_set_param() {
    printf 'param:%s\n' "$1"
    shift
    printf 'arg:%s\n' "$@"
}
start_service
'''


class OpenWrtTests(unittest.TestCase):
    def test_syntax(self):
        subprocess.run(["sh", "-n", str(SCRIPT)], check=True)

    def run_service(self, **overrides):
        # Map the test data paths under the temporary directory, while checking
        # the real /mnt path policy in the init script.
        import tempfile
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            (root / "data").mkdir()
            (root / "bin").mkdir()
            binary = root / "bin/rustyfin"
            binary.touch(mode=0o700)
            # Replace just the real filesystem check with an equivalent fixture.
            script = root / "init"
            script.write_text(SCRIPT.read_text().replace('data="$root/data"\n\texe="$root/bin/rustyfin"',
                                                        f'data="{root}/data"\n\texe="{root}/bin/rustyfin"'))
            env = {**os.environ, "ROOT": "/mnt/rustyfin", "HOST_IP": "127.0.0.1",
                   "PORT": "8097", "SERVER_ID": "a1" * 16, "PASSWORD": "",
                   "ENABLED": "1", "MOUNTED": "1", "UID_MOCK": "1000", "REQUIRE_MARKER": "0", **overrides}
            return subprocess.run(["sh", "-c", MOCK, "test", str(script)],
                                  env=env, text=True, capture_output=True)

    def test_disabled(self):
        result = self.run_service(ENABLED="0", MOUNTED="0")
        self.assertEqual(result.returncode, 0, result)
        self.assertNotIn("OPEN", result.stdout)

    def test_rejected_settings(self):
        for overrides in [
            {"MOUNTED": "0"}, {"UID_MOCK": "0"}, {"ROOT": "/tmp/rustyfin"},
            {"ROOT": "/mnt/../tmp"}, {"HOST_IP": "0.0.0.0"}, {"HOST_IP": "8.8.8.8"},
            {"HOST_IP": "192.168.0.256"}, {"HOST_IP": "192.168.1.2"},
            {"PORT": "80"}, {"SERVER_ID": "bad"},
        ]:
            with self.subTest(overrides=overrides):
                result = self.run_service(**overrides)
                self.assertNotEqual(result.returncode, 0, result)
                self.assertNotIn("OPEN", result.stdout)

    def test_marker_opt_in(self):
        result = self.run_service(REQUIRE_MARKER="1")
        self.assertEqual(result.returncode, 0, result)
        self.assertIn("arg:RUSTYFIN_SCAN_REQUIRE_MARKER=1", result.stdout)

    def test_local_and_lan(self):
        for overrides in [{}, {"HOST_IP": "192.168.1.2", "PASSWORD": "test-only"}]:
            with self.subTest(overrides=overrides):
                result = self.run_service(**overrides)
                self.assertEqual(result.returncode, 0, result)
                for line in ("param:user\narg:rustyfin", "arg:RUSTYFIN_DIRECT_PLAY_ONLY=1",
                             "arg:RUSTYFIN_DB_MAX_CONNECTIONS=4", "arg:RUSTYFIN_SCAN_CONCURRENCY=1",
                             "arg:RUSTYFIN_CACHE_MAX_BYTES=67108864", "arg:TOKIO_WORKER_THREADS=2",
                             "arg:RUSTYFIN_SCAN_REQUIRE_MARKER=0", "arg:RUSTYFIN_WATCH=0", "arg:RUSTYFIN_SCAN_INTERVAL_SECS=0",
                             "param:respawn\narg:3600\narg:10\narg:3", "CLOSE"):
                    self.assertIn(line, result.stdout)


if __name__ == "__main__":
    unittest.main()
