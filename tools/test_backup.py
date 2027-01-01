import sqlite3
import tempfile
import unittest
from pathlib import Path

import backup


class BackupTest(unittest.TestCase):
    def test_wal_restore_and_integrity(self):
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            origem = base / "data"
            origem.mkdir()
            (origem / "userdata").mkdir()
            (origem / "userdata" / "avatar.png").write_bytes(b"avatar")
            db_path = origem / "rustyfin.db"
            db = sqlite3.connect(db_path)
            try:
                db.execute("PRAGMA journal_mode=WAL")
                db.execute("PRAGMA wal_autocheckpoint=0")
                db.execute("CREATE TABLE dados (valor TEXT)")
                db.execute("INSERT INTO dados VALUES ('confirmado')")
                db.commit()
                self.assertTrue((origem / "rustyfin.db-wal").exists())
                copia = base / "backup"
                backup.criar(origem, copia, "rustyfin.db")
                backup.verificar(copia)
                self.assertFalse((copia / "data" / "rustyfin.db-wal").exists())
                restaurado = base / "restaurado"
                backup.restaurar(copia, restaurado)
                restored = sqlite3.connect(restaurado / "rustyfin.db")
                try:
                    self.assertEqual(restored.execute("SELECT valor FROM dados").fetchone()[0], "confirmado")
                finally:
                    restored.close()
                self.assertEqual((restaurado / "userdata/avatar.png").read_bytes(), b"avatar")
                with self.assertRaises(ValueError):
                    backup.restaurar(copia, origem)
                (copia / "data/userdata/avatar.png").write_bytes(b"modificado")
                with self.assertRaises(ValueError):
                    backup.verificar(copia)
                with self.assertRaises(ValueError):
                    backup.restaurar(copia, base / "invalido")
                self.assertFalse((base / "invalido").exists())
            finally:
                db.close()

    def test_rejects_nested_destination_and_links(self):
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            origem = base / "data"
            origem.mkdir()
            with self.assertRaises(ValueError):
                backup.criar(origem, origem / "backup", "rustyfin.db")
            try:
                (origem / "link").symlink_to(base)
            except (OSError, NotImplementedError):
                self.skipTest("Symlinks unavailable")
            with self.assertRaises(ValueError):
                list(backup.arquivos(origem))
            with self.assertRaises(ValueError):
                backup.caminho_relativo("../rustyfin.db")


if __name__ == "__main__":
    unittest.main()
