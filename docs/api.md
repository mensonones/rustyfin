# API

> 🇺🇸 [Read in English](en/api.md)

O Rustyfin implementa um subconjunto da API HTTP do Jellyfin 10.9 e, além dela, uma pequena API para o painel.
Os JSON usam **PascalCase** e as durações são em **ticks** (1 s = 10.000.000 ticks). IDs de itens são strings hexadecimais
de 32 caracteres (UUID sem hifens); os clientes podem enviar com hifens e maiúsculas, que o servidor normaliza.

## Autenticação

Toda rota exige um token, exceto as [públicas](usuarios-e-seguranca.md#o-que-não-exige-token). Formas aceitas:

- Cabeçalho `Authorization: MediaBrowser Client="...", Device="...", DeviceId="...", Version="...", Token="..."`
- Cabeçalho `X-Emby-Authorization` com o mesmo formato `MediaBrowser`
- Cabeçalhos `X-Emby-Token` ou `X-MediaBrowser-Token`
- Parâmetro de URL `api_key` ou `ApiKey`

O `userId` que algumas rotas trazem no caminho é ignorado: vale sempre o usuário do token.

As mensagens de erro (`{"Message": "..."}` e os textos de recusa) saem no idioma do servidor (`RUSTYFIN_LANG`; inglês por
padrão). Uma requisição pode pedir outro com o cabeçalho `X-Rustyfin-Lang: en` ou `pt-BR`, como faz o painel.

## Rotas do Jellyfin

### Sistema e descoberta

| Rota | Observação |
|---|---|
| `GET /System/Info/Public`, `GET /System/Info` | `Version` informa a [versão anunciada aos clientes](configuracao.md#jellyfin-web). Só a primeira rota é pública |
| `GET /System/Ping`, `GET /System/Endpoint` | O ping é público. As informações de rede exigem token |
| `GET /Branding/Configuration`, `GET /Branding/Css` | Públicas |
| `GET /QuickConnect/Enabled` | `true`, ou `false` com `RUSTYFIN_QUICK_CONNECT=0` |
| `POST /QuickConnect/Initiate`, `GET /QuickConnect/Connect?secret=` | Sem login: o app pede um código (`Code`, `Secret`) e consulta até `Authenticated` ficar verdadeiro. Os pedidos valem 10 minutos; no máximo 5 por endereço (`429`) e 100 no total (`503`) |
| `GET /Videos/{id}/Trickplay/{largura}/{n}.jpg` | Folha `n` (a partir de 0) das miniaturas ao avançar, JPEG, com login (cabeçalho ou `api_key`). `404` se o título ainda não tem folhas. Os detalhes do item as anunciam em `Trickplay` (`Width`, `Height`, `TileWidth`, `TileHeight`, `ThumbnailCount`, `Interval`, `Bandwidth`, por ID da fonte de mídia e largura) |
| `POST /QuickConnect/Authorize?code=&userId=` | Com login: autoriza o código para o próprio usuário, ou para outro (`userId`) se for administrador. Código desconhecido ou vencido: `404` |
| `POST /Users/AuthenticateWithQuickConnect` | Corpo `{ "Secret": "..." }`: troca o segredo autorizado por um token (uso único; sem autorização, `401`) |
| `GET /socket` | WebSocket aceito; as mensagens são ignoradas |
| `GET /Playback/BitrateTest` | Teste de largura de banda |
| `GET /System/Configuration/encoding` | Configuração de codificação (leitura) |

### Usuários

| Rota | Observação |
|---|---|
| `GET /Users/Public` | Perfis da tela de login (sem os desativados) |
| `POST /Users/AuthenticateByName` | Login; devolve o token do dispositivo |
| `GET /Users`, `GET /Users/Me`, `GET /Users/{id}` | Dados do usuário |
| `POST /Users/New`, `DELETE /Users/{id}` | Só administradores |
| `POST /Users/{id}/Password` | Troca de senha |
| `POST /Users/{id}/Policy` | Política (`IsAdministrator`, `IsDisabled`, `IsHidden`, `EnableAllFolders`, `EnabledFolders`) |
| `POST /Users/Configuration`, `POST /Users/{id}/Configuration` | Preferências de reprodução: `AudioLanguagePreference`, `PlayDefaultAudioTrack`, `SubtitleLanguagePreference` e `SubtitleMode` (`Default`, `Smart`, `OnlyForced`, `Always` ou `None`). A primeira é do próprio usuário; a segunda, dele ou de um administrador. Valor inválido responde `400`. Os valores voltam em `Configuration` de `/Users/Me` |
| `GET/POST/DELETE /Users/{id}/Images/Primary` | Foto de perfil: o GET é público; POST e DELETE só o próprio usuário ou um administrador. Corpo: imagem ou base64 (JPEG, PNG, WebP, GIF, até 8 MB) |
| `POST /Sessions/Logout`, `GET /Sessions`, `POST /Sessions/Capabilities[/Full]` | Sessão do dispositivo |

### Biblioteca e itens

| Rota | Observação |
|---|---|
| `GET /UserViews`, `GET /Users/{id}/Views`, `GET /Library/MediaFolders` | Bibliotecas do usuário |
| `GET /Items`, `GET /Users/{id}/Items` | Listagem com paginação, ordenação e filtros: `ParentId`, `IncludeItemTypes`, `SearchTerm`, `Filters`, `IsPlayed`, `Genres`, `Years`, `OfficialRatings`, `SeasonId`... |
| `GET /Items/{id}`, `GET /Users/{id}/Items/{id}` | Detalhes de filme, episódio, série, temporada, coleção ou biblioteca |
| `GET /Items/Latest`, `GET /UserItems/Resume` | Adicionados recentemente e "continuar assistindo" |
| `GET /Items/Filters`, `GET /Items/Filters2` | Gêneros, classificações e anos disponíveis |
| `GET /Genres`, `GET /Studios`, `GET /Persons` | Listas reais, com `SearchTerm`, `StartIndex`, `Limit` e `PersonTypes` (guardadas por até 60 s por escopo de bibliotecas e refeitas ao fim de cada varredura) |
| `GET /Shows/{id}/Seasons`, `GET /Shows/{id}/Episodes`, `GET /Shows/NextUp` | Séries |
| `POST /Items/{id}/Refresh`, `POST /Library/Refresh` | Dispara uma varredura |
| `GET/POST/DELETE /Library/VirtualFolders...` | Bibliotecas e pastas (rede local; veja [segurança](usuarios-e-seguranca.md#painel-de-administração)). `collectionType` aceita `movies`, `tvshows` e `anime`; o anime aparece como `tvshows` em `CollectionType` (o tipo de verdade vai em `RustyfinType`) |

Listas que o Rustyfin não modela respondem **vazias**: `Items/{id}/Ancestors`, `LocalTrailers`, `SpecialFeatures`,
`Intros`, `Similar` e `ThemeMedia`.

`GET /MediaSegments/{id}` devolve os trechos de pular (`Intro`, `Outro`, `Recap` e `Preview`) deduzidos dos capítulos do arquivo, com `StartTicks` e `EndTicks`; `includeSegmentTypes` filtra (repetido ou separado por vírgula). Item sem capítulos, ou ainda não relido, devolve a lista vazia, e item inexistente, `404`. Os detalhes do item (`GET /Items/{id}`) trazem `Chapters` (`Name` e `StartPositionTicks`) quando o arquivo tem capítulos.

**Coleções.** Os filmes de uma mesma coleção do TMDB (Jogos Vorazes, Harry Potter...) formam um item `BoxSet`, como no
Jellyfin, quando pelo menos dois deles estão em bibliotecas que o usuário vê. Os `BoxSet` ficam na pasta virtual
**Coleções** (`CollectionFolder` com `CollectionType` `boxsets`), que aparece em `/UserViews` só quando há alguma coleção;
`/Items?ParentId={pasta}` os lista, e `IncludeItemTypes=BoxSet` também (com `ParentId` de uma biblioteca de filmes, só as
coleções com dois filmes nela). `/Items?ParentId={coleção}` devolve os filmes na ordem de lançamento. Os filmes continuam
na biblioteca de filmes. A capa e o fundo são os da coleção no TMDB ou, sem eles, os do primeiro filme.

### Imagens (token obrigatório)

| Rota | Observação |
|---|---|
| `GET /Items/{id}/Images/Primary[/{index}]` | Capa. Também serve a foto de uma pessoa (`People[].Id`) |
| `GET /Items/{id}/Images/Backdrop[/{index}]` | Fundo |
| Parâmetros | `maxWidth`, `maxHeight`, `quality`, `format` (`webp`/`jpg`) e negociação automática por `Accept: image/webp`; respostas com `ETag`, `Vary: Accept` e `304` |

### Reprodução

| Rota | Observação |
|---|---|
| `POST /Items/{id}/PlaybackInfo` | Recebe o `DeviceProfile` e devolve as fontes e a decisão (Direct Play, Remux ou Transcode) |
| `GET /Videos/{id}/stream[.{ext}]`, `GET /Audio/{id}/stream`, `GET /Items/{id}/Download` | Arquivo com `Range` (`206`/`416`) ou stream progressivo quando há `transcode=` |
| `GET /Videos/{id}/master.m3u8`, `main.m3u8`, `low.m3u8` | HLS. As URLs geradas pelas playlists incluem `api_key` |
| `GET /Videos/{id}/hls/{chave}/{arquivo}` | Segmentos e arquivo de inicialização. Exigem token e acesso à biblioteca do vídeo |
| `GET /Videos/{id}/{fonte}/Subtitles/{n}/[{ticks}/]Stream.{srt\|vtt\|ass}` | Legendas de texto extraídas |
| `GET /Items/{id}/RemoteSearch/Subtitles/{idioma}` | Busca manual no OpenSubtitles (`por`, `eng`, `jpn`...; `pob` só o Brasil). `IsPerfectMatch=true` devolve só as que batem com o arquivo. Só administradores; sem chave responde `400` |
| `POST /Items/{id}/RemoteSearch/Subtitles/{legenda}` | Baixa o resultado escolhido (o `Id` da busca) como mais uma faixa externa do título. Responde `204`, ou `429` com a cota esgotada |
| `POST /Sessions/Playing`, `.../Progress`, `.../Stopped`, `.../Ping` | Progresso e fim da reprodução |
| `POST/DELETE /UserPlayedItems/{id}`, `/Users/{id}/PlayedItems/{id}` | Assistido |
| `POST/DELETE /UserFavoriteItems/{id}`, `/Users/{id}/FavoriteItems/{id}` | Favorito |
| `GET/POST /DisplayPreferences/{id}` | GET devolve os padrões. POST responde `204` sem salvar alterações |
| `GET /Artists`, `GET /SyncPlay/List`, `GET /Search/Hints` | Respostas de compatibilidade com `Items` vazio, `[]` e `SearchHints` vazio, respectivamente |

## API do painel

Usada por `/admin`. O painel abre em Bibliotecas, onde mostra a última varredura e permite iniciar outra. A aba Diagnóstico reúne os totais do acervo e o estado dos serviços. Segue as mesmas regras de acesso do painel (rede local e, se houver, senha de administrador).

| Rota | Descrição |
|---|---|
| `GET /admin` | Página do painel; `/admin/favicon[-dark].png` e `/admin/logo[-dark].png` são os ícones (claro e escuro) |
| `GET /admin/api/status` | Versão instalada do Rustyfin (`version`), contagens, `ffmpeg`, TMDB, descoberta, último scan (`lastComplete`: nulo antes do primeiro resultado; `unavailableRoots`: contagem de raízes inacessíveis ou sem marcador; `requireMarker`: proteção ativa), `scan.signaturesPending` (hashes pendentes) |
| `GET /admin/api/diagnostico` | Recursos locais, uptime, sessões e eventos recentes, sem conteúdo de logs |
| `GET /admin/api/acervo?busca=&biblioteca=&problema=&pagina=&porPagina=` | Filmes e episódios, 50 por página por padrão (`porPagina` de 10 a 200), com `selos` por título (metadados, capa, legenda, assinatura, analisado) e um `resumo` com as contagens do acervo inteiro. `busca` procura no título, na série e no caminho; `biblioteca` é o ID; `problema` é `metadados`, `capa`, `legenda`, `assinatura` ou `analise`. A busca, o filtro e a paginação rodam no servidor, nunca sobre dados já baixados. Valores inválidos respondem 400 e biblioteca inexistente, 404 |
| `GET /admin/api/acervo/{id}/capa` | Capa do título para as miniaturas do painel, sem token: imagem local, do TMDB ou um quadro do vídeo. Aceita `maxWidth`, `maxHeight` e `quality` |
| `GET /admin/api/preparos` | Lista conversões MP4 sugeridas e estado do preparo |
| `POST /admin/api/preparos/{chave}` | Solicita o preparo de uma versão recomendada |
| `GET /admin/api/legendas/{id}` | Lista faixas SRT ajustáveis do título |
| `GET/PUT/DELETE /admin/api/legendas/{id}/{índice}` | Consulta, salva ou remove o ajuste da faixa. `PUT` recebe a `versao` do GET e o objeto `ajuste` |
| `POST /admin/api/legendas/{id}/{índice}/previa` | Recebe o mesmo corpo do PUT e devolve amostras sincronizadas e WebVTT |
| `GET /admin/api/legendas/{id}/video` | Vídeo original para prévia no admin, com suporte a Range |
| `GET /admin/api/reproducao/titulos?busca=...` | Até 20 filmes e episódios que correspondem ao título |
| `GET /admin/api/reproducao/perfis` | Perfis locais observados no `PlaybackInfo`, com a última decisão por dispositivo |
| `POST /admin/api/reproducao/simular` | Recebe `itemId`, até dois IDs em `perfis`, `audioIndex` e `legendaIndex` opcionais. Devolve o plano por perfil e as faixas do título |
| `POST /admin/api/scan` | Inicia uma varredura imediata |
| `POST /admin/api/desligar` | Desliga o servidor de forma graciosa (para as transcodificações e fecha o banco). **Só aceita o próprio computador** (`127.0.0.1`), mesmo com a administração aberta à rede local; o ícone da bandeja do Windows usa esta rota. Responde `202` |
| `GET /admin/api/browse?path=...` | Lista as subpastas de um caminho (seletor de pastas) |
| `GET/PUT /admin/api/settings` | Nome do servidor, intervalo do scan, transcodificações, chave e idioma do TMDB, chave e conta do OpenSubtitles (a senha nunca é devolvida) |
| `GET/POST/DELETE /admin/api/folders`, `POST/PUT/DELETE .../folders/paths`, `.../folders/name` | Bibliotecas e pastas (`PUT` substitui atomicamente) |
| `GET/POST /admin/api/users`, `DELETE /admin/api/users/{id}` | Usuários |
| `POST /admin/api/users/{id}/password`, `/policy`, `/rename` | Senha, permissões e nome |
| `POST /admin/api/quickconnect/authorize` | Autoriza um código de Quick Connect para um usuário (`code`, `userId`); só da rede local |
| `POST /admin/api/users/{id}/playback` | Preferências de áudio e legenda (`audioLanguage`, `playDefaultAudio`, `subtitleLanguage`, `subtitleMode`) |
| `POST/DELETE /admin/api/users/{id}/avatar` | Foto de perfil (corpo: bytes da imagem) |
| `GET /admin/api/sessions`, `DELETE /admin/api/sessions[/{id}]` | Dispositivos conectados e reprodução recente (objeto `playback`, ou `null`); encerrar uma ou todas as sessões |

**Monitor de reprodução:** `playback` inclui `titulo`, `itemId`, `positionTicks`, `durationTicks`, `isPaused`, `videoCodec`, `audioCodec`, `sourceBitrate`, `modo` (`direct_play`, `remux`, `transcode`, `preparado` ou `null`), `protocolo`, `origemModo` (`servidor` ou `cliente`) e `plano` (decisão negociada, não confirmação). O bitrate estima o arquivo original em bits/s, não a taxa de rede. Requer relatos de início/progresso; a última reprodução por token expira após 120 s sem relatos. Sem histórico persistente.

Erros de validação devolvem `400` com `{"Message": "..."}`.

## Ferramenta de verificação

`python tools/client_probe.py http://127.0.0.1:8096` percorre o fluxo de um app e marca `FALHA` em qualquer rota sem
resposta. Os testes de integração em `tests/` cobrem a autenticação, a lista de login e as sessões.


O diagnóstico usa os perfis enviados pelos clientes ao consultar `PlaybackInfo` com ID de dispositivo.
Retém até 32 perfis em memória, cada um com a decisão mais recente. Reiniciar o servidor limpa
esses dados. A simulação usa o mesmo cálculo de `PlaybackInfo` e não inicia o FFmpeg. O plano é
uma previsão baseada nas capacidades declaradas pelo cliente.


A unidade dos ajustes é milissegundos. Envie `{"modo":"atraso","ms":1500}` para atraso fixo.
Para desvio progressivo, use `modo: "doisPontos"` e os campos `originalAMs`, `corrigidoAMs`,
`originalBMs` e `corrigidoBMs`. Se a origem mudar desde a consulta, a escrita retorna HTTP 409.



## Observabilidade local (0.55.0+)

`GET /admin/api/diagnostico` usa a mesma proteção do painel e responde com `Cache-Control: no-store`. Inclui `uptimeSeconds`, `resources` (`rssBytes`, `cpuPercent`, `diskFreeBytes`, `regenerableCacheBytes`, `trickplayBytes`), `sessions` (`playing`, `paused`, `hls`), `playbackPriority`, `failureCount`, `failures` e `historyLimit`. CPU é do processo (100% = um núcleo), não do FFmpeg; a primeira amostra e métricas não suportadas são `null`. Cache pode mostrar a última leitura ociosa; disco refere-se ao volume do cache. Sessões são relatos recentes e sessões HLS mantidas pelo servidor, não uma contagem exata de espectadores.

`failures` apresenta até 128 grupos, do mais recente ao mais antigo, com `timestamp` (Unix em segundos), `categoria`, `nivel`, `status` (HTTP ou `null`) e `vezes`. Eventos consecutivos iguais em até 60 s são agregados. `failureCount` é o total de eventos, não incidentes únicos. Somente categorias predefinidas de WARN/ERROR emitidos pelo filtro de logs e HTTP 5xx; sem mensagens, URLs, tokens ou IDs. Histórico volátil, sem telemetria externa.
