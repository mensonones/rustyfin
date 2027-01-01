"""Política de origem do Cargo.lock, antes de executar Cargo ou baixar crates."""

import argparse
import re
import sys
import tomllib
from pathlib import Path

REGISTRO = "registry+https://github.com/rust-lang/crates.io-index"


def verificar(lock: dict) -> list[str]:
    erros: list[str] = []
    pacotes = lock.get("package")
    if not isinstance(pacotes, list) or not pacotes:
        return ["Cargo.lock sem lista de pacotes"]
    locais = 0
    for pacote in pacotes:
        nome = pacote.get("name", "")
        versao = pacote.get("version", "")
        origem = pacote.get("source")
        checksum = pacote.get("checksum", "")
        identificador = f"{nome}@{versao}"
        if origem is None:
            locais += 1
            if nome != "rustyfin" or checksum:
                erros.append(f"{identificador}: dependência local não aprovada")
        elif origem != REGISTRO:
            erros.append(f"{identificador}: origem não aprovada: {origem}")
        elif not isinstance(checksum, str) or not re.fullmatch(r"[0-9a-f]{64}", checksum):
            erros.append(f"{identificador}: checksum SHA-256 ausente ou inválido")
    if locais != 1:
        erros.append("Esperado exatamente um pacote local (rustyfin)")
    return erros


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("lock", type=Path)
    args = parser.parse_args()
    with args.lock.open("rb") as arquivo:
        erros = verificar(tomllib.load(arquivo))
    for erro in erros:
        print(erro, file=sys.stderr)
    if erros:
        return 1
    print("Cargo.lock: origens e checksums aprovados")
    return 0


if __name__ == "__main__":
    sys.exit(main())
