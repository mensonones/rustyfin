"""Testes da política sem rede nem dependências Python externas."""

import importlib.util
import unittest
from pathlib import Path

spec = importlib.util.spec_from_file_location(
    "verificar_lock", Path(__file__).with_name("verificar-lock.py")
)
verificar_lock = importlib.util.module_from_spec(spec)
spec.loader.exec_module(verificar_lock)


class VerificarLockTest(unittest.TestCase):
    def setUp(self):
        self.local = {"name": "rustyfin", "version": "0.52.0"}
        self.crate = {
            "name": "crate",
            "version": "1.0.0",
            "source": verificar_lock.REGISTRO,
            "checksum": "a" * 64,
        }

    def verificar(self):
        return verificar_lock.verificar({"package": [self.local, self.crate]})

    def test_registro_e_checksum_validos(self):
        self.assertEqual(self.verificar(), [])

    def test_git_nao_permitido(self):
        self.crate["source"] = "git+https://example.invalid/crate"
        self.assertTrue(self.verificar())

    def test_registro_desconhecido(self):
        self.crate["source"] = "registry+https://example.invalid/index"
        self.assertTrue(self.verificar())

    def test_checksum_invalido(self):
        self.crate["checksum"] = "abc"
        self.assertTrue(self.verificar())

    def test_checksum_ausente(self):
        del self.crate["checksum"]
        self.assertTrue(self.verificar())

    def test_dependencia_local_nao_permitida(self):
        del self.crate["source"]
        del self.crate["checksum"]
        self.assertTrue(self.verificar())

    def test_sem_pacote_local(self):
        self.assertTrue(verificar_lock.verificar({"package": [self.crate]}))

    def test_lock_vazio(self):
        self.assertTrue(verificar_lock.verificar({}))


if __name__ == "__main__":
    unittest.main()
