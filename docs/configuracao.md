# Configuração

> 🇺🇸 [Read in English](en/configuration.md)

O Rustyfin se configura de duas formas, que se combinam:

1. **Variáveis de ambiente**, lidas na inicialização. No Docker ficam no `docker-compose.yml` e no `.env`.
2. **Configurações do painel** (`/admin`), gravadas no banco e aplicadas na hora, sem reiniciar.

Para as configurações que existem nos dois lugares, **o valor salvo no painel vale mais** que a variável de ambiente.

## Variáveis de ambiente

### Servidor

| Variável | Padrão | Descrição |
|---|---|---|
| `RUSTYFIN_HOST` | `0.0.0.0` | Endereço de escuta. Use `127.0.0.1` para aceitar só conexões locais |
| `RUSTYFIN_PORT` | `8096` | Porta HTTP |
| `RUSTYFIN_SERVER_NAME` | `Rustyfin Local` | Nome mostrado nos apps e na descoberta automática (também editável no painel) |
| `RUSTYFIN_SERVER_ID` | fixo | ID do servidor. Só mude se rodar mais de uma instância na mesma rede |
| `RUSTYFIN_PUBLIC_URL` | IP detectado | Endereço anunciado na descoberta. **Em Docker é necessário** (ex.: `http://192.168.1.10:8096`), porque o container não conhece o IP do PC |
| `RUSTYFIN_DISCOVERY` | `true` | Responde à descoberta automática dos apps (UDP 7359) |
| `RUSTYFIN_WEB_DIR` | vazio | Pasta contendo a distribuição do `jellyfin-web`. Quando definida, o servidor serve a interface em `/web/` e redireciona `/` para ela. No Docker, monte a pasta no container e informe o caminho interno |
| `RUSTYFIN_JELLYFIN_VERSION` | `10.9.0` sem interface web ou `10.10.0` com ela | Versão da API anunciada aos apps em `/System/Info/Public` e `/System/Info` |
| `RUSTYFIN_LANG` | `en` | Idioma das mensagens do servidor (logs, erros da API, bandeja): `en` ou `pt-BR`. O idioma do sistema não conta. **Para português, defina `RUSTYFIN_LANG=pt-BR`** (no `.env` do Docker ou no `rustyfin.env`) |
| `RUST_LOG` | `rustyfin=info,tower_http=debug` | Nível dos logs. Em INFO, registra método, caminho sem query, `Range`, status e latência até os cabeçalhos da resposta HTTP |

### Jellyfin Web

Use uma pasta dedicada à distribuição compilada do `jellyfin-web`, com `index.html` na raiz.
Os arquivos dessa pasta ficam públicos. Na instalação nativa, defina `RUSTYFIN_WEB_DIR` com o caminho da pasta
e reinicie o serviço. No Docker, crie ou adapte o `docker-compose.override.yml` ao lado do Compose principal:

```yaml
services:
  rustyfin:
    volumes:
      - ./jellyfin-web:/opt/jellyfin-web:ro
```

Defina `RUSTYFIN_WEB_DIR=/opt/jellyfin-web` no `.env`, rode `docker compose up -d` e abra
`http://localhost:8096/web/` no computador do servidor.

Com a pasta configurada, o Rustyfin anuncia `10.10.0`, o mínimo aceito pelo `jellyfin-web 10.11.11`.
Se hospedar a interface em outro servidor, defina `RUSTYFIN_JELLYFIN_VERSION=10.10.0` no Rustyfin.
Para escolher a versão, use três inteiros
separados por pontos, sem sinais, sufixos ou zeros à esquerda. O primeiro deve ser positivo.
Se a variável estiver ausente ou vazia, vale o padrão. Um valor inválido gera um aviso e também usa o padrão.
Essa opção só muda a versão anunciada aos clientes. O painel mostra a versão instalada do Rustyfin.

### Dados e bibliotecas

| Variável | Padrão | Descrição |
|---|---|---|
| `RUSTYFIN_DATA_DIR` | vazio | Pasta única para o banco (`rustyfin.db`), cache (`cache/`) e dados permanentes (`userdata/`), criada se não existir. Pensada para a [instalação direta](instalacao-nativa.md) e serviços. Sem ela, valem `./rustyfin.db` e `./cache` (a pasta de onde o servidor foi iniciado) |
| `DATABASE_URL` | `sqlite://rustyfin.db?mode=rwc` | Banco SQLite (modo WAL) |
| `RUSTYFIN_MEDIA_DIRS` | `/media`, Vídeos do usuário, `./media` | Pastas de mídia separadas por vírgula. **Só vale na primeira execução**, para criar as bibliotecas "Filmes" e "Séries"; depois o banco é a fonte da verdade |
| `RUSTYFIN_CACHE_DIR` | `./cache` | Miniaturas, imagens redimensionadas, legendas extraídas, fotos e sessões HLS |
| `RUSTYFIN_USER_DATA_DIR` | `DATA_DIR/userdata` ou pasta irmã `<cache>.userdata` | Fotos de perfil e legendas baixadas. Deve ficar fora do cache; preserve no backup |
| `RUSTYFIN_CACHE_MAX_BYTES` | `536870912` (512 MiB) | Cota flexível de miniaturas de vídeo, imagens redimensionadas e legendas extraídas. Limpeza a cada 5 minutos quando ocioso, por data de modificação; `0` desliga a limpeza |
| `RUSTYFIN_TRICKPLAY_MAX_BYTES` | `536870912` (512 MiB) | Orçamento de novas miniaturas de avanço; conjuntos anunciados são preservados. `0` impede novas gerações |
| `RUSTYFIN_SCAN_INTERVAL_SECS` | `300` | Scan automático periódico (`0` desliga; `POST /Library/Refresh` sempre funciona). Editável no painel |
| `RUSTYFIN_DIRECT_PLAY_ONLY` | `false` | Modo opt-in que impede executar FFmpeg, inclusive remux/transcode, miniaturas e conversão de legendas; FFprobe continua ativo |
| `RUSTYFIN_DB_MAX_CONNECTIONS` | `10` | Limite de conexões SQLite (2 a 10, valores inválidos usam o padrão) |
| `RUSTYFIN_SCAN_CONCURRENCY` | núcleos (2 a 8) | Arquivos analisados em paralelo (`ffprobe`), valor explícito de 1 a 32; timeout de 60 segundos por análise |
| `RUSTYFIN_SCAN_REQUIRE_MARKER` | `false` | Se ativado, exige o arquivo regular `.rustyfin-media` em cada raiz para proteger o catálogo contra desmontagens |
| `RUSTYFIN_WATCH` | `true` | Monitora as pastas por eventos do sistema de arquivos. O scan periódico continua como reserva, útil em unidades de rede |

### Reprodução

| Variável | Padrão | Descrição |
|---|---|---|
| `RUSTYFIN_PRIORITIZE_PLAYBACK` | `true` | Adia trabalhos de segundo plano durante a reprodução de forma cooperativa; `false` desativa a priorização |
| `RUSTYFIN_FFMPEG` | `ffmpeg` | Executável do ffmpeg |
| `RUSTYFIN_MAX_TRANSCODES` | automático | Transcodificações simultâneas; as excedentes recebem 503. Sem valor (aqui e no painel) o servidor calcula pelo hardware: **4 com GPU**, senão **metade das CPUs, de 2 a 8** (respeita `--cpus` do Docker). Um valor salvo no painel vale sobre o do ambiente |
| `RUSTYFIN_VIDEO_ENCODER` | `auto` | Encoder de vídeo: `auto` (GPU Intel/AMD via VAAPI se houver, senão `libx264`), `libx264`, `h264_vaapi`, `h264_qsv` (experimental). Veja [aceleração por hardware](reproducao.md#aceleração-por-hardware) |
| `RUSTYFIN_PREPARO_MAX_BYTES` | `2147483648` (2 GiB) | Tamanho máximo do cache de [versões preparadas](reproducao.md#áudio-e-versões-preparadas) (MP4 progressivo gerado a pedido do administrador). `0` impede novos preparos |
| `RUSTYFIN_HWACCEL_DEVICE` | `/dev/dri/renderD128` | Dispositivo de renderização da GPU para `h264_vaapi` e `h264_qsv` (Linux) |
| `RUSTYFIN_HWACCEL_DECODE` | `true` | A GPU também decodifica H.264 e HEVC. `false` deixa a decodificação na CPU |

### Acesso

| Variável | Padrão | Descrição |
|---|---|---|
| `RUSTYFIN_ADMIN_PASSWORD` | vazio | Senha extra do painel (HTTP Basic, qualquer usuário). Útil antes de criar um administrador com senha |
| `RUSTYFIN_TRUSTED_PROXIES` | vazio | IPs ou redes (separados por vírgula) dos proxies reversos em que o servidor confia para saber o IP real do cliente (`192.168.1.10` ou `172.28.0.10`, o IP exato do proxy, não a rede toda). Sem isso, requisições com `X-Forwarded-For` são tratadas como da internet. Veja [proxy reverso](proxy-reverso.md) |
| `RUSTYFIN_TRICKPLAY` | `true` | `0` desliga a geração das [miniaturas ao avançar](reproducao.md#miniaturas-ao-avançar-trickplay) |
| `RUSTYFIN_TRICKPLAY_WIDTH` | `320` | Largura de novas miniaturas, 160 ou 320 px. |
| `RUSTYFIN_TRICKPLAY_INTERVAL_SECS` | `10` | Intervalo inteiro de 5 a 60 s para novas miniaturas. |
| `RUSTYFIN_QUICK_CONNECT` | `true` | `0` desliga o [Quick Connect](usuarios-e-seguranca.md#quick-connect) (entrar na TV por um código) |
| `RUSTYFIN_IMAGENS_ANONIMAS` | `true` | Capas e fundos abertos sem token para clientes da rede local (necessário para o Moonfin na TV Samsung). `false` exige token nas imagens e as capas somem nos apps que não o enviam. Veja [usuários e segurança](usuarios-e-seguranca.md) |
| `RUSTYFIN_TOKEN_TTL_DAYS` | `0` (nunca) | Dias sem uso para um dispositivo perder o login e voltar à tela de entrada |

### Metadados (TMDB)

| Variável | Padrão | Descrição |
|---|---|---|
| `TMDB_API_KEY` | vazio | Chave v3 ou token v4 do TMDB. Sem ela, nenhum metadado online é buscado. Também editável no painel |
| `RUSTYFIN_TMDB_LANGUAGE` | `en-US`, ou `pt-BR` com `RUSTYFIN_LANG=pt-BR` | Idioma dos metadados. A classificação indicativa usa o país do idioma (`pt-BR` → Brasil) e cai para os EUA |
| `RUSTYFIN_TMDB_BASE_URL` | `https://api.themoviedb.org/3` | Endereço da API (útil em testes) |
| `RUSTYFIN_TMDB_IMAGE_BASE` | `https://image.tmdb.org/t/p` | Endereço das imagens |
| `RUSTYFIN_ANILIST` | ligado | `0` desliga a busca de metadados de anime no AniList (só as bibliotecas do tipo Anime a usam; veja [anime](anime.md)) |
| `RUSTYFIN_ANILIST_URL` | `https://graphql.anilist.co` | Endereço da API do AniList (útil em testes) |
| `RUSTYFIN_OPENSUBTITLES_API_KEY` | — | Liga o download automático de legendas em português do Brasil e a busca manual pelos apps, via OpenSubtitles (veja [reprodução](reproducao.md#legendas-pt-br-do-opensubtitles)). O valor salvo no painel tem prioridade |
| `RUSTYFIN_OPENSUBTITLES_USERNAME` / `RUSTYFIN_OPENSUBTITLES_PASSWORD` | — | Conta do OpenSubtitles: usa a cota de downloads da conta, maior que a anônima. O valor salvo no painel tem prioridade |
| `RUSTYFIN_OPENSUBTITLES_URL` | `https://api.opensubtitles.com/api/v1` | Endereço da API do OpenSubtitles (útil em testes) |

O servidor consulta o TMDB com o `curl`, que precisa estar no `PATH` (a imagem Docker já o inclui).

Os filmes de uma mesma coleção do TMDB (Jogos Vorazes, Harry Potter...) aparecem agrupados nos apps, na pasta
**Coleções**, e no **Acervo** do painel. Basta haver dois filmes da coleção no acervo; quem já tinha os metadados ganha as
coleções na próxima varredura, que busca de novo os detalhes de cada filme uma vez.

## Configurações do painel

Em **Configurações**:

- **Servidor:** nome, intervalo do scan automático e limite de transcodificações simultâneas.
- **TMDB:** chave de API e idioma.

Valores inválidos são recusados com uma mensagem, sem gravar nada.

O idioma do próprio painel é escolhido em cada navegador: abre em inglês e muda para português pelo botão de idioma na
barra de cima.

## Docker

```yaml
services:
  rustyfin:
    build: .
    ports:
      - "8096:8096"        # HTTP
      - "7359:7359/udp"    # descoberta automática
    volumes:
      - ./data:/data       # banco SQLite e cache
      - ./media:/media     # suas mídias
```

O arquivo `docker-compose.override.yml` (ignorado pelo git) é o lugar para montar pastas do seu PC sem expor caminhos
pessoais no repositório.

### Usando pastas do seu PC no Docker

O container só enxerga o que for **montado como volume**; por isso o seletor de pastas do painel mostra o sistema de
arquivos *do container* (`/media`, `/mnt/...`). Isso é igual ao Jellyfin em Docker. Para usar uma pasta do Windows:

1. No `docker-compose.override.yml`, em `volumes`, adicione (somente leitura):
   `- "C:/Users/SEU_USUARIO/Videos:/mnt/videos:ro"`
2. Rode `docker compose up -d` e, em `/admin` → Bibliotecas, escolha `/mnt/videos` (ou uma subpasta).

Dica: monte uma pasta "pai" (por exemplo `C:/Users/SEU_USUARIO/Downloads:/mnt/downloads:ro`) para poder escolher
qualquer subpasta dela sem editar o compose de novo.

## Bibliotecas

- Cada biblioteca é do tipo **Filmes** ou **Séries** e tem uma ou mais pastas. Criar, renomear e mexer nas pastas
  dispara uma varredura imediata.
- Um arquivo pertence à biblioteca da **pasta mais específica** que o contém. Excluir uma biblioteca não apaga arquivos.
- As mesmas operações existem na API do Jellyfin (`POST/DELETE /Library/VirtualFolders`, `.../Paths`, `.../Name`) e em
  `POST /Library/Refresh`.

## Nomes de arquivo e pastas

| Padrão | Exemplo |
|---|---|
| Filme com ano | `Filme (2020).mkv`, `The.Matrix.1999.1080p.BluRay.mkv` |
| Episódio | `Serie S01E02.mkv`, `Serie 1x04.mkv`, `Serie Temporada 1 Episódio 2.mkv` |
| Por pastas | `Serie/Season 1/S01E02.mkv` |

Os termos de release (`1080p`, `BluRay`, `x264`...) são ignorados. O ano, quando presente no nome do arquivo ou da pasta
da série, separa séries de mesmo nome: `Ghosts (2019)` e `Ghosts (2021)` são séries diferentes.

### Imagens locais

| Para | Arquivo |
|---|---|
| Filme | `<nome>.jpg`, `<nome>-poster.jpg`, `<nome>-fanart.jpg` ou, se o filme está sozinho na pasta, `poster.jpg`/`cover.jpg`/`folder.jpg` e `fanart.jpg`/`backdrop.jpg` |
| Série | `poster.jpg` e `backdrop.jpg` (ou `fanart.jpg`) na pasta da série |
| Temporada | `folder.jpg` na pasta da temporada (`Serie/Season 1/folder.jpg`) |

Sem imagem local nem do TMDB, o servidor gera um quadro do próprio vídeo.

### Legendas

Arquivos `.srt` com o mesmo nome do vídeo (`Filme.srt` ao lado de `Filme.mkv`) são detectados na varredura.
Veja também [reprodução](reproducao.md#legendas).

## Requisitos opcionais no `PATH`

- `ffmpeg` e `ffprobe`: duração, codecs, trilhas, miniaturas, legendas, remux e transcode. Sem eles, o servidor continua
  em Direct Play e os campos de mídia ficam vazios.
- `curl`: consultas ao TMDB e download de imagens.


## Proteção de mídia removível e de rede

Para armazenamento que pode desaparecer deixando o diretório do ponto de montagem ainda existente, habilite `RUSTYFIN_SCAN_REQUIRE_MARKER=1` antes de iniciar o servidor. Com cada unidade/compartilhamento realmente montado, crie um arquivo regular vazio chamado `.rustyfin-media` diretamente em **cada raiz de mídia configurada** (inclusive raízes aninhadas), por exemplo `touch /mnt/media/.rustyfin-media`. Não deixe o marcador no diretório subjacente quando a unidade estiver desmontada. O conteúdo do marcador não importa; links simbólicos não são aceitos.

Sem marcador ou acesso à raiz, o Rustyfin pula a pasta (inclusive na varredura de uma raiz ancestral) e suspende a remoção automática de órfãos e a reassociação quando a enumeração está incompleta. Revalida as raízes antes da reassociação, antes de indexar cada raiz e antes da limpeza. Outras raízes disponíveis ainda podem ser indexadas; erros de indexação também bloqueiam a limpeza. Ao reconectar a unidade correta, faça um novo scan. Uma exclusão real continua sendo processada se o marcador e todas as raízes permanecerem disponíveis.

O modo é opt-in para instalações existentes, configurável por ambiente ou pela opção `require_marker` do serviço OpenWrt. Os painéis Android e web avisam sobre scans incompletos mesmo sem o modo; o Android ainda não possui controle nativo para habilitá-lo. O último resultado da API administrativa reinicia com o serviço. É uma proteção por melhor esforço, não um snapshot de sistema de arquivos nem substituto de backup: uma desconexão entre verificações ou um marcador em volume incorreto pode não ser identificada.
