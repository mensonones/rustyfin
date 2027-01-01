"""Offline Rustyfin data backup, verification and restore into a new directory."""

import argparse
from contextlib import closing
import hashlib
import json
import os
from pathlib import Path
import shutil
import sqlite3
import stat
import tempfile


def caminho_relativo(texto):
    caminho = Path(texto)
    if caminho.is_absolute() or not caminho.parts or ".." in caminho.parts:
        raise ValueError("Invalid relative database path / Caminho relativo inválido")
    return caminho


def destino_novo(caminho):
    if caminho.exists() or caminho.is_symlink():
        raise ValueError("Destination already exists / Destino já existe")
    if not caminho.parent.is_dir():
        raise ValueError("Destination parent must exist / A pasta pai deve existir")
    return caminho.parent.resolve() / caminho.name


def arquivos(raiz):
    if raiz.is_symlink() or not raiz.is_dir():
        raise ValueError("Invalid source directory / Diretório de origem inválido")
    for pasta, diretorios, nomes in os.walk(raiz, followlinks=False):
        pasta = Path(pasta)
        for nome in diretorios:
            if (pasta / nome).is_symlink():
                raise ValueError("Symbolic link in source / Link simbólico na origem")
        for nome in nomes:
            arquivo = pasta / nome
            if not stat.S_ISREG(arquivo.lstat().st_mode):
                raise ValueError("Non-regular file / Arquivo não regular")
            yield arquivo


def assinatura(arquivo):
    digest = hashlib.sha256()
    tamanho = 0
    with arquivo.open("rb") as entrada:
        for bloco in iter(lambda: entrada.read(1024 * 1024), b""):
            digest.update(bloco)
            tamanho += len(bloco)
    return {"size": tamanho, "sha256": digest.hexdigest()}


def inventario(raiz):
    return {p.relative_to(raiz).as_posix(): assinatura(p) for p in arquivos(raiz)}


def conferir_sqlite(banco):
    if not banco.is_file() or banco.is_symlink():
        raise ValueError("Database missing / Banco ausente")
    # A cópia é independente do WAL original. A verificação não cria sidecars.
    with closing(sqlite3.connect(banco.resolve().as_uri() + "?mode=ro&immutable=1", uri=True)) as db:
        if db.execute("PRAGMA quick_check").fetchall() != [("ok",)]:
            raise ValueError("SQLite integrity check failed / Banco inconsistente")


def snapshot_sqlite(origem, destino):
    if not origem.is_file() or origem.is_symlink():
        raise ValueError("Database missing / Banco ausente")
    destino.parent.mkdir(parents=True, exist_ok=True)
    # Inclui transações confirmadas no WAL, mesmo se o arquivo principal ainda não as contém.
    src = sqlite3.connect(origem.resolve().as_uri() + "?mode=ro", uri=True)
    try:
        dst = sqlite3.connect(destino)
        try:
            src.backup(dst)
        finally:
            dst.close()
    finally:
        src.close()
    conferir_sqlite(destino)


def copiar_arvore(origem, destino, ignorar=()):
    destino.mkdir(mode=0o700)
    # Não segue symlinks e não inclui arquivos especiais.
    for arquivo in arquivos(origem):
        relativo = arquivo.relative_to(origem)
        if relativo in ignorar:
            continue
        alvo = destino / relativo
        alvo.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(arquivo, alvo, follow_symlinks=False)


def criar(origem, destino, banco):
    banco = caminho_relativo(banco)
    if origem.is_symlink():
        raise ValueError("Symbolic link in source / Link simbólico na origem")
    origem = origem.resolve(strict=True)
    destino = destino_novo(destino)
    if destino == origem or origem in destino.parents:
        raise ValueError("Destination inside source / Destino dentro da origem")
    # O servidor deve estar parado: a consistência de arquivos fora do SQLite depende disso.
    with tempfile.TemporaryDirectory(prefix=".rustyfin-backup-", dir=destino.parent) as tmp:
        stage = Path(tmp) / "backup"
        stage.mkdir(mode=0o700)
        dados = stage / "data"
        ignorar = (banco, banco.with_name(banco.name + "-wal"), banco.with_name(banco.name + "-shm"))
        copiar_arvore(origem, dados, ignorar)
        snapshot_sqlite(origem / banco, dados / banco)
        manifesto = {"format": 1, "database": banco.as_posix(), "files": inventario(dados)}
        (stage / "backup.json").write_text(json.dumps(manifesto, indent=2), encoding="utf-8")
        verificar(stage)
        destino_novo(destino)
        stage.rename(destino)
    return destino


def verificar(backup):
    if backup.is_symlink() or not backup.is_dir():
        raise ValueError("Invalid backup / Backup inválido")
    manifesto_path = backup / "backup.json"
    if manifesto_path.is_symlink() or not manifesto_path.is_file():
        raise ValueError("Invalid manifest / Manifesto inválido")
    manifesto = json.loads(manifesto_path.read_text(encoding="utf-8"))
    if manifesto.get("format") != 1:
        raise ValueError("Unsupported backup format / Formato não suportado")
    dados = backup / "data"
    banco = caminho_relativo(manifesto["database"])
    if inventario(dados) != manifesto["files"]:
        raise ValueError("Backup checksum mismatch / Integridade do backup inválida")
    conferir_sqlite(dados / banco)
    return manifesto


def restaurar(backup, destino):
    manifesto = verificar(backup)
    destino = destino_novo(destino)
    if backup.resolve() in destino.parents:
        raise ValueError("Destination inside backup / Destino dentro do backup")
    with tempfile.TemporaryDirectory(prefix=".rustyfin-restore-", dir=destino.parent) as tmp:
        stage = Path(tmp) / "data"
        copiar_arvore(backup / "data", stage)
        if inventario(stage) != manifesto["files"]:
            raise ValueError("Restore checksum mismatch / Integridade da restauração inválida")
        conferir_sqlite(stage / caminho_relativo(manifesto["database"]))
        destino_novo(destino)
        stage.rename(destino)
    return destino


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    acoes = parser.add_subparsers(dest="acao", required=True)
    create = acoes.add_parser("create", help="Create an offline backup / Cria backup offline")
    create.add_argument("source", type=Path)
    create.add_argument("destination", type=Path)
    create.add_argument("--database", default="rustyfin.db", help="Relative database path")
    verify = acoes.add_parser("verify", help="Verify backup / Verifica backup")
    verify.add_argument("backup", type=Path)
    restore = acoes.add_parser("restore", help="Restore into a NEW directory / Restaura em NOVA pasta")
    restore.add_argument("backup", type=Path)
    restore.add_argument("destination", type=Path)
    args = parser.parse_args()
    try:
        if args.acao == "create":
            criar(args.source, args.destination, args.database)
        elif args.acao == "verify":
            verificar(args.backup)
        else:
            restaurar(args.backup, args.destination)
    except (OSError, ValueError, TypeError, AttributeError, KeyError, sqlite3.Error) as erro:
        parser.exit(1, f"Error / Erro: {erro}\n")
    print("OK: " + args.acao)


if __name__ == "__main__":
    main()
