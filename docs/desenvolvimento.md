# Desenvolvimento

> 🇺🇸 [Read in English](en/development.md)

Este guia é para quem vai alterar o código. Para o padrão de commits e de versões, veja o
[CONTRIBUTING.md](../CONTRIBUTING.md); para agentes de IA, o [AGENTS.md](../AGENTS.md).

## Requisitos

- **Rust 1.85 ou mais novo** (edição 2024), com `rustup`.
- `ffmpeg` e `ffprobe` no `PATH`, para exercitar transcode, legendas e miniaturas.
- `curl`, para o TMDB.
- Docker, para rodar o servidor como ele é distribuído (a imagem inclui o `ffmpeg`).
- Python 3.8 ou mais novo, para o *hook* de commits e para `tools/client_probe.py`.

## Compilar e rodar

```bash
cargo run                       # desenvolvimento
cargo build --release           # binário otimizado em target/release/rustyfin

docker compose up -d --build    # como o servidor é distribuído
docker compose logs -f
```

> Teste sempre pelo Docker antes de concluir uma mudança: é nele que o `ffmpeg` real está disponível e que o
> comportamento chega aos apps.

## Cadeia de suprimentos

Consulte [Segurança da cadeia de suprimentos](seguranca-cadeia-suprimentos.md).

## FFmpeg do APK Android

O workflow de release compila FFmpeg e ffprobe para arm64 (API 28) com `libx264` estático
e MediaCodec, usando o NDK fixado no workflow. Os commits completos das dependências ficam
em `tools/android/build-ffmpeg.sh`. Não são baixados executáveis de uma branch mutável.

Para reproduzir o build em Linux x86_64, com Git, make, pkg-config, Python e o NDK instalado:

```bash
bash tools/android/build-ffmpeg.sh "$ANDROID_HOME/ndk/27.1.12297006" /tmp/rustyfin-ffmpeg
```

A release falha se os encoders necessários não forem compilados, se os ELF não forem PIE
arm64 com segmentos de 16 KB ou se os bytes no APK divergirem dos binários compilados.
O teste de inicialização do app codifica um quadro H.264 e registra `libx264=ok` ou o erro.
Um FFmpeg incompleto não impede o servidor de iniciar para Direct Play.

Antes de publicar, teste em um aparelho Android arm64 com depuração USB habilitada:

```bash
bash tools/android/smoke-ffmpeg.sh caminho/para/rustyfin-android-arm64.apk
```

O teste extrai os binários do APK, gera HLS com H.264/AAC e verifica os codecs via ffprobe.
MediaCodec ainda depende do dispositivo; também valide um transcode com hardware selecionado
e o fallback para software.

Para validar uma nova versão antes de publicar, o workflow Release aceita `create_tag`,
a tag compatível com Cargo.toml e o SHA esperado da main. Desmarque `publish_release`
para obter a tag anotada e os artefatos de CI somente após os builds selecionados passarem.
Depois do teste no aparelho, execute Release com a tag existente e a publicação habilitada.

Os binários de FFmpeg com x264 são GPL; mantenha as licenças e
o pacote de código-fonte correspondente junto da release, incluindo os scripts de compilação
e verificação. O Rustyfin mantém sua licença MIT; o FFmpeg é executado separadamente.

## Verificações

```bash
cargo check
cargo clippy --locked --all-targets -- -D warnings   # o projeto deve ficar sem avisos
cargo test --locked                                  # unitários e de integração
```

| Tipo | Onde | O que cobre |
|---|---|---|
| Unitários | no próprio arquivo (`#[cfg(test)]`) | Parser de nomes, decisão de reprodução, argumentos do ffmpeg, Range, usuários, filtros |
| Integração | `tests/` | O roteador completo com um SQLite temporário: rotas públicas, token obrigatório, sessões, identidade dos arquivos, ajuste de legenda e versões preparadas |
| Fluxo de um app | `tools/client_probe.py` | Sequência de um cliente Jellyfin contra um servidor em execução |
| GPU | `tools/gpu-check.sh` | Diagnóstico da aceleração por hardware dentro do container (veja [reprodução](reproducao.md#aceleração-por-hardware)) |
| GPU (nativo) | `tools/gpu_test/gpu_test.py` | Formatos, HDR, ABR, avanço, legendas de imagem, 4K, AV1 e a volta para software com o Quick Sync ou o VAAPI, fora do Docker ([como rodar](../tools/gpu_test/README.md)) |

```bash
python tools/client_probe.py http://127.0.0.1:8096
```

O Clippy roda com `all` e `pedantic` em aviso (edição 2024); as poucas exceções estão comentadas no `Cargo.toml`.
A CI (GitHub Actions) executa o Clippy com `-D warnings` e os testes.

O SQLx usa `default-features = false` e habilita `sqlite`, `runtime-tokio` e `derive` para o
SQLite embutido, a integração com Tokio e `#[derive(FromRow)]`. Essa configuração mantém os
drivers opcionais de MySQL e PostgreSQL fora do `Cargo.lock`.

## Estrutura

Veja a [arquitetura](arquitetura.md#estrutura-do-código). Em resumo: `src/lib.rs` expõe os módulos, `src/main.rs` só
inicializa, `src/api/` tem as rotas e `src/transcode/` a reprodução. Arquivos que passam de ~700 linhas viram diretório de
módulo.

## Regras do código

As regras de arquitetura estão em [RUST_STANDARDS.md](../RUST_STANDARDS.md). As principais:

1. Sem `unwrap()`/`expect()` em *handlers* nem em tarefas de segundo plano.
2. Nunca bloquear o *runtime* do Tokio (`spawn_blocking` para trabalho síncrono).
3. Nunca carregar um vídeo inteiro na memória: `ReaderStream` e `Range`.
4. DTOs do Jellyfin com `#[serde(rename_all = "PascalCase")]`; durações em ticks.
5. Rotas do Axum 0.7 usam `:param` (não `{param}`).
6. SQLite sempre em modo WAL.

## Mensagens e traduções

O servidor fala português e inglês. Toda mensagem ao usuário (log, erro da API, bandeja) passa por `src/i18n.rs`:
`t!("texto em português", "English text")`, ou `tf!` quando o texto leva argumentos de `format!`. O idioma é escolhido
uma vez, na subida (inglês, ou português com `RUSTYFIN_LANG=pt-BR`); o painel pede o dele em cada requisição pelo cabeçalho
`X-Rustyfin-Lang`. Os testes de unidade rodam em português; os de integração fixam português com
`rustyfin::i18n::definir`.

No painel (`src/admin.html`), o JavaScript usa `t('texto em português', ...args)` (com `{0}`, `{1}`...) e `tf(n, um,
vários)` para plurais; a tradução vai no dicionário `I18N`, no começo do script. O HTML fixo é traduzido sozinho quando o
texto está no dicionário; um trecho com marcação (`<strong>`, `<code>`) recebe `data-i18n="chave"` e a versão em
`I18N_HTML`. A documentação em inglês fica em `docs/en/`: atualize as duas versões juntas.

## Adicionando uma rota

1. Escreva o *handler* em `src/api/<area>.rs`, com `CurrentUser` quando precisar do usuário e
   `users::item_allowed` para respeitar o acesso por biblioteca.
2. Registre a rota em `api::build_router` (`src/api/mod.rs`). Se for pública, ajuste `is_public` em `src/api/auth.rs`.
3. Cubra com um teste unitário e, se mexer em autenticação ou listas de usuários, com um teste em `tests/`.
4. Documente em [api.md](api.md).

## Banco de dados

As tabelas são criadas e migradas em `db::init_db`. Para uma coluna nova, use `add_column_if_missing`; não há
ferramenta de migração externa. Valores derivados (como o TMDB de itens antigos) são completados em segundo plano.

## Versões e lançamento

- Versionamento semântico: PATCH para correções, MINOR para funcionalidades (na série `0.x`, mudanças incompatíveis
  também sobem o MINOR).
- Agrupe as mudanças no [CHANGELOG](../CHANGELOG.md), atualize `Cargo.toml` e o pacote Rustyfin no
  `Cargo.lock`, atualize a versão de fallback do Android e incremente `versionCode` em
  `packaging/android/app/build.gradle.kts`.
- O commit de versão usa `chore(release): prepara a versão X.Y.Z`. Envie-o à `main` e confira a CI.
- **Nova tag:** abra [Release](../.github/workflows/release.yml) em **Actions → Release → Run workflow**,
  selecione a branch `main`, informe `tag=vX.Y.Z`, habilite `create_tag` e informe o SHA completo do
  commit de versão em `expected_commit`. Selecione as plataformas. O workflow cria a tag anotada somente
  após os builds selecionados passarem; nunca move uma tag existente. Habilite `publish_release` para
  publicar ou deixe desabilitado para validar os artefatos primeiro.
- **Tag existente:** execute o mesmo workflow com `create_tag` desabilitado e a `tag` existente (ou deixe
  em branco para usar a última tag de versão); habilite `publish_release` para publicar. A publicação inclui
  checksums e as notas correspondentes do CHANGELOG. Uma release existente não é sobrescrita.

## Imagens do projeto

O logotipo (`logo.png`, com fundo transparente, e `logo-dark.png`, com o texto claro para temas escuros) e os ícones
estão em `docs/assets/`. `src/assets/` guarda as versões embutidas no binário (ícone do painel, claro e escuro).
