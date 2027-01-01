# 🗺️ Rustyfin - Roadmap de Desenvolvimento

> **Objetivo:** Criar um servidor de mídia ultraleve em Rust (baixo consumo de RAM/CPU, zero GC) rodando em `localhost`, com **100% de compatibilidade** com clientes do ecossistema Jellyfin (foco inicial: **Moonfin**, **Swiftfin**, **Findroid** e **Jellyfin Media Player**).

---

## 🎯 Filosofia do Projeto
- **Localhost First:** Sem complexidade desnecessária de certificados TLS, proxies reversos ou autenticação multi-tenant pesada no início.
- **Direct Play Prioritário:** Quase todos os clientes modernos (especialmente Moonfin via MPV/AVPlayer) suportam Direct Play nativo de MKV, HEVC, AV1 e legendas ASS. O servidor deve focar em **HTTP Range Requests** de altíssima velocidade.
- **Eficiência Extrema:** Consumo alvo de RAM em repouso < 30 MB e inicialização em milissegundos.
- **Single Binary:** Um único executável com banco SQLite embutido (modo WAL).

---

## 📅 Fases do Desenvolvimento

### Fase 1: Fundação & Handshake Jellyfin (Concluída / Em Andamento)
- [x] Estruturação do projeto Cargo e arquitetura modular.
- [x] Banco de dados SQLite com modo WAL (`sqlx` / `rusqlite`).
- [x] Rotas de Descoberta e Info do Servidor:
  - `GET /System/Info/Public`
  - `GET /System/Info`
  - `GET /System/Ping`
- [x] Rotas de Autenticação para Localhost:
  - `GET /Users/Public`
  - `POST /Users/AuthenticateByName` (login automático / sem senha no modo local)
  - `GET /Users/{id}`

### Fase 2: Scanner de Mídia & Indexação (Implementada)
- [x] Varredura de pastas configuradas (`walkdir` em `spawn_blocking`), incremental por tamanho/mtime e com remoção de arquivos ausentes.
- [x] Extração de metadados:
  - [x] Duração, resolução e codecs principais via `ffprobe` (sem ffprobe: campos ficam vazios e o item é reinspecionado no próximo scan).
  - [x] Todas as trilhas de áudio/legenda com canais, idioma, título e flags default/forçada (trilhas antigas são reinspecionadas uma vez).
  - [x] Limpeza de título, ano e tags de release; detecção de episódios (`S01E02`, `1x02`, pastas `Serie/Season 1`).
- [x] Indexação de bibliotecas no SQLite:
  - [x] UUIDs determinísticos (v5 do caminho).
  - Armazenamento de metadados (duração em ticks, resolução, canais de áudio, legendas).
- [x] Rotas de navegação da biblioteca (paginação/ordenação/filtros em SQL, `Items/Resume`, `Items/Latest`):
  - `GET /Users/{userId}/Views` (exposição de pastas: "Filmes", "Séries", "Animes")
  - `GET /Users/{userId}/Items` (listagem com paginação e ordenação)
  - `GET /Items/{id}` (detalhes de um item específico)

#### Melhorias da revisão do scanner

- [x] Reaproveitar a listagem de cada pasta durante a varredura ao localizar vídeos, capas e legendas. Isso evita repetir leituras em pastas com muitos arquivos e em montagens lentas.
- [x] Agrupar episódios com e sem ano da mesma série quando a associação for inequívoca. Manter separadas séries homônimas de anos distintos.

- [x] Limitar o número de tarefas do scanner e interromper FFprobe bloqueado após 60 segundos.
- [x] Separar fotos de perfil e legendas baixadas dos caches descartáveis, com migração dos arquivos referenciados.
- [x] Priorizar a reprodução sobre operações automáticas pesadas e limitar caches recriáveis; impedir excesso de geração de trickplay.

### Fase 2b: Autoscan & Metadados Online
- [x] Scan automático periódico (`RUSTYFIN_SCAN_INTERVAL_SECS`), por eventos de arquivo e sob demanda (`POST /Library/Refresh`, `/Items/{id}/Refresh`).
- [x] Provider TMDB opcional (`TMDB_API_KEY`): sinopse, nota, gêneros, ano, título localizado e posters/backdrops com cache em disco; episódios usam nome/sinopse/still do episódio.
- [x] **Hierarquia de séries**: itens virtuais `Series` e `Season` (IDs determinísticos), view "Séries" (`tvshows`), `ParentId` por série/temporada, `/Shows/{id}/Seasons`, `/Shows/{id}/Episodes` (`seasonId`/`season`), `/Shows/NextUp`, contagem de não assistidos e imagens da série/temporada.
- [x] Poster e backdrop locais da série (`poster.jpg`, `backdrop.jpg` ou `fanart.jpg`) e capa da temporada (`folder.jpg`), com fallback para TMDB.
- [x] Elenco (20 atores), diretores e roteiristas, estúdios, classificação indicativa (do país do idioma configurado, depois US), slogan e trailers do YouTube, via TMDB (`append_to_response`). Itens e séries já enriquecidos são completados em segundo plano. Fotos das pessoas (`PrimaryImageTag` e `/Items/{id}/Images/Primary`, baixadas do TMDB na primeira requisição e guardadas em cache, com `maxWidth` e ETag).
- [x] Scan por eventos do sistema de arquivos (`notify`, com debounce de 3 s), mantendo o polling como reserva (`RUSTYFIN_WATCH=false` desativa o watcher).

### Fase 2c: Compatibilidade com clientes 10.9+
- [x] `UserViews`, `Items/Latest`, `QuickConnect/Enabled`, `Branding/Css`, `Library/MediaFolders`, `System/Endpoint`, `Sessions`, `Playback/BitrateTest`, `Items/{id}/Download`, `PlaybackInfo` via GET.
- [x] Marcar assistido/não assistido e favoritos (filmes, episódios, séries e temporadas), `Filters=IsFavorite`.
- [x] Nomes de episódio em várias formas: `S01E02`, `1x02`, `Temporada 1 Episódio 2`, `Season 1 Episode 2`, `T1 E2`.
- [x] Respostas vazias válidas para `Genres`, `Studios`, `Persons`, `Similar`, `Intros`, `ThemeMedia`, `Items/Filters` (e `MediaSegments`, até a 0.30.x; a partir da 0.31.0 vem dos capítulos).
- [x] Validado no **Moonfin 3.0.0 (Android)**: conexão, login, home com destaques, bibliotecas Filmes/Séries (série → temporada → episódio, NextUp), Direct Play com seek, transcode HLS por limite de bitrate, marcar assistido, WebSocket `/socket`.
- Validação manual opcional: testar a compatibilidade com Swiftfin, Findroid e TV. `Moonfin/*` e `Plugins/*` retornam 404 de propósito (plugin do servidor não instalado).
- [x] Descoberta automática (UDP 7359, protocolo "who is JellyfinServer?"): validada no Moonfin. No Docker defina `RUSTYFIN_PUBLIC_URL` (IP do PC) no `.env`; o app esconde da lista "descobertos" os servidores já salvos.
- [x] `GenreItems`, `Studios`, `People`, `OfficialRating`, `Taglines` e `RemoteTrailers` nos itens; listas `/Genres`, `/Studios`, `/Persons` (com `PersonTypes`, busca e paginação) e `/Items/Filters`; filtros `Genres`, `Years` e `OfficialRatings` em `/Items` (filmes, séries e episódios).

### Fase 2d: Administração (Implementada)
- [x] Bibliotecas e configurações persistidas no banco (`libraries`, `library_paths`, `settings`), com migração e *seed* a partir do ambiente.
- [x] Rotas `/Library/VirtualFolders` (criar, listar, excluir, adicionar/remover pasta, renomear) compatíveis com o Jellyfin; uma biblioteca por pasta e item atribuído à mais específica.
- [x] Painel web `/admin` embutido no binário: bibliotecas, seletor de pastas, TMDB, status e scan.
- [x] Acesso só de rede privada/loopback; senha opcional (`RUSTYFIN_ADMIN_PASSWORD`).
- [x] **Usuários e senhas**: Argon2, tokens por dispositivo validados em toda rota (exceto rotas públicas, como login e avatares), limite de tentativas, progresso e favoritos por usuário, acesso por biblioteca, administradores, painel com login.
- [x] Revisão de segurança/correção (Argus, v0.2.0): limpeza do scan, login sem senha só na LAN, logs sem token, trava do último admin e outros.
- [x] Autenticar imagens e segmentos HLS com autorização por usuário e biblioteca, mantendo a compatibilidade com os apps e o carregamento de avatares na tela de login.
- [x] Aba **Sessões** no painel: dispositivos conectados (aparelho, app, usuário, último uso), encerrar uma ou todas; expiração de tokens parados (`RUSTYFIN_TOKEN_TTL_DAYS`, desligada por padrão).
- [x] Foto de perfil (`GET/POST/DELETE /Users/{id}/Images/Primary`, JPEG/PNG/WebP/GIF até 8 MB, enviada pelo app ou pelo painel).
- [x] Painel: nome do servidor, intervalo do scan e limite de transcodificações simultâneas, aplicados na hora, sem reiniciar (têm prioridade sobre as variáveis de ambiente).

### Fase 3: Motor de Streaming Direto (Direct Play & Scrubbing) (Implementada)
- [x] Implementação de **HTTP 206 Partial Content** com suporte completo a headers `Range` e `Content-Range`.
- [x] Suporte a seeking instantâneo (inclui 416 para ranges inválidos) (avanço e retrocesso rápido no player).
- [x] Rotas de streaming:
  - `GET /Videos/{id}/stream`
  - `GET /Videos/{id}/stream.{container}`
  - `GET /Audio/{id}/stream`
- [x] Endpoint de compatibilidade de reprodução (ainda sem DeviceProfile):
  - `POST /Items/{id}/PlaybackInfo` (informa ao Moonfin que o arquivo suporta Direct Play)

### Fase 4: Sincronização de Estado & Sessão (Scrobbling) (Implementada)
- [x] Rastreamento de progresso de visualização:
  - `POST /Sessions/Playing`
  - `POST /Sessions/Playing/Progress`
  - `POST /Sessions/Playing/Stopped`
- [x] Persistência de "Continuar Assistindo" (*Resume playback*) e marcação de assistido (*Played status*).

### Fase 5: Capas & Imagens (Artwork) (Implementada)
- [x] Suporte a posters/backdrops locais: `<nome>.jpg`, `<nome>-poster.jpg`, `<nome>-fanart.jpg` e, se o vídeo está sozinho na pasta, `poster/cover/folder` e `fanart/backdrop`.
- [x] Extração de thumbnail sob demanda via ffmpeg (cache em `RUSTYFIN_CACHE_DIR`, máx. 2 processos simultâneos, timeout 30s)  do arquivo de vídeo caso não haja imagem local.
- [x] Rotas de imagens com redimensionamento sob demanda (`maxWidth`, `maxHeight`, `quality`), conversão e negociação **WebP** (`format=webp` e `Accept: image/webp` com `Vary: Accept` e fallback para JPEG) e cache em disco:
  - `GET /Items/{id}/Images/Primary`
  - `GET /Items/{id}/Images/Backdrop`

### Fase 6: Transcodificação & Remuxing Sob Demanda (Implementada)
- [x] Decisão Direct Play / Remux / Transcode a partir do `DeviceProfile` (contêiner, codecs, `MaxStreamingBitrate`, `EnableDirectPlay/Transcoding`) e do bitrate médio do arquivo.
- [x] Smart Remuxing: copia o vídeo (`-c:v copy`) e só recodifica o áudio (AAC estéreo) quando o vídeo é compatível.
- [x] Saída HLS (`master.m3u8`/`main.m3u8`/segmentos `.ts`) e progressiva (mkv/mp4 fragmentado/ts); `StartTimeTicks` e faixa de áudio escolhida.
- [x] Processos isolados via `tokio::process`: limite simultâneo (`RUSTYFIN_MAX_TRANSCODES`), `kill_on_drop`, sessões HLS ociosas encerradas e apagadas, limpeza na inicialização.
- [x] Encoder configurável (`libx264` ou hardware via `RUSTYFIN_VIDEO_ENCODER`).
- [x] Aceleração por hardware Intel/AMD com detecção automática (`auto`), teste na subida e fallback para `libx264`: VAAPI no Linux, Quick Sync no Windows (v0.18.0 e v0.19.0). Decodificação, conversão de formato e codificação na GPU (H.264 e HEVC 8/10 bits), com a CPU só para legendas queimadas, HDR e ABR. Quick Sync validado numa Intel UHD real (Windows): ~11,5× o tempo real com ~21% da CPU.
- [x] GPU no Docker facilitada (`tools/gpu-setup.sh` e `docker-compose.gpu.yml`), dica de permissão no log e limite de transcodificações automático pelo hardware (v0.20.0).
- [x] Diagnóstico da GPU no container (`gpu-check.sh`) e guia do Windows nativo; Docker Desktop detectado e explicado no log (v0.20.1).
- [x] Matriz de testes do transcode por GPU na Intel real (formatos, HDR, ABR, avanço, fMP4, sessões simultâneas) e volta automática para software (v0.20.2).
- [x] Testado na GPU Intel real: 4K, AV1, vídeo entrelaçado e legenda de imagem (PGS) queimada.
- [x] Volta automática para software no início do stream progressivo (fora do HLS), antes de entregar bytes. Falha posterior exige nova requisição.
- [ ] Validar o VAAPI numa máquina Linux com GPU Intel ou AMD real (rodar `gpu-check.sh` e `tools/gpu_test/gpu_test.py` e relatar); a tentativa em WSL2 (Ubuntu 24.04 com `vgem` e Mesa/D3D12) não serviu: o Mesa 25.2 falha ao abrir o dispositivo (`MESA-LOADER: failed to retrieve device information`), problema do Mesa/WSL e não dos comandos; tone mapping na GPU (`tonemap_vaapi`); e medir o ganho no benchmark em Docker/Linux.
- [x] Validado no Docker com `ffmpeg`/`ffprobe` reais: HLS H.264+AAC, remux HEVC preservado, `StartTimeTicks`, miniaturas, Direct Play com Range e sem processos órfãos.
- [x] Validado no Moonfin 3.0.0 em um aparelho Android físico: seleção e exibição de SRT embutido e externo em Direct Play, e SRT externo durante transcode HLS ao limitar a taxa a 2 Mbps.
- [x] *Seek* livre em HLS: na transcodificação completa a playlist é VOD (todos os segmentos de 6 s, com `ENDLIST`) e os segmentos são gerados sob demanda; ao avançar ou voltar além do que o ffmpeg vai gerar, ele é reiniciado no segmento pedido (`-ss`, `-start_number` e `-output_ts_offset` mantêm a linha do tempo). Validado no Docker com TS e fMP4, com e sem ABR. Com vídeo copiado (*remux*) os cortes dependem dos quadros-chave e a playlist continua `EVENT`.
- Validação manual opcional: testar HLS no Swiftfin e em outros clientes, incluindo o avanço no vídeo em uma TV Samsung.
- [x] Desempenho: o benchmark ([docs/desempenho.md](docs/desempenho.md)) apontou a varredura com hash de arquivo inteiro (v0.17.3), as sessões HLS simultâneas e a velocidade de transcodificação (v0.17.4) e o reinício lento por falta de tratamento do `SIGTERM` (v0.17.5); todos corrigidos. O Rustyfin só empata na transcodificação com 4 sessões e 4 CPUs.
- [x] Harness nativo reproduzível com mídia sintética, HTTP Range byte a byte, HLS/remux/transcode, stream progressivo e diagnóstico por fase. Rodadas curtas na CI, relatórios JSON e perfil Direct Play embarcado (v0.59.0).
- [ ] Executar as rodadas prolongadas (8 e 24 h) e comparar uso de recursos/latência em Linux ARM64; validar reprodução real com tela apagada no Android e hardware OpenWrt. Publicar resultados com versões e configuração, sem extrapolar o teste sintético.
- [x] Legendas: as de texto (SRT, ASS, mov_text, WebVTT) são extraídas pelo ffmpeg para `/Videos/{id}/{src}/Subtitles/{n}/[{ticks}/]Stream.{srt|vtt|ass}` (com cache) e anunciadas como `External` no `PlaybackInfo`; as de imagem (PGS/DVD) são queimadas no vídeo (transcode com *overlay*, ainda sem teste com arquivo real).
- [x] Legendas externas ao lado do vídeo (`Filme.srt` para `Filme.mkv`): detectadas na varredura e anunciadas como `External` nos detalhes do item e no `PlaybackInfo`.
- [x] HLS em fMP4 quando o perfil do cliente solicita MP4 com protocolo HLS. Perfis HLS sem essa opção usam segmentos MPEG-TS.
- [x] Conversão HDR PQ/HLG para SDR BT.709 ao recodificar vídeo com FFmpeg que inclui `zscale` e `tonemap`. Direct Play e remux conservam o HDR.
- [x] ABR no HLS em MPEG-TS e fMP4: duas qualidades com segmentos alinhados por sessão, ao recodificar vídeo a partir de 360p e com pelo menos 2 Mbps de orçamento para vídeo.

---

## Próximas funcionalidades

O produto tem foco na **reprodução**. O acesso de fora de casa só existe atrás de um proxy reverso que você
controla ([guia](docs/proxy-reverso.md)); relay, convites pela internet, TV ao vivo, DVR, DLNA e plugins ficam fora.
As prioridades da fase atual estão em [Foco em reprodução](#-foco-em-reprodução-prioridades).

### Diagnóstico e confiabilidade

- [x] **Diagnóstico antes do Play.** Comparar até dois perfis recebidos de clientes locais
  para o mesmo título e faixas selecionadas. Mostrar Direct Play, remux ou transcodificação,
  os motivos da decisão e a última decisão observada por dispositivo.
- [x] **Identidade estável ao mover arquivos.** Preservar ID, progresso e favoritos quando
  o mesmo conteúdo reaparece em um único caminho novo. Cópias e correspondências ambíguas
  mantêm identidades separadas.
- [x] ~~**Revisão de alterações do acervo.**~~ Removida na 0.30.0: o histórico acompanha o arquivo sozinho.
- [x] **Correção de legendas SRT.** Salvar atraso e desvio de tempo por arquivo e faixa,
  com prévia em dois pontos e opção de restaurar o original.

- [x] ~~**Retomar entre edições com dois pontos.**~~ Removida na 0.30.0: a posição é zerada quando o conteúdo muda.

### Pesquisa de produto

- [x] ~~**Alinhamento automático entre edições.**~~ Removida na 0.30.0 (assinaturas de áudio).
- [x] **Preparar versões a partir das sessões.** Recomendar conversões MP4 progressivas que se repetem nos
  dispositivos locais, com orçamento de disco, pausa durante reprodução e originais preservados.
- [x] ~~**Busca local de cenas com proteção contra spoilers.**~~ Removida na 0.29.0, para manter o foco na reprodução.

## Planejamento após a v0.60.0

A próxima etapa prioriza a experiência de reprodução, principalmente séries e animes. As versões e a ordem
abaixo são propostas, condicionadas à validação dos clientes e à manutenção da filosofia de baixo consumo.
Nenhum dos itens abaixo está implementado ainda.

| Versão prevista | Entrega | Prioridade |
| --- | --- | --- |
| v0.61.0 | Edição manual de segmentos de abertura, recapitulação e créditos pelo painel; preservar capítulos existentes | Alta |
| v0.62.0 | Detectar aberturas recorrentes por temporada usando áudio local, em segundo plano e apenas quando ocioso | Alta |
| v0.63.0 | Detecção de créditos e revisão manual de segmentos | Média |
| v0.64.0 | Download automático de legendas nos idiomas preferidos, respeitando cotas dos provedores | Média |
| v0.65.0 | Playlists e coleções personalizadas | Média |
| v0.66.0 | SyncPlay: sincronização de reprodução entre clientes compatíveis | Baixa |

### Validação em paralelo

- [ ] Testar a v0.60.0 em Android (servidor com tela apagada) e TV Samsung/Tizen: Direct Play, remux, seek,
  pular segmentos, quedas de rede e consumo de bateria/temperatura. Confirmar também a prévia econômica.
- [ ] Realizar rodadas nativas de 8/24 horas e atualizar o comparativo de desempenho com versões fixadas;
  separar resultados sintéticos de reprodução real.
- [ ] Testar OpenWrt/ARM em hardware real (Direct Play, disco USB, boot e impacto no roteamento).
- [ ] Validar GPU NVIDIA/NVENC e VAAPI em hardware compatível e continuar verificando a CI e a cadeia de suprimentos.
- [ ] Ampliar testes de compatibilidade com Moonfin, Swiftfin, Findroid e outros clientes Jellyfin.

A detecção automática será local, opcional e com limites de recursos. A integração será validada em clientes
compatíveis com `MediaSegments`, sem prometer exibição de botões em clientes que não os implementam.

## 🎯 Foco em reprodução (prioridades)

Levantamento (novembro de 2026) do que Jellyfin, Plex e Emby oferecem e o Rustyfin ainda não tem, ordenado pelo valor para
quem só quer assistir. Cada item é uma versão própria, com testes, documentação e CHANGELOG.

### 1. Pular abertura e créditos (em andamento)
- [x] **Capítulos do arquivo.** O ffprobe passa a ler os capítulos, e os detalhes do item os trazem em `Chapters` (nome e
  início). Itens já indexados são relidos uma vez.
- [x] **Segmentos a partir de capítulos.** `GET /MediaSegments/{id}` devolve `Intro`, `Outro`, `Recap` e `Preview` quando
  o nome do capítulo indica (`Intro`, `Opening`, `Abertura`, `OP`, `Credits`, `Créditos`, `Ending`, `ED`, `Recap`,
  `Previously`...). Os apps do Jellyfin que usam segmentos (como o Android TV 0.18) mostram o botão de pular.
- [ ] **Validar nos apps.** Confirmar o botão de pular no Moonfin (Android) e verificar o Samsung (Tizen), o Swiftfin e o
  Findroid.
- [ ] **Detecção da abertura repetida pelo áudio**, por temporada, para as séries sem capítulos (no estilo do Intro Skipper),
  em segundo plano e com o servidor ocioso.
- [ ] **Detecção de créditos** (fim do episódio) e ajuste manual de um segmento no painel.

### 2. Preferências de áudio e legenda por usuário (em andamento)
- [x] Idioma preferido do áudio e da legenda e modo da legenda (padrão do arquivo, inteligente, só forçadas, sempre, nunca),
  aplicados em `DefaultAudioStreamIndex` e `DefaultSubtitleStreamIndex`. Editável no painel e pelos apps
  (`POST /Users/Configuration`). O padrão de anime (áudio japonês e legenda em português) é o modo inteligente, para quem
  não escolheu nada.
- [x] Lembrar a última escolha de faixa por série (`user_series_tracks`, por idioma e flag de legenda forçada/desligada, sobrevivendo a mudanças de índice entre episódios).

### 3. Quick Connect
- [x] Entrar na TV por um código de seis dígitos autorizado por um aparelho já logado
  (`/QuickConnect/Initiate`, `/Connect`, `/Authorize` e `/Users/AuthenticateWithQuickConnect`), sem digitar senha com o
  controle remoto. O painel também autoriza. Ainda falta confirmar a tela de Quick Connect no Moonfin.

### 4. Miniaturas ao avançar (trickplay)
- [x] Quadros em grade (10 x 10 miniaturas de 320 px, uma a cada 10 s) gerados pelo ffmpeg em segundo plano, um título por vez
  e só sem transcodificações; `Trickplay` nos detalhes do item e `/Videos/{id}/Trickplay/{largura}/{n}.jpg`. Refeitas
  quando o arquivo muda. Ainda falta confirmar a prévia num app (Moonfin, Android TV oficial).
- [x] Larguras de 160/320 px e intervalos de 5 a 60 s configuráveis para novas gerações. Opção econômica no Android (desligada por padrão), sem invalidar folhas anunciadas (v0.60.0).
- [ ] Validar prévias com o perfil econômico nos clientes físicos e medir consumo/bateria no Android.

### 5. Depois
- [x] Coleções de filmes do TMDB como `BoxSet`, na pasta **Coleções** dos apps e agrupadas no **Acervo** do painel.
- [ ] Playlists (`/Playlists`) e coleções criadas à mão.
- [ ] Transcodificação por GPU NVIDIA (precisa de hardware para validar).
- [x] Legendas em português do Brasil baixadas do OpenSubtitles, opcional e desligado por padrão
  (`RUSTYFIN_OPENSUBTITLES_API_KEY`), gravadas como `Filme.pt-BR.srt`.
- [x] Busca manual pelos apps em qualquer idioma (`/Items/{id}/RemoteSearch/Subtitles`).
- [ ] Download automático em outros idiomas e outros provedores.
- [ ] SyncPlay (assistir junto).
- [ ] Biblioteca de música.

## Recursos limitados e observabilidade

- [x] **0.53.0:** scanner limitado, timeout de FFprobe e dados permanentes isolados do cache.
- [x] **0.54.0:** prioridade cooperativa para reprodução e cotas do cache recriável/trickplay.
- [x] **0.55.0:** diagnóstico local, histórico em memória com categorias sem dados sensíveis, backup/verificação/restauração offline (falta validação das métricas em aparelhos reais).
- [x] **0.56.0:** build ARM64 musl, perfil de baixo consumo e serviço OpenWrt experimental.
- [x] **0.57.0:** proteção opt-in por marcador de volume, revalidação das raízes, limpeza bloqueada em scans com erro e diagnóstico de varredura no painel web/Android.
- [x] **0.58.0:** fallback inicial no stream progressivo, timeout e detecção de falhas, ciclo de vida HLS e nova tentativa de EVENT antes da playlist.
- [x] **0.59.0:** benchmark nativo com fixture sintética, perfil embarcado, relatórios por fase e smoke test automatizado.
- [x] **0.60.0:** perfil econômico opcional para miniaturas de avanço, com orçamento menor no Android e teste de dimensões reais na CI.
- [ ] Validar fallback progressivo e reprodução remux prolongada em clientes físicos (incluindo Android com tela apagada).
- [ ] Validar OpenWrt/ARM em hardware real: consumo, disco USB, boot, reprodução prolongada e impacto no roteamento.

## 🧪 Como Testar com o Moonfin
1. Execute o servidor Rustyfin em `http://127.0.0.1:8096`.
2. Abra o Moonfin no iOS / macOS ou navegador.
3. No campo de endereço do servidor, digite `http://localhost:8096` quando o cliente estiver na mesma máquina.
4. Usuário padrão: `Admin` (sem senha).
