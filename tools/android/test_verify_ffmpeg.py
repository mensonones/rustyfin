"""Regressões para a validação de executáveis Android antes do empacotamento."""
import unittest
from pathlib import Path
from unittest.mock import patch

from verify_ffmpeg import verificar

HEADER = """  Class:                             ELF64
  Type:                              DYN (Position-Independent Executable file)
  Machine:                           AArch64
"""
SEGMENTS = """  INTERP         0x000238 0x000238 0x000238 0x000015 0x000015 R 0x1
      [Requesting program interpreter: /system/bin/linker64]
  LOAD           0x000000 0x000000 0x000000 0x000400 0x000400 R E 0x4000
  LOAD           0x004000 0x008000 0x008000 0x000100 0x000100 RW  0x4000
"""
DYNAMIC = " 0x0000000000000001 (NEEDED) Shared library: [libc.so]\n"


class VerificarTest(unittest.TestCase):
    def verificar_saida(self, header=HEADER, segments=SEGMENTS, dynamic=DYNAMIC):
        with patch("verify_ffmpeg.subprocess.check_output",
                   side_effect=[header, segments, dynamic]):
            verificar("llvm-readelf", Path("libffmpeg.so"))

    def test_aceita_pie_arm64_alinhado(self):
        self.verificar_saida()

    def test_rejeita_x86(self):
        with self.assertRaisesRegex(ValueError, "AArch64"):
            self.verificar_saida(header=HEADER.replace("AArch64", "X86-64"))

    def test_rejeita_segmento_4kb(self):
        with self.assertRaisesRegex(ValueError, "16 KB"):
            self.verificar_saida(segments=SEGMENTS.replace("0x4000", "0x1000"))

    def test_rejeita_offset_incongruente(self):
        with self.assertRaisesRegex(ValueError, "16 KB"):
            self.verificar_saida(segments=SEGMENTS.replace("0x004000", "0x004001"))

    def test_rejeita_biblioteca_externa(self):
        with self.assertRaisesRegex(ValueError, "libx264.so"):
            self.verificar_saida(dynamic=DYNAMIC.replace("libc.so", "libx264.so"))

    def test_rejeita_elf_sem_interpretador_android(self):
        with self.assertRaisesRegex(ValueError, "interpretador"):
            self.verificar_saida(segments=SEGMENTS.replace("/system/bin/linker64", "/lib/ld.so"))


if __name__ == "__main__":
    unittest.main()
