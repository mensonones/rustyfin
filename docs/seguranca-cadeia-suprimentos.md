# Segurança da cadeia de suprimentos

> [Read in English](en/supply-chain-security.md)

As medidas abaixo reduzem o risco do pipeline de distribuição; não são uma garantia de que
um pacote não contém código malicioso ou vulnerabilidades desconhecidas. O Rustyfin não executa
essas ferramentas durante a reprodução.

## Controles de CI e release

- As Actions externas são fixadas por SHA completo do commit, não por tags mutáveis.
  O container de build Linux usa digest fixo. Atualizações desses valores precisam ser revisadas.
- Antes de baixar crates, a política de `tools/ci/verificar-lock.py` aceita apenas crates.io
  com checksum SHA-256 e o único pacote local `rustyfin`. `cargo-deny` verifica também as origens da
  árvore resolvida. Uma dependência Git, de outro registro ou local exige revisão explícita da política.
- `cargo-audit` consulta a base RustSec e falha para vulnerabilidades conhecidas. Avisos informativos
  (por exemplo, manutenção) são exibidos para revisão; não adicionamos exceções para vulnerabilidades.
  `cargo-deny` complementa com a verificação `sources`, não com uma política completa de licenças.
- A auditoria roda em PRs, pushes para main, semanalmente e sob demanda. O workflow de release chama
  a mesma auditoria para o SHA exato a compilar e bloqueia builds/publicação em caso de falha.
  O job não recebe segredos e usa permissões de leitura.
- Os três executáveis de auditoria e SBOM são baixados das releases oficiais em versões fixas
  (cargo-audit 0.23.0, cargo-deny 0.22.3, cargo-cyclonedx 0.5.10). Seus hashes SHA-256 estão em
  `tools/ci/instalar-ferramentas-seguranca.sh`. A verificação precede a extração e execução.
  Ao atualizar, confira o asset e seu digest na release oficial e revise a mudança em PR.
- A obtenção de crates (`cargo fetch --locked`) é separada da compilação (`cargo build --frozen`).
  No Android, baixa as dependências de todos os alvos do lockfile, incluindo as usadas pelo host
  no cross-build. A CI de PR compila e vincula o binário arm64 com o mesmo NDK e alinhamento
  de 16 KB da release, sem assinatura nem segredos.
  Linux instala Rust 1.94.0 na imagem de digest fixo durante a preparação e continua com
  Docker `--network none` e fontes somente leitura. Windows, macOS e Rust no
  Android usam o modo offline do Cargo, não uma barreira de rede do sistema operacional.
  Scripts de build ainda podem abrir conexões nesses runners; Gradle, instalação de SDK/NDK,
  obtenção de fontes FFmpeg e ferramentas de empacotamento ainda têm etapas online.

## SBOM e procedência

O arquivo `rustyfin-rust.cdx.json` é a SBOM (CycloneDX 1.5) do projeto Cargo com todas as features
e alvos. É um inventário de dependências Rust, não uma SBOM exaustiva de cada APK/instalador:
não enumera bibliotecas Gradle, FFmpeg/x264, componentes do SO nem ferramentas de build.
A release inclui o arquivo em `release-source.json` (SHA-256) e na atestação GitHub de procedência.
A atestação vincula arquivos ao workflow de origem, mas não comprova ausência de vulnerabilidades
nem compilação reproduzível.

Para conferir um pacote, consulte [Instalação direta](instalacao-nativa.md#1-obter-o-binário).
Para análise automatizada de um release, use a SBOM como insumo e verifique também a atestação.

## Correções de dependências

A v0.52.0 atualiza SQLx para 0.9.1 e exige Rust 1.94 para compilar.
As consultas dinâmicas mantêm parâmetros externos vinculados; um teste consulta a versão real
do SQLite embarcado e exige pelo menos 3.54.0. As versões corrigidas vêm do Cargo.lock.

## Manutenção e testes locais

Em Linux x86_64, com Python 3.11+, Cargo, curl, tar, jq e Git:

```sh
python3 -m unittest discover -s tools/ci -p 'test_*.py'
python3 tools/ci/verificar-lock.py Cargo.lock
bash tools/ci/instalar-ferramentas-seguranca.sh /tmp/rustyfin-security-bin
export PATH="/tmp/rustyfin-security-bin:$PATH"
cargo audit --file Cargo.lock
cargo fetch --locked
cargo deny --locked --offline check sources
CARGO_NET_OFFLINE=true cargo cyclonedx --format json --spec-version 1.5 --target all --all-features --override-filename rustyfin-rust.cdx
git diff --exit-code -- Cargo.toml Cargo.lock
```

Investigue falhas de auditoria, atualize dependências compatíveis e execute os testes antes de
prosseguir com a release. Não trate um resultado da auditoria como prova de exploração.
