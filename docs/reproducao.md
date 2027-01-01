# Reprodução

> 🇺🇸 [Read in English](en/playback.md)

Quando um app vai tocar um item, ele envia ao servidor o seu `DeviceProfile` (contêineres, codecs e limite de bitrate
que o aparelho aceita) em `POST /Items/{id}/PlaybackInfo`. O Rustyfin compara o perfil com o arquivo e escolhe a forma
de entrega menos custosa.

## As três formas

| Forma | Quando | Custo |
|---|---|---|
| **Direct Play** | O aparelho aceita o contêiner, o vídeo e o áudio como estão e o bitrate cabe no limite | Nenhum: o arquivo é entregue com HTTP `Range` |
| **Remux** | O vídeo é aceito, mas o áudio ou o contêiner não (ex.: HEVC + DTS) | Baixo: o vídeo é **copiado** e só o áudio/contêiner mudam |
| **Transcode** | O codec de vídeo não é aceito ou o bitrate do arquivo passa do limite do cliente | Alto: o vídeo é recodificado para H.264 |

Sem `ffmpeg`, o servidor continua só em Direct Play. O limite de transcodificações simultâneas é
`RUSTYFIN_MAX_TRANSCODES` (as excedentes recebem 503); sem valor, o servidor o calcula pelo hardware (veja
[aceleração por hardware](#aceleração-por-hardware)).

Além dos codecs, o servidor respeita os `CodecProfiles` do aparelho: profundidade de cor, level, perfil, HDR e canais
de áudio (largura e altura ainda não, porque o transcode não redimensiona). No remux para MPEG-TS, só vídeo H.264, HEVC
ou MPEG-2 e áudio AAC, AC3, E-AC3 ou MP3 são copiados. O áudio convertido sai em AAC estéreo, ou em até 5.1 quando o app
declara `MaxAudioChannels` maior que 2.

## Direct Play

- Responde `Range` com `206`, trata faixas inválidas com `416` e informa `Accept-Ranges`, `Content-Range`,
  `Last-Modified` e `ETag`. A leitura é em blocos de 256 KB, sem carregar o arquivo na memória.
- Os arquivos MP4, M4V e MOV são informados ao cliente como contêiner `mov`, como o Jellyfin faz. O player da TV Samsung
  só lê esses arquivos por trechos (índice no fim do arquivo, várias conexões) quando a URL termina em `.mov`.

## HLS

Quando o perfil do cliente pede HLS, a entrega é por `master.m3u8` → `main.m3u8` → segmentos de 6 segundos.

- **MPEG-TS** por padrão; **fMP4** quando o perfil pede MP4 com protocolo HLS.
- **Transcode completo:** a playlist é **VOD**, com todos os segmentos listados desde o início, e os segmentos são gerados
  sob demanda. Ao avançar ou voltar para um ponto que o `ffmpeg` não vai alcançar, ele é reiniciado exatamente no
  segmento pedido. Uma sessão ociosa que foi encerrada é recriada ao pedir um segmento.
- **Remux:** como os cortes dependem dos quadros-chave do arquivo, a playlist cresce conforme o `ffmpeg` produz, e o
  avanço fica limitado ao trecho já gerado.
- **ABR:** quando o HLS recodifica um vídeo com 360 pixels de altura ou mais e há 2 Mbps ou mais para o vídeo, o player
  recebe duas qualidades (original e metade da altura) para adaptar o bitrate. As duas saem de um único processo.
- Sessões HLS ociosas são encerradas após 90 segundos e apagadas. O servidor confirma a saída do processo antes de reutilizar a vaga/pasta. A limpeza de uma pasta renomeada ocorre em segundo plano. Se a renomeação falhar, a pasta é preservada e uma nova sessão EVENT naquele caminho é recusada até ser possível limpá-la. Uma nova consulta à playlist pode repetir uma falha inicial de EVENT uma vez, apenas se nenhuma playlist foi gerada.

## Stream progressivo

Perfis que não usam HLS recebem um stream progressivo (MKV, MP4 fragmentado ou TS) por pipe. O processo morre junto com
a conexão do cliente. Cada tentativa tem até 20 s para produzir a saída inicial, antes do HTTP 200. Um encoder de hardware pode reservar até 16 KiB de saída inicial, para detectar uma falha mesmo se o contêiner já começou a escrever cabeçalhos. Se falhar e o processo tiver terminado, tenta `libx264` uma vez com a mesma vaga e parâmetros. Remux nunca muda para transcode.

Depois de enviar bytes ao cliente, não é possível trocar o encoder no mesmo corpo HTTP: uma falha interrompe o stream e o cliente precisa de uma nova requisição. Não há timeout durante a reprodução normal.

## Legendas

| Origem | Como é entregue |
|---|---|
| Arquivo `.srt` ao lado do vídeo (`Filme.srt` ou `Filme.pt-BR.srt`) | Faixa externa, detectada na varredura. `Filme.pt-BR.srt` (também `.pt`, `.por`, `.pob`) tem preferência e é anunciada em português |
| Texto embutido (SRT, ASS, mov_text, WebVTT) | Extraída pelo `ffmpeg` sob demanda como SRT, VTT ou ASS e guardada em cache; anunciada como `External` |
| Imagem embutida (PGS, DVD) | **Queimada no vídeo** quando selecionada, o que força transcode |
| ASS/SSA embutida (estilos completos) | **Queimada no vídeo** somente quando o cliente solicita `SubtitleProfiles.Method=Encode` e FFmpeg dispõe do filtro `subtitles` (libass) |

A rota de legendas é `/Videos/{id}/{fonte}/Subtitles/{n}/Stream.{srt|vtt|ass}`.
Faixas forçadas e o título de cada faixa são informados aos apps.

O modo ASS/SSA estilizado é opt-in, requer decodificação/filtro e codificação de vídeo, e
preserva as fontes que o libass conseguir resolver (incluindo anexos da mídia quando disponíveis).
O servidor valida o índice na mídia autorizada e retoma a linha do tempo original no filtro ao
buscar outro segmento. Sem libass, não anuncia `DeliveryMethod=Encode` para ASS/SSA;
o cliente pode continuar usando a legenda externa ou SRT. O FFmpeg empacotado para Android
ainda não é compilado com libass, portanto esse alvo necessita uma etapa de build e testes própria.
A implementação inicial trata ASS/SSA **embutida**, não sidecars ASS.

Validação experimental: `python tools/ci/smoke-ass-burn.py` usa FFmpeg com libass,
duas faixas sintéticas e verifica cor/posição após seek com nome de arquivo que exige escape.
Rode também a suíte Rust e teste o HLS real pelo Docker antes de liberar.

### Legendas pt-BR do OpenSubtitles

Opcional e desligado por padrão. Com uma chave do [OpenSubtitles](https://www.opensubtitles.com/consumers) (crie um
*consumer*), o servidor baixa sozinho legendas em **português do Brasil** para os filmes e episódios que ainda não têm
nenhuma. Configure em **Configurações → Legendas pt-BR (OpenSubtitles)** no painel: a chave e, opcionalmente, o usuário
e a senha da conta (a cota da conta é maior que a anônima, por IP). Funciona também no app Android. As variáveis de
ambiente continuam valendo quando o painel está em branco:

```env
RUSTYFIN_OPENSUBTITLES_API_KEY=sua-chave
RUSTYFIN_OPENSUBTITLES_USERNAME=usuario
RUSTYFIN_OPENSUBTITLES_PASSWORD=senha
```

- **Quando:** depois de cada varredura, até 25 itens por vez, dos adicionados mais recentemente para os mais antigos.
- **Quem fica de fora:** títulos com legenda em português embutida (as forçadas não contam) e títulos com qualquer `.srt`
  ao lado do vídeo. Um `Filme.srt` sem idioma no nome conta como legenda existente.
- **Como escolhe:** busca pelo ID do TMDB (filme, ou série + temporada + episódio) e pelo hash do arquivo, e prefere a
  legenda feita para o mesmo arquivo, depois a sem descrições para surdos, depois a mais baixada. Sem ID do TMDB, só
  aceita uma legenda com o hash igual. Traduções automáticas (máquina ou IA) e legendas só de trechos estrangeiros são
  descartadas.
- **Onde grava:** em `Filme.pt-BR.srt`, ao lado do vídeo. Se a pasta for só de leitura (montagem `:ro` no Docker), a
  legenda vai para `cache/legendas/` e continua ligada ao título. Uma legenda existente nunca é substituída.
- **Cota:** o OpenSubtitles limita os downloads por dia. Quando a cota acaba, o servidor para até a meia-noite (UTC),
  quando ela é renovada. Títulos sem resultado são consultados de novo depois de 7 dias.
- **Sincronia:** sem o hash igual, a legenda pode sair adiantada ou atrasada. Ajuste em
  [Corrigir uma faixa SRT](#corrigir-uma-faixa-srt).
- **Privacidade:** só os IDs do TMDB, a temporada, o episódio e o hash do arquivo são enviados.

### Busca manual pelos apps

Com a mesma chave, administradores podem procurar e escolher a legenda no próprio app (no Moonfin, **Legendas →
Download**), em qualquer idioma. Cada escolha vira uma faixa externa a mais, guardada em `cache/legendas/manuais/`:
nada é alterado nas pastas de mídia. Sem resultado pelo ID do TMDB e pelo hash, o título é procurado pelo nome. A busca
envia o idioma e os mesmos dados do download automático; nesse segundo caso, também o nome do título.

### Corrigir uma faixa SRT

Em **Diagnóstico → Ajustar legenda SRT**, busque o título e selecione uma faixa SRT externa ou
embutida. Em **Atraso fixo**, use um valor positivo para atrasar e negativo para adiantar a faixa.
Em **Desvio progressivo**, informe quando duas falas começam na legenda original e no vídeo.
Confira a prévia nos dois pontos e salve.

O ajuste fica no SQLite por item e faixa, e vale para todos os usuários. Reabra a reprodução no app
para buscar a faixa atualizada. **Remover ajuste** volta a servir a temporização original. O Rustyfin
preserva o arquivo e ignora o ajuste se a assinatura da origem mudar. O editor aceita SRT UTF-8 de até
2 MiB. A prévia de vídeo depende do suporte do navegador ao arquivo original.

## Aceleração por hardware

O transcode usa `libx264` (processador) por padrão. Com uma **GPU Intel** (Quick Sync) ou **AMD**, o Rustyfin usa a GPU
para decodificar e codificar, o que libera a CPU e atende mais sessões ao mesmo tempo.

O encoder padrão é `auto`: na subida o servidor procura a GPU, codifica um quadro de teste e, se funcionar, a usa; se não,
continua no processador (`libx264`), sem erro. O log mostra a decisão (por exemplo `Aceleração por hardware ativa: h264_qsv (decodifica e
codifica na GPU)`), e o painel mostra o encoder em uso.

| Onde o Rustyfin roda | Encoder escolhido por `auto` | O que é preciso |
|---|---|---|
| **Linux ou Docker no Linux** | `h264_vaapi` | GPU repassada ao container (veja abaixo); a imagem já traz os drivers Intel |
| **Windows (direto, sem Docker)** | `h264_qsv` (Quick Sync, via D3D11) | um `ffmpeg` com QSV em `RUSTYFIN_FFMPEG` e o `ffprobe` ao lado |
| **Docker Desktop no Windows ou WSL2** | `libx264` | nada: o Docker Desktop não repassa a GPU Intel (o Jellyfin também não consegue) |

**Como ativar no Docker (Linux):** rode, na pasta do projeto, uma vez:

```bash
sh tools/gpu-setup.sh
docker compose up -d
```

O script detecta a GPU (`/dev/dri/renderD*`), descobre o grupo dono dela e grava no `.env` o `RENDER_GID` e o `COMPOSE_FILE`
com o [`docker-compose.gpu.yml`](../docker-compose.gpu.yml), que repassa `/dev/dri` ao container e acrescenta esse grupo
(`group_add`). Pode ser repetido sem problema. Depois procure no log a linha `Aceleração por hardware ativa`.
Para conferir a GPU dentro do container: `docker compose exec rustyfin vainfo --display drm --device /dev/dri/renderD128`.
A imagem traz os drivers Intel (`iHD` para Gen9 em diante e Arc, `i965` para as mais antigas).

Se a GPU existe mas o container não tem permissão (faltou o `group_add`), o log avisa e diz qual grupo adicionar, e o
servidor segue em software.

**Diagnóstico:** `docker compose exec rustyfin sh /app/gpu-check.sh` testa o dispositivo, a permissão, o `vainfo`, a codificação
e a decodificação na GPU e mede a velocidade contra o `libx264`, e imprime um resumo para colar numa issue. Não altera nada.

**Limite de sessões:** sem `RUSTYFIN_MAX_TRANSCODES` definido, o servidor escolhe quantas transcodificações simultâneas
aceitar pelo hardware: 4 com GPU, senão metade das CPUs (de 2 a 8). O valor em uso aparece no log e no painel.

**Como funciona:** com um vídeo H.264 de 8 bits ou HEVC de 8 ou 10 bits (4:2:0) a GPU decodifica, converte o formato e
codifica sem que os quadros passem pela CPU. Legendas queimadas, HDR para SDR e ABR precisam dos quadros na CPU: nesses
casos, e para os codecs que a GPU não decodifica (H.264 de 10 bits, VP9, AV1...), o ffmpeg decodifica e filtra na CPU e só
então envia os quadros à GPU para codificar. O vídeo copiado (remux) nunca usa a GPU. Na subida o servidor testa a
decodificação com um vídeo de exemplo; se ela falhar, a GPU só codifica.

**Se a GPU falhar no meio da reprodução:** quando o ffmpeg com GPU encerra com erro numa sessão HLS, o servidor refaz a sessão em
software (`libx264`) no mesmo ponto, registra um aviso no log e o player recebe o segmento sem perceber (só demora um pouco
mais). No stream progressivo, a volta automática para software existe apenas no início, antes de enviar bytes (ver acima).

**Opções:** `RUSTYFIN_VIDEO_ENCODER=h264_vaapi` força o VAAPI, e `h264_qsv` usa o Quick Sync (no Linux o VAAPI é o caminho mais
simples, com o mesmo resultado em GPU Intel). Se o encoder escolhido não funcionar, o servidor registra o motivo e volta para
`libx264`. `RUSTYFIN_HWACCEL_DECODE=false` mantém a decodificação na CPU, e `RUSTYFIN_HWACCEL_DEVICE` escolhe outro dispositivo.
NVIDIA (`h264_nvenc`) pode ser usada pelo mesmo mecanismo de encoder, mas não é o foco nem está testada.

**Resultado medido** (Intel UHD Tiger Lake, Rustyfin nativo no Windows, 3 minutos de um filme 1080p reduzidos a 700 kbps):

| Modo | Velocidade | CPU do sistema |
|---|---|---|
| `libx264` | ≈ 7× o tempo real | ≈ 85% |
| Quick Sync, só codifica na GPU | ≈ 6,7× | ≈ 52% |
| Quick Sync, decodifica e codifica na GPU | ≈ 11,5× | ≈ 21% |

### Windows

- **Docker Desktop (WSL2):** a GPU Intel não é repassada ao container (só o `/dev/dxg`, que serve à NVIDIA). O Rustyfin
  detecta isso, avisa no log e transcodifica em software. O Jellyfin tem a mesma limitação.
- **NVIDIA no Docker Desktop:** o `--gpus all` funciona com WSL 2 ([documentação](https://docs.docker.com/desktop/features/gpu/),
  só NVIDIA). O `h264_nvenc` roda dentro do container, mas sem ganho: a decodificação fica na CPU (medido 5,2× contra 5,1×).
- **Rustyfin direto no Windows:** o Quick Sync funciona. Você precisa de uma GPU Intel com o driver atualizado, de um
  `ffmpeg` com QSV (por exemplo os builds `win64-gpl` do projeto `FFmpeg-Builds`, usados nos testes) com o `ffprobe` na mesma
  pasta, e de:

  ```powershell
  $env:RUSTYFIN_FFMPEG = "C:\ffmpeg\bin\ffmpeg.exe"
  $env:PATH = "C:\ffmpeg\bin;" + $env:PATH      # o scanner chama o ffprobe pelo PATH
  $env:RUSTYFIN_MEDIA_DIRS = "D:\Filmes"
  .\rustyfin.exe
  ```

  O encoder `auto` escolhe `h264_qsv` e o log mostra `Aceleração por hardware ativa: h264_qsv`. O dispositivo vem do D3D11
  (`vendor_id=0x8086`), então em notebooks com GPU Intel e NVIDIA o Quick Sync usa a Intel.

**O que foi testado na GPU Intel real** (o `tools/gpu_test/gpu_test.py` repete tudo isto na sua máquina, veja [o README](../tools/gpu_test/README.md)) (Rustyfin nativo no Windows, Quick Sync, vídeos sintéticos de 1080p): H.264 de 8 e de
10 bits, HEVC de 8 e de 10 bits, HDR10 com conversão para SDR, VP9, segmentos HLS de 6 s exatos, avanço para qualquer ponto,
ABR com duas qualidades, segmentos fMP4, stream progressivo, três sessões simultâneas (4,8× cada usando ~34% da CPU, contra
2,5× cada e ~97% do `libx264`) e a volta para software com uma GPU que falha. Também foram testados 4K, AV1, vídeo
entrelaçado e legenda de imagem (PGS) queimada:

| Origem (1080p, salvo 4K) | `libx264` | Quick Sync | Como a GPU trabalha |
|---|---|---|---|
| 4K H.264 e HEVC | 2,3× | **3,1×** | decodifica e codifica na GPU |
| AV1 | **8,8×** | 4,4× | decodifica na CPU, codifica na GPU (a GPU não decodifica AV1 neste Gen12) |
| H.264 entrelaçado | **12,9×** | 8,9× | decodifica e codifica na GPU |
| Legenda PGS queimada (H.264 / HEVC) | 3,3× / 4,0× | 3,1× / 4,1× | decodifica na CPU, filtra na CPU, codifica na GPU |

A legenda queimada saiu no vídeo nos dois casos (a região do retângulo ficou branca, ~253 contra ~130 sem a legenda). Nos
casos em que a CPU decodifica, o Quick Sync não ganha em velocidade numa CPU forte (aqui, 16 threads); o ganho está em
poupar a CPU (por volta da metade). Os números são de uma sessão única, não de várias ao mesmo tempo.

> **Estado da validação:** o Quick Sync foi exercitado numa GPU Intel real. O VAAPI no Linux é coberto por testes dos comandos
> e dos fallbacks e ainda não foi exercitado numa GPU real. Se você testar numa máquina Linux com GPU Intel ou AMD, rode
> `docker compose exec rustyfin sh /app/gpu-check.sh` e relate o resumo numa issue.

## HDR

Ao recodificar vídeo HDR PQ ou HLG, o `ffmpeg` (com os filtros `zscale` e `tonemap`) converte para SDR BT.709. Com vídeo
copiado, o HDR é mantido.

## Imagens

- Capas e fundos locais ou do TMDB; sem elas, um quadro do vídeo, gerado em segundo plano depois de cada varredura.
- `maxWidth`, `maxHeight`, `quality` e `format` (`webp`/`jpg`) redimensionam e convertem para **WebP** sob demanda (também negociado automaticamente via `Accept: image/webp`), com cache em disco, `ETag`, `Vary: Accept` e resposta `304`.
- **Cache no cliente:** as imagens saem com `Cache-Control: private, max-age=86400`. O app guarda cada capa por um dia sem
  perguntar ao servidor, o que evita refazer os pedidos ao rolar uma grade ou voltar a uma tela, e depois revalida com o
  `ETag`. Uma capa trocada na pasta aparece em até um dia (ou ao limpar o cache do app).

## Estado de reprodução

Progresso, "assistido", favoritos e contagem de reproduções são gravados **por usuário** por
`Sessions/Playing`, `.../Progress` e `.../Stopped`. Um item é dado como assistido ao passar de 90% da duração.


## Idioma do áudio e da legenda

Cada usuário pode ter **preferências de idioma**, que o servidor aplica ao iniciar a reprodução, indicando ao app as faixas padrão. Em séries, o servidor também **lembra automaticamente a última escolha de áudio e legenda por série** (pelo idioma e flag de legenda forçada ou desligada), aplicando-a nos próximos episódios antes de recorrer à preferência global.
`DefaultAudioStreamIndex` e `DefaultSubtitleStreamIndex` (o app pode ignorar a indicação se o usuário escolher outra faixa).
Elas se editam no painel (`/admin` → **Usuários** → **Permissões**) ou no próprio app, em **Configurações → Reprodução**
(quem grava `UserConfiguration`: o app Jellyfin e os clientes baseados nele).

| Opção | Efeito |
|---|---|
| Idioma do áudio + desligar "tocar a faixa padrão" | A primeira faixa de áudio nesse idioma. Com "tocar a faixa padrão" ligada (o padrão do Jellyfin), o idioma não manda e vale a faixa padrão do arquivo |
| Legendas: **Padrão do arquivo** | O servidor não indica nada; vale a faixa padrão ou forçada do arquivo |
| Legendas: **Inteligente** | Legenda no idioma escolhido só quando o áudio que vai tocar é de outro idioma; com o áudio já nesse idioma, nenhuma |
| Legendas: **Só as forçadas** | Só a legenda forçada (falas em outro idioma), de preferência no idioma escolhido |
| Legendas: **Sempre** | Sempre uma legenda, de preferência a completa no idioma escolhido |
| Legendas: **Nunca** | Nenhuma legenda |

Os idiomas valem por equivalência: `pt`, `pt-BR`, `por` e `pob` são o mesmo, assim como `ja` e `jpn`, `en` e `eng`. Quem não
escolheu nada nas bibliotecas de [anime](anime.md) recebe áudio japonês e legenda em português (Inteligente).

## Miniaturas ao avançar (trickplay)

Ao arrastar a barra de progresso, os apps do Jellyfin mostram a cena de cada posição. O Rustyfin gera essas miniaturas
sozinho: por padrão, **uma a cada 10 segundos**, de 320 pixels de largura, em folhas de 10 x 10 miniaturas (JPEG),
guardadas em `<cache>/trickplay/<id>/<largura>/`. Os detalhes anunciam a largura e o intervalo reais em `Trickplay`;
as folhas saem em `GET /Videos/{id}/Trickplay/{largura}/{n}.jpg`.

A partir da v0.60.0, é possível optar por um perfil menor nas novas gerações (por exemplo, em um NAS Linux):

```sh
RUSTYFIN_TRICKPLAY_WIDTH=160
RUSTYFIN_TRICKPLAY_INTERVAL_SECS=30
RUSTYFIN_TRICKPLAY_MAX_BYTES=67108864
```

Configure as variáveis no ambiente do serviço (no Docker, no `.env`) e reinicie o servidor. A largura aceita
160 ou 320 px; o intervalo aceita inteiros entre 5 e 60 s. Valores inválidos usam o padrão de cada opção.
Uma miniatura de 160 px tem cerca de 1/4 dos pixels da de 320 px na mesma proporção; em 30 s há 1/3 das
miniaturas de 10 s. O ganho real de espaço/CPU depende do vídeo e da compressão e não foi medido em aparelhos.
Os conjuntos já anunciados continuam válidos, com seus parâmetros originais; não são recalculados só por mudar
a configuração. O modo Direct Play exclusivo impede novas gerações, mesmo com essas variáveis.

- **Em segundo plano e sem atrapalhar quem assiste:** depois de cada varredura, o servidor gera os títulos pendentes, **um por
  vez**, com uma thread do ffmpeg (só quadros-chave, o que é rápido), e **espera enquanto houver sessão de transcodificação**.
  O mais novo primeiro. Um filme de duas horas leva de segundos a poucos minutos, conforme o formato.
- **Só aparecem quando prontas:** um título sem folhas não anuncia `Trickplay`, e o app não mostra a prévia. Vídeos com menos de
  dois minutos não ganham miniaturas.
- **Sempre em sincronia com o arquivo:** se o arquivo é trocado (tamanho ou duração diferentes), as folhas são apagadas e
  refeitas; se só mudou de pasta, são mantidas. Pastas de títulos que deixaram de existir são limpas.
- **Espaço:** no perfil padrão, cerca de 3 a 8 MB por hora de vídeo, conforme o conteúdo. A cota limita
  novas gerações, não apaga conjuntos existentes. `RUSTYFIN_TRICKPLAY=0` desliga a geração.
- Um título em que o ffmpeg falhou (ou sem vídeo) fica sem miniaturas até o arquivo mudar; o motivo aparece no log como
  "Miniaturas de avanço ... não geradas".

## Capítulos e pular abertura e créditos

O Rustyfin lê os capítulos do arquivo (MKV e MP4 com capítulos) na varredura e os entrega nos detalhes do item. Quando o
**nome** de um capítulo indica um trecho a pular, ele vira um segmento em `GET /MediaSegments/{id}`, e os apps do Jellyfin
com suporte a segmentos (como o Android TV 0.18 e os clientes baseados nele) mostram o botão de pular:

| Segmento | Nomes de capítulo reconhecidos |
|---|---|
| `Intro` | `Intro`, `Opening`, `Abertura`, `OP`, `OP1`, `Main Title` |
| `Outro` | `Credits`, `Créditos`, `Ending`, `End Credits`, `Encerramento`, `Outro`, `ED`, `ED1`, `Closing` |
| `Recap` | `Recap`, `Previously`, `Anteriormente`, `Resumo` |
| `Preview` | `Preview`, `Next Time`, `Prévia`, `Teaser`, `Próximo` |

O nome vale inteiro, ou seguido só de um número (`Opening 1`): "Introduction to the Dragon" não é uma abertura. Cada segmento
vai do início do capítulo até o início do seguinte (ou o fim do vídeo), e capítulos seguidos do mesmo tipo (`ED1`, `ED2`)
formam um só.

- **Arquivos sem capítulos nomeados** (a maioria dos downloads) não têm botão de pular. A detecção da abertura repetida pelo áudio
  é a próxima etapa do [roadmap](../ROADMAP.md#-foco-em-reprodução-prioridades).
- Na primeira subida depois de atualizar, os títulos já indexados são inspecionados de novo, uma única vez, para ler os
  capítulos. Dá para editar os capítulos de um MKV com o MKVToolNix, ou adicionar `[CHAPTER]` em um arquivo de metadados do
  ffmpeg, e a varredura seguinte reflete a mudança quando o arquivo é alterado.

## Áudio e versões preparadas

O ajuste de legenda só funciona depois que o hash do arquivo foi calculado em segundo plano (logo após a primeira varredura
ele ainda está pendente e o painel avisa para tentar de novo).

Em **Diagnóstico → Versões recomendadas**, o servidor recomenda MP4 progressivo após duas
sessões relatadas com a mesma configuração elegível. O preparo usa a faixa de áudio padrão,
H.264 e AAC. O cache padrão é de 2 GiB, ajustável com `RUSTYFIN_PREPARO_MAX_BYTES`.
Se uma sessão relatar atividade, o preparo interrompe a conversão e recomeça quando o servidor
estiver ocioso. O arquivo original é preservado. Recomendações e trabalhos em andamento ficam
em memória. A versão pronta é usada em novas reproduções compatíveis a partir do início.
