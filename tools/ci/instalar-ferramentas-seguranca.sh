#!/usr/bin/env bash
# Instala somente os executáveis publicados, após conferir hashes fixos revisados no repositório.
set -euo pipefail

destino="${1:?Informe o diretório de executáveis}"
mkdir -p "$destino"
temporario="$(mktemp -d)"
trap 'rm -rf "$temporario"' EXIT

instalar() {
    local nome="$1" url="$2" sha="$3" arquivo membro
    arquivo="$temporario/$nome.tar"
    curl --fail --silent --show-error --location --proto '=https' --proto-redir '=https' \
        --tlsv1.2 --retry 3 --output "$arquivo" "$url"
    printf '%s  %s\n' "$sha" "$arquivo" | sha256sum --check --strict
    # Extrai só o executável pelo stdout; não instala scripts nem outros caminhos do tar.
    membro="$(tar -tf "$arquivo" | awk -F/ -v nome="$nome" '$NF == nome { print }')"
    if [[ -z "$membro" || "$membro" == *$'\n'* ]]; then
        echo "Executável único não encontrado: $nome" >&2
        exit 1
    fi
    tar -xOf "$arquivo" -- "$membro" > "$temporario/$nome"
    test -s "$temporario/$nome"
    install -m 0755 "$temporario/$nome" "$destino/$nome"
}

# Hashes dos assets x86_64 Linux, conferidos nas releases oficiais. Não usar links latest.
instalar cargo-audit \
    'https://github.com/RustSec/rustsec/releases/download/cargo-audit/v0.23.0/cargo-audit-x86_64-unknown-linux-gnu-v0.23.0.tgz' \
    'b77993532b253fcbf550996d7716465ec3d734d4e74e7f87bfb65a19add0fb59'
instalar cargo-deny \
    'https://github.com/EmbarkStudios/cargo-deny/releases/download/0.22.3/cargo-deny-0.22.3-x86_64-unknown-linux-musl.tar.gz' \
    'f035cdae94653ba549241b4ef9e442b35649e9f7f5c1ee462381571763a9ff8c'
instalar cargo-cyclonedx \
    'https://github.com/CycloneDX/cyclonedx-rust-cargo/releases/download/cargo-cyclonedx-0.5.10/cargo-cyclonedx-x86_64-unknown-linux-gnu.tar.xz' \
    '2e4ef64a53c0a38d4b7d805c593b5f47ecd29821e98d81e484d03abaa0edb95f'
