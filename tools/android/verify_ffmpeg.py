#!/usr/bin/env python3
"""Verifica executáveis ELF Android arm64 antes de colocá-los no APK."""
import re
import subprocess
import sys
from pathlib import Path

PAGE = 16 * 1024


def verificar(readelf: str, arquivo: Path) -> None:
    cabecalho = subprocess.check_output(
        [readelf, "-hW", str(arquivo)], text=True
    )
    if not re.search(r"^\s*Class:\s+ELF64\s*$", cabecalho, re.M):
        raise ValueError(f"{arquivo}: não é ELF64")
    if not re.search(r"^\s*Machine:\s+AArch64\s*$", cabecalho, re.M):
        raise ValueError(f"{arquivo}: arquitetura diferente de AArch64")
    if not re.search(r"^\s*Type:\s+DYN\b", cabecalho, re.M):
        raise ValueError(f"{arquivo}: não é um executável PIE")

    segmentos = subprocess.check_output(
        [readelf, "-lW", str(arquivo)], text=True
    )
    if "Requesting program interpreter: /system/bin/linker64" not in segmentos:
        raise ValueError(f"{arquivo}: interpretador Android arm64 ausente")
    loads = [linha.split() for linha in segmentos.splitlines()
             if linha.split()[:1] == ["LOAD"]]
    if not loads:
        raise ValueError(f"{arquivo}: sem segmentos PT_LOAD")
    for load in loads:
        offset, virtual = int(load[1], 16), int(load[2], 16)
        alinhamento = int(load[-1], 16)
        if alinhamento < PAGE or (offset - virtual) % PAGE:
            raise ValueError(f"{arquivo}: PT_LOAD incompatível com páginas de 16 KB")

    dinamico = subprocess.check_output(
        [readelf, "-dW", str(arquivo)], text=True
    )
    for nome in re.findall(r"Shared library: \[([^\]]+)\]", dinamico):
        # Só dependências do Android; não pode depender de .so que o APK não leva.
        if nome not in {
            "libc.so", "libm.so", "libdl.so", "liblog.so", "libandroid.so",
            "libmediandk.so", "libcamera2ndk.so", "libz.so",
        }:
            raise ValueError(f"{arquivo}: dependência dinâmica inesperada: {nome}")
    print(f"{arquivo.name}: ELF arm64 PIE, PT_LOAD >= 16 KB, dependências OK")


if __name__ == "__main__":
    if len(sys.argv) < 3:
        sys.exit("Uso: verify_ffmpeg.py <llvm-readelf> <executáveis...>")
    try:
        for caminho in sys.argv[2:]:
            verificar(sys.argv[1], Path(caminho))
    except (ValueError, OSError, subprocess.CalledProcessError) as erro:
        sys.exit(str(erro))
