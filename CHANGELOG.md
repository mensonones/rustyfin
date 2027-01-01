# Changelog

Formato baseado em [Keep a Changelog](https://keepachangelog.com/pt-BR/1.1.0/);
versionamento [SemVer](https://semver.org/lang/pt-BR/) (na série 0.x, mudanças incompatíveis sobem o MINOR).

## [Não publicado] — proposta experimental

### Adicionado
- Renderização de ASS/SSA embutida solicitada explicitamente por perfil de legenda
  `Encode`, com detecção do filtro `subtitles` do FFmpeg/libass.
- O servidor valida a faixa no item autorizado, calcula sua ordem relativa e conserva
  a linha do tempo após seek HLS. O caminho vem do acervo, com escape em dois níveis.
- Sem o filtro, não anuncia ASS/SSA incorporada; extração externa continua disponível.
  O FFmpeg Android atual não inclui libass; build/validação nesse alvo ficam pendentes.

## [0.60.0] - 2027-01-01

### Adicionado
- Trickplay com largura configurável de 160 ou 320 px e intervalo de 5 a 60 segundos, via `RUSTYFIN_TRICKPLAY_WIDTH` e `RUSTYFIN_TRICKPLAY_INTERVAL_SECS`. Padrões de 320 px/10 s mantidos; parâmetros inválidos usam o padrão e emitem aviso.
- Android: opção de miniaturas ao avançar nas configurações, alterável com o servidor parado. Perfil de 160 px/30 s e orçamento de 64 MiB para novas gerações, desativado por padrão para preservar bateria. O modo Direct Play embarcado continua sem FFmpeg.
- Testes de perfil e contrato Jellyfin para larguras diferentes, smoke com FFmpeg real na CI e testes da política Android. Conjuntos anunciados anteriormente são mantidos; as opções afetam novas gerações.

### Corrigido
- Altura anunciada da miniatura arredondada para o múltiplo de dois mais próximo, alinhada à escala do FFmpeg (inclusive 160 px).

### Atualizado
- APK Android: versionName 0.60.0 e versionCode 31.

## [0.59.0] - 2027-01-01

### Adicionado
- Benchmark nativo isolado (`tools/bench/native.py`): mídia sintética, verificação de integridade HTTP Range, tempo de início de remux/transcode HLS, streaming progressivo e encerramento das sessões.
- Teste prolongado configurável com diagnósticos de memória, CPU do processo e cache em repouso, carga e recuperação; relatórios JSON incrementais, percentis com janela limitada e perfil embarcado Direct Play.
- Testes do harness e smoke test com FFmpeg real na CI; sem novas dependências do servidor. As medições de 8/24 horas e em hardware Android/OpenWrt permanecem pendentes.

### Atualizado
- APK Android: versionName 0.59.0 e versionCode 30.

## [0.58.0] - 2027-01-01

### Corrigido
- Stream progressivo: confirma a saída inicial do FFmpeg antes de responder HTTP 200. Para transcodificação por hardware, guarda até 16 KiB e tenta `libx264` uma vez se o início falhar ou exceder 20 s, depois de confirmar a saída do processo anterior e sem liberar a vaga. Não altera o Direct Play nem converte remux em transcode.
- Falha do FFmpeg após o início do stream progressivo passa a interromper o corpo HTTP com erro (sem misturar um segundo contêiner). O cliente precisa reconectar para recuperar uma falha após a entrega da saída inicial.
- HLS: confirma a saída do processo antes de reiniciar, remover ou ceder a sessão. Limpeza em segundo plano só opera em diretórios renomeados; falha de renomeação bloqueia o início de EVENT com pasta antiga, em vez de apagá-la em paralelo.
- HLS EVENT: uma nova solicitação de playlist pode repetir uma vez uma execução que falhou antes de gerar a playlist. Não reinicia silenciosamente playlists já publicadas. O fallback VOD para software sobrevive a uma nova consulta à mesma playlist.
- APK Android: versionName 0.58.0 e versionCode 29.

## [0.57.0] - 2027-01-01

### Adicionado
- Proteção opcional de mídia removível: `RUSTYFIN_SCAN_REQUIRE_MARKER=1` exige um arquivo regular `.rustyfin-media` em cada raiz de biblioteca. Uma raiz sem marcador não é varrida nem por uma biblioteca ancestral; raízes são revalidadas antes da reassociação e da limpeza. O serviço OpenWrt aceita `require_marker '1'` (opt-in).
- Diagnóstico da última varredura: resultado completo/incompleto, quantidade de raízes indisponíveis e estado da proteção no painel web e na API; aviso de varredura incompleta (incluindo raízes indisponíveis) na aba Início do Android.

### Corrigido
- Erros nas tarefas de indexação agora impedem a remoção de itens ausentes naquele ciclo. O scan anterior incompleto não é apresentado como sucesso.
- APK Android: versionName 0.57.0 e versionCode 28, preservando a assinatura de atualização.

## [0.56.0] - 2027-01-01

### Adicionado
- Pacote Linux ARM64 musl estático, separado do ARM64 GNU, com verificação ELF e smoke test nativo na CI.
- Perfil embarcado opcional: `RUSTYFIN_DIRECT_PLAY_ONLY=1` bloqueia FFmpeg (incluindo remux, transcode, preparo de versões, conversão de legendas e miniaturas), sem desativar FFprobe nem HTTP Range. O painel diferencia perfil ativo de FFmpeg ausente.
- `RUSTYFIN_DB_MAX_CONNECTIONS` permite reduzir o pool SQLite (2 a 10, padrão 10). Exemplo leve com 4 conexões, 2 workers Tokio, 1 probe simultâneo, orçamento de cache de 64 MiB e scan sob demanda.
- Serviço procd experimental para OpenWrt (ARM), desativado por padrão, conta não-root, armazenamento externo obrigatório e bind explícito local/LAN. Documentação e testes com procd simulado; hardware real ainda pendente.

### Atualizado
- APK Android: versionName 0.56.0 e versionCode 27, preservando a assinatura de atualização.

## [0.55.0] - 2027-01-01

### Adicionado
- Diagnóstico local no painel web e resumo na aba Início do Android: RSS, CPU do processo, disco livre na partição do cache, cache recriável, relatos de reprodução e sessões HLS. Métricas indisponíveis aparecem como desconhecidas; CPU/RSS via procfs em Linux/Android e disco via df em Unix.
- Histórico em memória de até 128 grupos de avisos/erros e respostas HTTP 5xx, por categoria e horário, sem mensagens brutas, caminhos, identificadores ou credenciais. Reiniciar limpa o histórico.
- Métricas sob demanda, com intervalo de 5 s para o processo e 30 s para o disco/cache; não percorre o cache durante reprodução. Sem agente de monitoramento, dependências Rust novas ou telemetria externa.
- Ferramenta offline `tools/backup.py` (Python 3), com snapshot consistente do SQLite, verificação de integridade SHA-256 e restauração em diretório novo. Inclui testes na CI.

### Atualizado
- APK Android: versionName 0.55.0 e versionCode 26, preservando a assinatura de atualização.

## [0.54.0] - 2027-01-01

### Adicionado
- Prioridade cooperativa para a reprodução (Direct Play, remux, HLS e versões preparadas): novos lotes de scan, hash, metadados e geração em segundo plano aguardam a reprodução; o trickplay interrompe a geração em andamento e tenta novamente quando ocioso. Sem mudar codecs ou o transporte de mídia.
- Cota de cache recriável (miniaturas de vídeo, imagens redimensionadas e legendas extraídas): limpeza periódica por idade de modificação, com padrão de 512 MiB. Preserva arquivos recentes, dados permanentes, arte referenciada no banco e sessões de vídeo.
- Orçamento separado de 512 MiB para novas folhas de trickplay; não remove conjuntos válidos anunciados no banco. Geração parcial acima do orçamento é descartada e permanece pendente.
- Variáveis `RUSTYFIN_PRIORITIZE_PLAYBACK`, `RUSTYFIN_CACHE_MAX_BYTES` e `RUSTYFIN_TRICKPLAY_MAX_BYTES`.

### Corrigido
- Evita pré-gerações de capas sobrepostas e limita a fila de tarefas TMDB.
- APK Android: versionName 0.54.0 e versionCode 25, preservando a assinatura de atualização.

## [0.53.0] - 2027-01-01

### Corrigido
- O scanner cancela o processo de FFprobe após 60 segundos por arquivo, registra o timeout e tenta analisar novamente no próximo scan.
- A varredura limita a quantidade de tarefas criadas, não apenas a execução do FFprobe. O padrão continua entre 2 e 8; a configuração explícita aceita de 1 a 32.
- Fotos de perfil e legendas baixadas (automáticas em pastas só de leitura e manuais) passam a viver fora do cache. A atualização copia os arquivos referenciados antes de alterar os caminhos no banco, sem apagar as cópias antigas. Legendas junto aos vídeos permanecem intactas.
- O monitor de pastas ignora também o novo diretório de dados permanentes.
- APK Android: versionName 0.53.0 e versionCode 24, preservando a assinatura de atualização.

### Adicionado
- `RUSTYFIN_USER_DATA_DIR`: diretório de dados permanentes separado do cache. Preserve-o no backup junto do banco.

## [0.52.0] - 2026-12-31

### Segurança
- Corrige alertas RustSec de `libsqlite3-sys`, `serde_json` e `url` com SQLx 0.9.1, SQLite >= 3.54.0 e versões corrigidas no Cargo.lock. A compilação passa a requerer Rust 1.94 ou mais novo; os binários distribuídos não exigem Rust no dispositivo. Consultas SQL dinâmicas foram revisadas, mantendo valores externos em binds.
- Actions externas fixadas por SHA também nas CIs de teste e setup; cache Gradle somente leitura em PRs e desativado na release.
- Verificação de origens e checksums do Cargo.lock antes de baixar crates; cargo-audit (RustSec) e cargo-deny (sources) bloqueiam a release em caso de falha. Auditoria em PRs, pushes e semanalmente, com ferramentas fixadas por hash.
- SBOM CycloneDX 1.5 de dependências Rust de todos os alvos, publicado como `rustyfin-rust.cdx.json` e incluído no manifesto e nas atestações da release.
- Cargo baixa dependências com lockfile antes de compilar com `--frozen` no Windows, macOS e Android. Linux mantém o container sem rede. O modo offline do Cargo não isola a rede de scripts de build; Gradle e FFmpeg ainda têm etapas online. Sem alteração da estratégia de streaming.
- APK Android: versionName 0.52.0 e versionCode 23, preservando a assinatura de atualização.

### Corrigido
- Build nativo Rust do APK: pré-download de todos os alvos do Cargo.lock para evitar crates ausentes no cross-build offline. A CI de PR também compila o binário Android arm64 com o NDK e o alinhamento de 16 KB da release.

## [0.51.0] - 2026-12-31

### Adicionado
- **Monitoramento de reprodução:** painel web e aba Sessões do Android exibem título, posição, duração, estado, codecs e bitrate estimado do arquivo, modo relatado pelo cliente ou observado em requisições de mídia bem-sucedidas, e o plano negociado com seus motivos. Identifica Direct Play, Remux, transcodificação e versão preparada. Atualiza a cada cinco segundos com a tela de sessões aberta. Uma reprodução recente por token, mantida em memória por até dois minutos sem relatos; o fim da reprodução a remove. Sem alterações ao FFmpeg, à estratégia de energia ou ao pipeline de streaming.

### Corrigido
- **Rolagem de logs no Android:** gestos iniciados no cartão de logs não deslocam a tela pai, inclusive no início ou fim da lista. A atualização automática acompanha o final sem pedir foco e preserva a leitura/seleção durante o gesto.

## [0.50.0] - 2026-12-31

### Adicionado
- Compatibilidade com o cliente Jellyfin para Roku (campos de configuração, listas vazias, VideoType e rotas com barra final). Contribuição original de Ben Manwaring ([PR #2](https://github.com/BenManwaring/rustyfin/pull/2)).
- Pacote Linux ARMv7 (musl estático, hard-float), testado no CI e em emulação pelo contribuidor, ainda sem validação independente em hardware real. Contribuição de Ben Manwaring ([PR #1](https://github.com/BenManwaring/rustyfin/pull/1)).
- Pipeline de release com ações fixadas por SHA, compilação Linux sem rede após baixar dependências, atestação de procedência e manifesto `release-source.json` com SHA do fonte, workflow e hashes dos artefatos.
- Busca aproximada TMDB para títulos com erros de digitação quando a busca normal não retorna resultados: até cinco consultas adicionais, seleção global, distinção de continuações, limiar de confiança e rejeição de ambiguidades.

### Corrigido
- APK Android: versionName 0.50.0 e versionCode 21, preservando a assinatura de atualização.
- Não anuncia quadros de vídeo indisponíveis sem FFmpeg; preserva arte existente e quadros válidos em cache, inclusive séries e temporadas.
- O ProductName da API é o identificador compatível `Jellyfin Server`; a marca, o nome configurável e a versão do painel Rustyfin permanecem separados.
- Filmes com mesmo título e ano compartilham a busca no ciclo de enriquecimento; o limite HTTP 429 interrompe o ciclo sem marcar correspondências inexistentes.

## [0.49.0] - 2026-12-28

### Adicionado
- **Imagens do acervo Android:** mostra capa e imagem de fundo existentes, quando cadastradas, e abre cada uma em tela cheia ao tocar, com botão de fechar e suporte ao Voltar. Imagens carregadas pelo loopback autenticado, sem FFmpeg, com duas filas unitárias, arquivos temporários limitados a 12 MiB e bitmaps reduzidos (256 px na lista, 1600 px na ampliação). Cancela cargas ao sair da página.
- **Metadados e acervo nativos Android:** configura idioma e chave do TMDB, chave/usuário/senha do OpenSubtitles e remoção confirmada das credenciais. Campos secretos em branco preservam os valores salvos; o app envia apenas os campos alterados. Nova aba **Acervo** consulta 20 títulos por vez, com busca por nome/série/caminho, filtros por biblioteca e pendências, agrupamento de episódios por série e detalhes técnicos. As consultas ocorrem sob demanda, sem baixar arquivos de mídia e sem polling do acervo em segundo plano.
- **Administração nativa Android:** em Configurações → Usuários, cria, renomeia e exclui contas, define/remove senhas, altera função, ativação e acesso por biblioteca e autoriza Quick Connect. Em Bibliotecas, renomeia e exclui bibliotecas com confirmação (sem apagar os arquivos de mídia). As operações reaproveitam as APIs do painel via loopback autenticado, em executor de fundo; o backend continua responsável pela proteção do último administrador. A edição compara os dados atuais para detectar conflitos com o painel web. Sem novas permissões.

## [0.48.3] - 2026-12-28

### Adicionado
- **Watchdog Android:** detecta saídas inesperadas do executável nativo e verifica `/System/Ping` via loopback a cada 30 s. Três falhas consecutivas de ping ou um timeout de inicialização de 60 s acionam uma recuperação limitada a três tentativas (5, 10 e 20 s de backoff); o orçamento só volta ao máximo após 5 min saudáveis. O estado **RECUPERANDO**, a notificação e o log informam as tentativas. Queda do Wi-Fi por si só não reinicia o servidor.

### Corrigido
- **Encerramento Android:** cancela monitores e recuperações da geração anterior antes de parar/reiniciar, confirma a saída do processo antes de lançar outro e não reativa o servidor ao recriar a tela depois de uma parada manual ou esgotamento das tentativas. Sem novas permissões ou mudanças na estratégia de energia da 0.48.2.

## [0.48.2] - 2026-12-27

### Corrigido
- **Android com a tela apagada:** mantém o WakeLock da CPU enquanto o servidor estiver ativo, mesmo sem sessões recentes, com renovação a cada 30 s e timeout de segurança de 15 min. Solicita HIGH_PERF até Android 13 e LOW_LATENCY a partir do Android 10; o modo Econômico e bateria baixa reservam Wi-Fi apenas com sessões recentes, e a proteção térmica libera esses WifiLocks. Aquisição, renovação e liberação respeitam a geração do serviço; a descoberta multicast também é liberada no encerramento. A CPU pode consumir mais bateria em repouso; Android 14+ ainda pode economizar Wi-Fi com a tela apagada.
- **Configuração de bateria no Android:** mostra o estado real da isenção de otimização e permite solicitá-la novamente caso tenha sido recusada ou revogada. Status de CPU e Wi-Fi separados indicam reservas solicitadas, não garantias do hardware.

## [0.48.1] - 2026-12-27

### Corrigido
- **Diagnóstico HTTP/HLS:** método, caminho sem query e cabeçalho `Range` aparecem nos logs em INFO no início da requisição e da resposta. A resposta inclui status e latência até os cabeçalhos (não o tempo total do streaming). Isso ajuda a investigar interrupções de Direct Play e HLS sem registrar tokens da query string. Não altera a reprodução ou os locks de Wi-Fi.

## [0.48.0] - 2026-12-26

### Segurança
- **Administrador sem senha não entra mais pela rede:** o login sem senha de administrador só vale na própria máquina do servidor, e nunca quando há `RUSTYFIN_ADMIN_PASSWORD`. Usuários comuns continuam entrando sem senha pela rede local.
- **Painel sem senha só na própria máquina:** de outro aparelho, defina `RUSTYFIN_ADMIN_PASSWORD` (Docker e servidor sem tela) ou uma senha para o administrador.
- **Pedidos de outras páginas recusados:** o painel confere o `Origin`, e os acessos sem senha conferem o `Host` (DNS rebinding).
- **Android:** o app cria uma senha própria do painel no primeiro uso.

**Ao atualizar:** quem usa o `Admin` sem senha num app de TV ou celular precisa definir uma senha. Depois, revogue as sessões antigas em `/admin`: os tokens já emitidos continuam valendo.

### Corrigido
- **Transcodificação Android:** o workflow compila FFmpeg/ffprobe com `libx264` e MediaCodec a partir de revisões fixas, verifica os segmentos ELF de 16 KB e a integridade dos binários no APK. A inicialização testa uma codificação real em software (não apenas `-version`). O servidor continua iniciando para Direct Play mesmo se o teste falhar. Os fontes correspondentes e os hashes são distribuídos com a release Android.

## [0.47.1] - 2026-12-26

### Corrigido
- **Descoberta automática e identificação no Android (`RustyfinService.kt` / `AndroidManifest.xml`):** adicionada permissão `CHANGE_WIFI_MULTICAST_STATE` com `WifiManager.MulticastLock` ativo enquanto o servidor roda (para receber broadcasts UDP `7359` de clientes na rede) e geração de `RUSTYFIN_SERVER_ID` único por aparelho (`RUSTYFIN_SERVER_NAME = "Rustyfin Mobile"`), evitando conflito com o servidor do PC.

## [0.47.0] - 2026-12-25

### Adicionado
- **Busca manual de legendas pelos apps** (`/Items/{id}/RemoteSearch/Subtitles`), em qualquer idioma, com a chave do OpenSubtitles já configurada no painel. Corrige o aviso "No subtitle provider is set up on the server" do Moonfin. Cada legenda escolhida vira uma faixa externa a mais, guardada no cache; nada é alterado nas pastas de mídia. Só para administradores.

## [0.46.0] - 2026-12-25

### Adicionado
- **Memória de faixas por série (`user_series_tracks`):** o servidor lembra automaticamente o último idioma de áudio e de legenda (incluindo legenda forçada ou desligada `-1`) escolhido pelo usuário em cada série ao reportar reprodução (`PlaybackInfo`, `Sessions/Playing`, `Progress`, `Stopped`) e aplica nos próximos episódios — mesmo quando os índices das faixas variam de um episódio para outro.
- **Capas em WebP com redimensionamento e cache:** `/Items/{id}/Images/{Primary,Backdrop}` agora suporta `?format=webp` e negociação automática via `Accept: image/webp` (com `Vary: Accept`, redimensionamento por `maxWidth`/`maxHeight`/`quality`, cache em `<cache>/resized/` e fallback automático para JPEG se o FFmpeg não tiver `libwebp`).

## [0.45.1] - 2026-12-25

### Adicionado
- **Android — ícones oficiais do Rustyfin:** adicionado ícone adaptativo do lançador (`mipmap-anydpi-v26` com camada `monochrome` para Themed Icons do Android 13+ e mipmaps `mdpi`–`xxxhdpi`) e ícone monocromático de notificação (`ic_stat_rustyfin`) com destaque laranja `#F97316`.

## [0.45.0] - 2026-12-25

### Adicionado
- **Aceleração por hardware no Android (`h264_mediacodec`, experimental):**
  - Novo encoder `Hw::MediaCodec` em `src/transcode` com teste automático de 1 quadro na inicialização (`format=nv12`), fallback automático para `libx264` em caso de indisponibilidade ou erro em tempo de execução no HLS.
  - Seletor **Software (`libx264`)** / **MediaCodec (HW)** na aba Configurações do app Android (desativado por padrão até validação em aparelho físico) e exibição do encoder ativo no relatório de diagnóstico.

## [0.44.0] - 2026-12-25

### Adicionado
- **Android — Jellyfin Web opcional e compatibilidade:**
  - Seleção de pasta local do `jellyfin-web` nas Configurações (exporta `RUSTYFIN_WEB_DIR` e exibe atalho **Abrir Jellyfin Web** na aba Início).
  - Seletor da versão da API Jellyfin anunciada (`RUSTYFIN_JELLYFIN_VERSION`: automática, `10.9.0`, `10.10.0`, `10.10.7`, `10.11.0`) com reinício automático do servidor ao alterar.
- **Android — diagnóstico de conectividade e clientes (`DiagnosticoRede`):**
  - Teste em um toque na aba Configurações que verifica API local, acesso via IP da LAN, descoberta UDP (porta `7359`), rotas essenciais de clientes Jellyfin e `/web/index.html` (quando ativo), com opção de copiar o relatório.

## [0.43.0] - 2026-12-25

### Adicionado
- **Android — perfis de bateria e desempenho (`ModoEnergia`):**
  - **Econômico:** desliga varredura periódica em segundo plano, mantém limite de 1 transcodificação e ativa locks de CPU/Wi-Fi apenas com sessões recentes.
  - **Equilibrado (padrão):** varredura a cada 15 min, limite de 1 transcodificação e locks sob demanda.
  - **Desempenho:** destinado ao aparelho no carregador (varredura a cada 5 min, até 2 transcodificações e locks mantidos; recua para Equilibrado fora do carregador com bateria abaixo de 20%).
- **Android — proteção térmica e gestão inteligente de wakelocks:**
  - `PARTIAL_WAKE_LOCK` sempre com timeout de segurança de 15 min (seguindo as boas práticas do Android) e liberado automaticamente quando o servidor fica ocioso.
  - Pausa térmica automática quando a bateria atinge `>= 45 °C` ou `THERMAL_STATUS_SEVERE`, restaurando o perfil selecionado após normalizar.
- **CI/Release:** seleção individual de plataformas alvo no disparo manual (`workflow_dispatch`) de `release.yml` e atualização do Gradle para `8.14.9`.

## [0.42.0] - 2026-12-25

### Adicionado
- **Nova interface Android em Material Design 3 com 4 abas:**
  - **Início:** controle de iniciar/parar, endereço copiável, botão **Compartilhar**, **QR Code** automático para conectar outros dispositivos, resumo do acervo (filmes, séries, episódios, usuários) e leitura de bateria, temperatura e encoder.
  - **Bibliotecas:** botão **Varrer agora**, criação de novas bibliotecas no app e gestão de múltiplas pastas (**Adicionar**, **Substituir** e **Remover**).
  - **Sessões:** dispositivos conectados com último uso, resumo de transcodificações e revogação individual ou total.
  - **Configurações:** edição direta de nome do servidor, intervalo de varredura e limite de transcodificações; status de TMDB e OpenSubtitles; lista de usuários; diagnóstico de rede e logs rotacionados.

### Alterado
- **CI/Release:** atualizadas as GitHub Actions do workflow de release para versões nativas em Node.js 24 (`actions/upload-artifact@v7`, `actions/download-artifact@v8`, `actions/setup-java@v5` e `gradle/actions/setup-gradle@v6`).

## [0.41.0] - 2026-12-25

### Adicionado
- **Android — estabilidade, rede e bibliotecas seguras:**
  - Rota `PUT /admin/api/folders/paths` para substituição atômica de pastas no servidor sem perder as anteriores em caso de falha.
  - Gerenciamento de bibliotecas no app com suporte a múltiplas pastas (**Adicionar**) e substituição segura (**Substituir** com diálogo de confirmação e proteção contra edição concorrente).
  - Detecção automática de mudanças de rede Wi-Fi/Ethernet (`AmbienteServidor`) atualizando endereço e notificação.
  - Rotação de logs em disco (`RegistroServidor`, limite de 512 KB com arquivo `.1`) e sincronização automática de `versionName` do APK com o `Cargo.toml`.
- **Compatibilidade com [Jellyfin Media Player e jellyfin-web](https://github.com/mensonones/rustyfin/issues/3).**
  As rotas aceitam variações de maiúsculas e minúsculas e preservam IDs e parâmetros.
  `/Artists`, `/SyncPlay/List` e `/Search/Hints` retornam respostas vazias.
  Com `RUSTYFIN_WEB_DIR`, o servidor oferece a interface em `/web/` e redireciona `/` para `/web/index.html`.
  Nesse caso, anuncia a versão `10.10.0`, mínima aceita pelo `jellyfin-web 10.11.11`. Sem a interface,
  mantém `10.9.0`. A variável `RUSTYFIN_JELLYFIN_VERSION` permite escolher outra versão.
- **Limites de codec do aparelho (`CodecProfiles`):** profundidade de cor, level, perfil, HDR e canais passam a contar na
  decisão entre Direct Play, remux e transcode. Na primeira subida, os títulos são inspecionados de novo.
- **Surround no áudio convertido:** quando o app declara `MaxAudioChannels` maior que 2, o AAC mantém até 5.1.

### Corrigido
- **Android — estados do serviço:** `RustyfinService` agora controla `PARADO`, `INICIANDO`, `ATIVO` e `PARANDO`, só marca como ativo após resposta de `/System/Ping` e permite parar com segurança durante a inicialização.
- O painel mostra a versão instalada do Rustyfin em vez da versão da API anunciada aos apps.
- **Remux para MPEG-TS:** codecs que o contêiner não leva bem (AV1, VP9, FLAC...) passam a ser convertidos.

## [0.38.0] - 2026-12-13

### Adicionado
- **Legendas pt-BR configuráveis no painel:** a chave, o usuário e a senha do OpenSubtitles ficam em **Configurações →
  Legendas pt-BR (OpenSubtitles)**, como a chave do TMDB. O valor do painel tem prioridade sobre as variáveis de
  ambiente, e o recurso passa a funcionar no app Android (que não repassa variáveis novas ao servidor). A senha nunca
  volta na resposta da API, e trocar as credenciais esquece o login e a pausa da conta anterior.

## [0.37.1] - 2026-12-13

### Corrigido
- **APK Android não atualizava:** cada release saía assinada com uma chave de debug nova (gerada pela máquina do
  GitHub Actions), e o Android recusava instalar por cima da versão anterior. O APK agora é assinado sempre com a mesma
  chave, guardada nos secrets do repositório, e o workflow falha se ela faltar. **Quem tem a 0.37.0 ou anterior
  instalada precisa desinstalar o app uma vez**; daqui em diante as atualizações instalam por cima. Veja
  [Assinatura do APK](CONTRIBUTING.md#assinatura-do-apk).

## [0.37.0] - 2026-12-13

### Adicionado
- **Versão em inglês ([#1](https://github.com/mensonones/rustyfin/issues/1)):** `README.md` em inglês (o README em português passou para `README.pt-BR.md`) e a documentação completa
  em `docs/en/`, com um link de idioma no topo de cada página.
- **Painel `/admin` em inglês e português:** abre em inglês e tem um botão de idioma na barra (a escolha fica no
  navegador). Os erros da API chegam no idioma do painel (cabeçalho `X-Rustyfin-Lang`).
- **Mensagens do servidor em inglês (`src/i18n.rs`):** logs, erros da API e ícone da bandeja do Windows ficam em inglês,
  ou em português com `RUSTYFIN_LANG=pt-BR` (o idioma do sistema não conta). Os nomes padrão criados pelo servidor
  (bibliotecas "Movies"/"Filmes", pasta "Collections"/"Coleções", "Chapter"/"Capítulo") seguem o mesmo idioma. O app
  Android tem as telas em inglês e português (pelo idioma do celular).
- **Legendas pt-BR do OpenSubtitles:** com `RUSTYFIN_OPENSUBTITLES_API_KEY` (e, opcionalmente, a conta), o servidor baixa
  depois de cada varredura legendas em português do Brasil para os filmes e episódios sem nenhuma, buscando pelo ID do
  TMDB e pelo hash do arquivo. Grava `Filme.pt-BR.srt` ao lado do vídeo (ou no cache, se a pasta for só de leitura) e
  respeita a cota diária. Desligado por padrão. Veja [reprodução](docs/reproducao.md#legendas-pt-br-do-opensubtitles).
- **App Android com visual novo:** tela escura com cartões arredondados, selo de status que pulsa com o servidor ativo,
  botões com efeito de toque e vibração curta, transições suaves e endereço do servidor que se copia com um toque. O
  cartão de logs ganhou o botão **Copiar últimas 100 linhas**.
- **`Filme.pt-BR.srt`:** a legenda externa com sufixo de português (`.pt-BR`, `.pt`, `.por`, `.pob`) é reconhecida, tem
  preferência sobre `Filme.srt` e é anunciada em português, o que a faz ser escolhida pela preferência de idioma.

### Alterado
- **Idioma padrão: inglês.** Sem `RUSTYFIN_LANG=pt-BR`, o servidor fala inglês e busca o TMDB em `en-US`. Para manter
  tudo em português, defina `RUSTYFIN_LANG=pt-BR` no `.env` (ou no `rustyfin.env`). Um idioma do TMDB salvo no painel
  continua valendo.
- **App Android:** identifica as bibliotecas Filmes e Séries pelo ID, e não pelo nome, que agora depende do idioma.

### Corrigido
- **App Android: bibliotecas do `/admin`:** o app mostra todas as bibliotecas do servidor, inclusive as criadas ou
  alteradas no `/admin` (até por outro aparelho), e se atualiza sozinho a cada 5 segundos enquanto está aberto. Antes ele
  só mostrava Filmes e Séries e só lia o servidor ao voltar para o app.
- **App Android (`MainActivity.kt`):** a tela não entra mais em loop ao carregar as bibliotecas. Ela só as busca quando o
  servidor acaba de subir e tenta de novo por alguns segundos enquanto ele inicia.
- **Clippy 1.97:** removido do `Cargo.toml` um lint que não existe (`assert_is_empty`) e corrigidos os avisos
  `float_cmp` e `doc_markdown`; `cargo clippy --all-targets -- -D warnings` volta a passar.

### Segurança
- **Dependências:** limitado o SQLx aos recursos usados com SQLite, removendo do `Cargo.lock` o driver opcional de MySQL e o `rsa` 0.9.10 sinalizado pelo alerta [CVE-2023-49092](https://rustsec.org/advisories/RUSTSEC-2023-0071.html).

## [0.36.3] - 2026-11-30

### Corrigido
- **App Android (`MainActivity.kt` / `RustyfinService.kt`):** removida a sobrescrita das bibliotecas no boot (`RUSTYFIN_SYNC_MEDIA_DIRS`) para manter o `/admin` como fonte da verdade; o app agora exibe e edita **Filmes** e **Séries** separadamente via `/admin/api/folders/paths`.

## [0.36.2] - 2026-11-29

### Corrigido
- **App Android (`MainActivity.kt`):** o picker de pastas agora substitui o caminho anterior em vez de concatenar, adicionada proteção de área segura inferior/superior (`WindowInsetsCompat`) no container de logs e visual renovado.
- **GitHub Actions (`release.yml`):** removido `setup-android@v3` (que falhava buscando o pacote obsoleto `tools`) para usar o `sdkmanager` já presente em `ubuntu-latest`.

## [0.36.1] - 2026-11-29

### Adicionado
- **Análise de mídia no Android (`libffprobe.so` / `RUSTYFIN_FFPROBE`):** `ffprobe_path()` agora aceita `RUSTYFIN_FFPROBE` e `libffprobe.so` ao lado de `libffmpeg.so`, permitindo inspecionar codecs/duração no celular e habilitar `ImageTags` e `BackdropImageTags` para clientes como o Moonfin.
- **APK Android no GitHub Actions (`.github/workflows/release.yml`):** o workflow de release agora gera e publica `rustyfin-vX.Y.Z-android-arm64.apk` alinhado a 16 KB com `ffmpeg` e `ffprobe` embutidos.

### Alterado
- **Cliente HTTP nativo para TMDB e AniList (`src/metadata.rs`):** substituído o `curl` externo por `reqwest` (`rustls-tls-webpki-roots`), eliminando a dependência de `curl` no Android e nos demais sistemas.

## [0.36.0] - 2026-11-29

### Adicionado
- **Servidor no Android (`packaging/android`):** empacotamento nativo para smartphones `arm64-v8a` (`librustyfin.so` alinhado a 16 KB) com Foreground Service (`mediaPlayback`), `PARTIAL_WAKE_LOCK`, `WIFI_MODE_FULL_LOW_LATENCY`, suporte a `ffmpeg` (`RUSTYFIN_FFMPEG`), picker visual de pastas (`OpenDocumentTree`) e guia passo a passo em [docs/android.md](docs/android.md).

### Corrigido
- **Miniaturas no FFmpeg 7+/9.0 (`src/api/images.rs`):** adicionado `-strict unofficial` ao encoder `mjpeg` para aceitar quadros YUV de faixa limitada sem falhar.
- **Painel `/admin`, aba Acervo (`src/admin.html`):** layout responsivo em grade para telas estreitas (`<= 40rem`), evitando que a coluna **Título** seja espremida pelos selos de **Situação**.

## [0.35.0] - 2026-11-29

### Adicionado
- **Coleções de filmes:** os filmes de uma mesma coleção do TMDB (Jogos Vorazes, Harry Potter...) formam um item `BoxSet`,
  como no Jellyfin, na nova pasta **Coleções** dos apps. A coleção abre com os filmes na ordem de lançamento e tem a capa, o
  fundo e a sinopse do TMDB (sem arte, usa a do primeiro filme). Só aparece com dois ou mais filmes que o usuário pode ver;
  os filmes continuam na biblioteca de filmes. `IncludeItemTypes=BoxSet` também lista as coleções.
- Painel, aba **Acervo**: os episódios ficam agrupados sob o nome da série e os filmes sob o nome da coleção, com a
  quantidade de títulos de cada grupo.

### Alterado
- Os detalhes de cada filme já identificado no TMDB são buscados de novo uma vez, na próxima varredura, para descobrir a
  coleção.

## [0.34.1] - 2026-11-19

### Corrigido
- Painel, **Usuários → Entrar na TV com um código**: o formulário estourava a largura do cartão e ficava colado nos usuários.
  Agora é um cartão compacto, com o campo do código grande e de dígitos espaçados (só aceita números e já descarta letras), o
  botão **Autorizar** ao lado (liga só com seis dígitos e responde ao Enter), o seletor de usuário só quando há mais de um, e a
  resposta ali mesmo ("Autorizado como Visita" ou "Código desconhecido ou vencido"). No celular, os campos empilham.

## [0.34.0] - 2026-11-19

### Adicionado
- **Miniaturas ao avançar (trickplay):** o servidor gera, em segundo plano, uma miniatura a cada 10 segundos de cada filme
  e episódio, em folhas de 10 x 10 (320 px de largura), e as anuncia em `Trickplay` nos detalhes do item. As folhas saem em
  `GET /Videos/{id}/Trickplay/{largura}/{n}.jpg`, como no Jellyfin. A geração roda depois de cada varredura, um título por vez
  (o mais novo primeiro), com uma thread do ffmpeg, e espera enquanto houver sessão de transcodificação. Quando o arquivo é
  trocado, as miniaturas são refeitas. `RUSTYFIN_TRICKPLAY=0` desliga.

## [0.33.0] - 2026-11-19

### Adicionado
- **Quick Connect:** entrar num app (a TV) com um código de seis dígitos autorizado por um aparelho já logado, como no
  Jellyfin: `POST /QuickConnect/Initiate`, `GET /QuickConnect/Connect`, `POST /QuickConnect/Authorize` e
  `POST /Users/AuthenticateWithQuickConnect`. O código vale 10 minutos e serve a um único login; há limites de 5 pedidos por
  endereço e 100 no total. O painel também autoriza (**Usuários → Entrar na TV com um código**). `GET /QuickConnect/Enabled`
  deixa de responder sempre `false`; `RUSTYFIN_QUICK_CONNECT=0` desliga.

## [0.32.0] - 2026-11-19

### Adicionado
- **Preferências de áudio e legenda por usuário:** idioma do áudio, "tocar a faixa padrão" (como no Jellyfin), idioma da
  legenda e modo da legenda (`Default`, `Smart`, `OnlyForced`, `Always`, `None`). O servidor as aplica no `PlaybackInfo`,
  indicando `DefaultAudioStreamIndex` e `DefaultSubtitleStreamIndex`. Editáveis no painel (**Usuários → Permissões**,
  `POST /admin/api/users/{id}/playback`) e pelos apps (`POST /Users/Configuration` e `/Users/{id}/Configuration`); os
  valores voltam em `Configuration` de `/Users/Me`. Idiomas por equivalência (`pt`, `pt-BR` e `por` são o mesmo).

### Alterado
- O padrão de anime (áudio japonês e legenda em português) passou a ser o modo Inteligente com esses idiomas, aplicado só a
  quem não escolheu nada. Sem áudio japonês no arquivo e com o áudio padrão em português, a indicação agora é "sem legenda"
  (antes, nenhuma indicação).

## [0.31.0] - 2026-11-19

### Adicionado
- **Capítulos do arquivo.** A varredura lê os capítulos (nome e início) e os detalhes do item os trazem em `Chapters`. Os
  títulos já indexados são inspecionados de novo, uma única vez, para lê-los.
- **Pular abertura e créditos.** `GET /MediaSegments/{id}` devolve `Intro`, `Outro`, `Recap` e `Preview` quando o nome do
  capítulo indica (`Intro`, `Opening`, `Abertura`, `OP`, `Credits`, `Créditos`, `Ending`, `ED`, `Recap`, `Previously`...),
  com filtro por `includeSegmentTypes`. Os apps do Jellyfin com suporte a segmentos mostram o botão de pular. Antes, a rota
  respondia sempre vazio. Arquivos sem capítulos nomeados não têm segmento; a detecção pelo áudio vem depois.
- [ROADMAP](ROADMAP.md): prioridades da fase de reprodução (segmentos, preferências de áudio e legenda, Quick Connect,
  miniaturas ao avançar e o que vem depois).

## [0.30.0] - 2026-11-19

### Removido
- **Perfil oculto.** Todos os usuários ativos aparecem na tela de login. `IsHidden` na política do usuário deixa de
  existir (os apps ainda recebem `false`), e a opção some do painel. A foto de perfil continua.
- **Fila de revisão do acervo, mapeamento de retomada entre edições e comparação de áudio** (`/admin/api/acervo/revisoes*`
  e `/admin/api/acervo/audio/{id}`, e a seção "Manutenção do acervo" do painel). No lugar, o histórico acompanha o
  arquivo sozinho, na varredura:
  - movido para um único caminho novo com o mesmo conteúdo: o item vai junto (como já era);
  - **mesmo caminho com outro conteúdo:** o item fica, com assistido e favorito, e a **posição de retomada é zerada**
    (antes, ele virava uma revisão e o item novo começava do zero);
  - arquivo que sumiu e **um único candidato com o mesmo título** (outra edição renomeada), para um item com histórico: o
    item vai para o caminho novo, com assistido e favorito e sem a posição;
  - cópias e correspondências ambíguas não transferem nada sozinhas.
- Na primeira subida, a tabela `audio_assinaturas` é apagada (era derivada). As revisões pendentes de uma versão anterior
  com um único destino já catalogado viram marcadores de assistido e favorito nesse destino e saem da fila; as demais
  ficam nas tabelas `media_review*`, sem uso, para não perder dados. A coluna `users.is_hidden` também fica no banco, sem uso.

## [0.29.0] - 2026-11-19

### Removido
- **Busca de cenas** (`/cenas`, `GET /api/cenas` e `POST /admin/api/cenas/{id}`), para manter o foco do produto na
  reprodução. Saem também o botão e a ação de indexar cenas no painel, o filtro "Sem cenas indexadas" e o selo de cenas
  da aba Acervo (e `selos.cenas` e `resumo.semCenas` da API do Acervo). O índice de falas era derivado das legendas, então
  as tabelas `cenas_legenda` e `cenas_fontes` são apagadas na primeira subida (as legendas e o ajuste de legendas ficam
  como estavam). A indexação de áudio, a revisão do acervo e as versões preparadas não mudam.

## [0.28.0] - 2026-11-18

### Adicionado
- **Suporte a proxy reverso** (nginx, Caddy, Traefik): `RUSTYFIN_TRUSTED_PROXIES` lista os proxies em que o servidor
  confia para saber o IP real do cliente (`X-Forwarded-For`/`X-Real-IP`). O painel, o login sem senha e as imagens
  anônimas, que valem só para a rede local, passam a usar o IP real. Guia com exemplos em
  [docs/proxy-reverso.md](docs/proxy-reverso.md).
- `tools/testar_proxy.py`: diagnostica o acesso por um proxy (DNS, TLS, `/System/Info/Public`, login, `Range` e WebSocket) e
  aponta a causa de cada falha; é o que mostra por trás do "Could not connect to server" do app do iOS.
- O log avisa quando um login sem senha é recusado por vir de fora da rede local.

### Segurança
- **Atenção ao atualizar:** quem já usa um proxy reverso (mesmo na rede local) precisa definir `RUSTYFIN_TRUSTED_PROXIES`
  com o IP do proxy. Sem isso, o que passa por ele é tratado como da internet: usuários sem senha não entram e as capas
  sem token somem. O log avisa.
- Requisições com cabeçalhos de proxy vindas de quem **não** está em `RUSTYFIN_TRUSTED_PROXIES`, ou de um proxy confiável
  que não informa o cliente, são tratadas como da internet. Antes, um proxy no mesmo PC fazia todo visitante parecer da
  rede local, e o painel e o login sem senha ficavam abertos para a internet.

## [0.27.1] - 2026-11-18

### Corrigido
- Um teste do AniList não passava no clippy mais novo do CI (`manual_assert_eq`); o código do servidor não mudou.

## [0.27.0] - 2026-11-18

### Adicionado
- **Biblioteca do tipo Anime.** Aparece no painel (Filmes, Séries e Anime) e na criação de bibliotecas; para os apps do
  Jellyfin é uma biblioteca de séries (`CollectionType` `tvshows`), e o tipo de verdade vai em `RustyfinType`. Os episódios
  vão para ela como para as séries. Guia em [docs/anime.md](docs/anime.md).
- **Metadados do AniList** para as séries das bibliotecas de anime: sinopse, capa, fundo, gêneros, nota e estúdio, só no
  que o TMDB não trouxe. API pública, sem conta nem chave; uma consulta por série a cada 7 dias no máximo.
  `RUSTYFIN_ANILIST=0` desliga.
- **Áudio japonês e legenda em português como padrão** (`DefaultAudioStreamIndex` e `DefaultSubtitleStreamIndex`) nos
  títulos de anime que têm áudio em japonês.

## [0.26.0] - 2026-11-18

### Adicionado
- Setup do Windows: modo de **atualização e reparo**. Sobre uma instalação existente, o assistente mostra a versão instalada
  e a nova, mantém a configuração, o banco e a porta sem perguntar de novo, e confere o ffmpeg configurado; só mostra a tela
  do ffmpeg se ele não estiver configurado ou tiver sumido (sem o `ffprobe` também conta), e corrige apenas essa linha do
  `rustyfin.env`. Reinstalar a mesma versão vira reparo; instalar uma mais antiga avisa. O teste do setup cobre o caso do
  ffmpeg quebrado.
- A versão aparece sempre no painel (ao lado da marca; o nome do servidor e a porta ficam no passa-mouse) e na bandeja
  (no menu e no texto do passa-mouse). Antes, no painel, ela sumia em telas com menos de 1600 px.

## [0.25.5] - 2026-11-18

### Corrigido
- Listas de gêneros, estúdios, pessoas e filtros (`/Genres`, `/Studios`, `/Persons`, `/Items/Filters`): ficam guardadas por 60 s
  por escopo de bibliotecas e são refeitas no fim de cada varredura, em vez de ler e decodificar o JSON de todos os itens
  a cada chamada.
- Documentação: permissões do Linux, firewall do assistente do Windows e o cache das listas.

## [0.25.4] - 2026-11-18

Correções de uma revisão de código (Argus) sobre a 0.25.3.

### Segurança
- **Linux:** o banco e os dados do serviço agora ficam acessíveis só ao usuário `rustyfin` (`StateDirectoryMode=0750`,
  `UMask=0077`; o instalador corrige as permissões de uma instalação existente). Antes, outros usuários locais podiam
  ler o banco, que guarda os hashes das senhas e os tokens de sessão. Quem atualiza deve **encerrar as sessões e trocar
  as senhas** se a máquina tem outros usuários.
- **Windows:** o assistente não instala mais um script de firewall gravável pelo usuário para executar elevado: a regra é
  criada direto com `netsh`, a partir de binários do System32. Falhas ao registrar a tarefa, iniciar o servidor ou criar a
  regra agora aparecem no assistente, em vez de passarem em silêncio.

### Corrigido
- Windows: numa atualização, a regra de firewall e o endereço mostrado usam a porta já configurada no `rustyfin.env`, e
  não o padrão 8096.
- macOS: o `iniciar.sh` lê o `rustyfin.env` como `CHAVE=VALOR`, e não como código de shell; valores com espaços funcionam
  e nada do arquivo é executado.
- Scanner: um vídeo trocado antes de ganhar o primeiro hash, em um título com histórico (assistido, favorito ou
  posição), agora vira revisão (`substituido`) em vez de herdar o histórico em silêncio.
- Scanner: a migração dos IDs antigos de séries copia os favoritos e deixa de rodar de novo a cada varredura.
- HLS: a limpeza de uma sessão renomeia a pasta de forma atômica e a apaga em segundo plano, então não alcança a
  sessão recriada com a mesma chave nem segura a trava das sessões durante a remoção. O reinício do VOD olha um único
  segmento do disco, e não um por segmento gerado.
- HLS: as receitas de VOD só são guardadas depois que a sessão ganha a vaga, ficam limitadas (256, uma por reprodução) e
  expiram mesmo sem novos pedidos.
- Busca de cenas: o limite de 80 resultados vale para as falas válidas; legendas alteradas desde a indexação não
  esgotam mais o limite e escondem os demais títulos.
- Séries: o filtro por ano usa o mesmo ano que as listas e as opções de filtro (o do episódio, com o da série como
  alternativa).
- Configurações do painel: o `PUT` grava tudo numa transação, sob uma única trava, e publica o estado efetivo uma vez.
- Versões preparadas: as obsoletas (título trocado ou removido) saem do cache antes do cálculo da cota.

## [0.25.3] - 2026-11-18

### Corrigido
- O TMDB tenta novamente por IPv4 quando o curl encontra uma falha na negociação TLS, permitindo
  baixar metadados e capas em redes nas quais a rota IPv6 falha.

## [0.25.2] - 2026-11-18

### Corrigido
- Ícone da bandeja: se a criação do ícone ou o laço de eventos falhar (por exemplo, numa sessão sem área de notificação),
  o erro vai para o `rustyfin.log` e o programa continua como supervisor do servidor, em vez de morrer e deixar o servidor
  sem supervisão. O log registra "Ícone da bandeja criado." quando tudo dá certo.
- O teste do setup mostra as últimas linhas do `rustyfin.log` quando o ícone da bandeja não está em execução.

## [0.25.1] - 2026-11-18

### Adicionado
- Setup do Windows: confere se a porta escolhida (padrão 8096) está livre e, se outro servidor de mídia ou o Rustyfin no
  Docker a estiver usando, avisa e sugere a próxima livre (`porta.ps1`). Numa atualização e no modo sem telas, não pergunta.
- Ícone da bandeja: se o servidor cair logo ao iniciar porque a porta está ocupada, o passa-mouse mostra "a porta está
  ocupada por outro programa" e o `rustyfin.log` explica o que fazer, em vez de reiniciar em silêncio.

## [0.25.0] - 2026-11-18

### Adicionado
- **Ícone na bandeja do sistema (Windows):** novo `rustyfin-tray.exe`, com a logo do projeto. Inicia o servidor sem janela de
  console, o mantém no ar (se cair, sobe de novo, com espera crescente) e traz o menu *Abrir o painel*, *Ver o log*, *Abrir a
  pasta de dados*, *Reiniciar o servidor* e *Sair*; o duplo clique abre o painel. Só uma instância por vez. Se a área de
  notificação não existir (sessão sem desktop), o servidor continua no ar, sem o ícone.
- A logo agora é o **ícone** do `rustyfin.exe`, do `rustyfin-tray.exe` e do setup (`rustyfin.ico`, em sete tamanhos),
  embutida pelo `build.rs`, junto com as informações de versão de cada executável.
- `POST /admin/api/desligar`: desligamento gracioso do servidor, **só a partir do próprio computador**. É o que o menu
  *Sair* e *Reiniciar* usam (com senha do painel configurada, eles forçam o encerramento).
- O setup e o `instalar.ps1` instalam o ícone da bandeja (opção marcada por padrão; `-SemBandeja` o dispensa), e a tarefa
  agendada passa a executá-lo. O teste do setup confere que ele sobe e que sai na desinstalação.

### Alterado
- O servidor Windows e os pacotes do Windows incluem o `rustyfin-tray.exe`; o fluxo de release confere as informações de
  versão dos dois executáveis.

## [0.24.2] - 2026-11-18

### Adicionado
- O `rustyfin.exe` do Windows agora traz informações de versão (produto, versão, descrição, direitos e licença), embutidas
  por um `build.rs` próprio, sem depender do SDK do Windows (`link.exe` no MSVC; `windres` no MinGW). Pré-requisito da
  assinatura de código e útil contra falsos positivos de antivírus. O CI confere o resultado.
- [Assinatura de código e antivírus](docs/assinatura-de-codigo.md): por que o Windows pode bloquear o `.exe` (SmartScreen e
  Smart App Control), como conferir o SHA-256, o que fazer com um falso positivo e o plano de assinatura gratuita pela
  SignPath Foundation, com o texto da política de assinatura.

### Alterado
- No fluxo de release, o setup do Windows (Inno Setup) não bloqueia os demais pacotes se falhar.

## [0.24.1] - 2026-11-18

### Corrigido
- Instalador do Windows, achados ao instalar de verdade: o log saía em UTF-16 e com códigos de cor (agora UTF-8 limpo), a
  mensagem final mostrava sempre a porta 8096 (agora lê `RUSTYFIN_PORT`) e o servidor não subia de novo depois de uma queda
  (a tarefa agendada considerava o script bem-sucedido; o script agora reinicia o servidor depois de 5 segundos). O guia
  avisa que, dentro de aplicativos MSIX, `%LOCALAPPDATA%` pode ser virtualizado e que `-Pasta` resolve.

## [0.24.0] - 2026-11-18

### Adicionado
- **Instalação direta no sistema** ([guia](docs/instalacao-nativa.md)): instaladores de serviço em `packaging/` para Windows
  (tarefa agendada, sem administrador), Linux (systemd) e macOS (launchd), com um modelo de configuração `rustyfin.env`.
- Fluxo `release.yml`: a cada tag `vX.Y.Z`, compila o binário para Windows, Linux (x86_64 e aarch64) e macOS (arm64 e x86_64)
  e anexa os pacotes, com `.sha256`, à versão no GitHub.
- `RUSTYFIN_DATA_DIR`: uma pasta só para o banco e o cache, criada se não existir. Sem ela, nada muda.
- Ao subir sem `ffmpeg`, o log diz como instalá-lo no sistema em uso (`winget`, `brew` ou `apt`/`dnf`).

## [0.23.3] - 2026-11-18

### Adicionado
- `tools/perfil/escolher_perfil.py` mede também `docker-nvidia` (`--gpus all`) e `nativo-nvidia` (NVENC) quando acha uma
  placa NVIDIA. Medido numa RTX 3060 no Docker Desktop: o NVENC funciona no container, mas sem ganho (5,2× contra 5,1× no
  processador), porque o servidor decodifica na CPU; um pipeline todo em CUDA ficou mais lento (3,7×).

## [0.23.2] - 2026-11-18

### Alterado
- Imagens com cache no cliente: capas e fundos saem com `Cache-Control: private, max-age=86400` (antes `no-cache`, que
  obrigava o app a perguntar ao servidor a cada exibição). Rolar uma grade ou voltar a uma tela não refaz os pedidos; depois
  de um dia o app revalida com o `ETag` e recebe `304`. As versões redimensionadas já eram guardadas em disco.

## [0.23.1] - 2026-11-18

### Corrigido
- Moonfin na TV Samsung (Tizen): as capas e os fundos apareciam quebrados. A TV os carrega com `<img>`, que não envia
  token, e o servidor respondia 401. Agora `GET /Items/{id}/Images/...` abre sem token **para clientes da rede local**,
  como o Jellyfin faz; de fora da rede e com `RUSTYFIN_IMAGENS_ANONIMAS=false` as imagens voltam a exigir token. O resto
  continua exigindo token.

### Adicionado
- Com `RUST_LOG=rustyfin=debug`, o log registra cada requisição recusada com 401 (só o caminho, sem a query, e o aparelho),
  o que permite achar o motivo de uma tela quebrada num app.

## [0.23.0] - 2026-11-18

### Adicionado
- `tools/perfil/escolher_perfil.py`: mede a transcodificação em Docker e nativo, no processador e na GPU, com os mesmos
  argumentos de `ffmpeg` do servidor, e recomenda o perfil. Saída em tabela ou em JSON (`--json`), sem alterar o sistema.
- [Qual perfil escolher](docs/escolher-perfil.md), com o resultado de uma máquina real (Windows, Intel UHD): Quick Sync
  nativo 8,2× o tempo real usando 0,6 núcleo, contra 5,1× e 11,8 núcleos do Docker no processador.
- [Guia para LLM](docs/guia-llm.md): procedimento para um assistente de IA medir a máquina, interpretar o JSON e responder.

## [0.22.5] - 2026-11-18

### Alterado
- Perfil de release com LTO completa, uma unidade de geração de código e símbolos removidos: o binário caiu de 18,0 MB
  para 10,8 MB e a API sob concorrência ganhou cerca de 7% em vazão (até 16% em algumas rotas). Transcodificação,
  memória em repouso e subida não mudaram. Medição em [docs/desempenho.md](docs/desempenho.md#perfil-de-release-otimizado-v0225).

## [0.22.4] - 2026-11-18

### Corrigido
- Configurações: os cartões Servidor e Metadados online têm a mesma largura e a mesma altura, com a barra de salvar
  alinhada no pé de cada um, e não deixam mais uma coluna vazia em telas largas.

## [0.22.3] - 2026-11-18

### Corrigido
- Diagnóstico: o fim da tela deixava uma coluna vazia e cartões de larguras diferentes. Agora são duas colunas iguais, com
  as seções recolhidas empilhadas à esquerda e o diagnóstico antes do Play à direita; em telas estreitas vira uma coluna.

## [0.22.2] - 2026-11-18

### Adicionado
- Aba **Acervo**: miniatura da capa de cada título na lista, carregada sob demanda conforme a rolagem. Títulos sem capa
  local nem do TMDB mostram um quadro do próprio vídeo.
- Rota `GET /admin/api/acervo/{id}/capa` para o painel (as outras rotas de imagem exigem o token de um usuário).

## [0.22.1] - 2026-11-18

### Alterado
- Aba **Acervo**: a barra de paginação aparece sempre, com o intervalo mostrado ("Mostrando 1 a 50 de 120"), botões
  Primeira, Anterior, Próxima e Última e a escolha de 25, 50, 100 ou 200 títulos por página. O tamanho da página é
  pedido à API (`porPagina`, de 10 a 200); busca, filtros e páginas continuam sendo resolvidos no servidor.

## [0.22.0] - 2026-11-18

### Adicionado
- Aba **Acervo** no painel: lista paginada de filmes e episódios com busca por título, série ou caminho, filtro por
  biblioteca e por situação (sem metadados, sem capa, sem legenda, assinatura pendente, sem cenas, não analisados), com
  as contagens de cada filtro. Cada linha mostra a biblioteca, o formato, os codecs, o tamanho e a duração, e tem
  ações para indexar cenas e áudio, ajustar a legenda e copiar o caminho. Também está na paleta de comandos.
- Rota `GET /admin/api/acervo`, com teste de integração (selos, busca, filtros, biblioteca e paginação).

### Documentação
- Novo guia [Primeiros passos](docs/primeiros-passos.md): instalação com Docker, como montar as pastas de mídia, painel,
  conexão do app, GPU, atualização, backup e acesso de fora de casa.
- Novo [Migrando do Jellyfin](docs/migrando-do-jellyfin.md): quando vale a pena trocar (e quando não), o que o Rustyfin tem a
  mais e a menos e como testar lado a lado sem risco.
- README com a seção "Por que usar" e um início rápido que cobre a montagem das pastas.

## [0.21.1] - 2026-11-18

### Alterado
- O painel aproveita a largura da tela: o conteúdo vai até 1760 px, com margens que crescem com a janela. Bibliotecas,
  usuários e sessões viram grades de cartões, e Configurações e Diagnóstico passam a usar duas colunas em telas largas.

## [0.21.0] - 2026-11-18

### Alterado
- Painel de administração redesenhado: tema Coral com modo claro e escuro (segue o sistema e lembra a escolha), barra
  superior com as cinco abas, paleta de comandos (Ctrl K) e avisos só do que precisa de atenção (FFmpeg ausente, painel
  sem senha, assinaturas pendentes).
- Listas de bibliotecas, usuários e sessões com estados de carregamento, vazio e erro; ações raras em menus; barra de
  varredura com progresso; configurações com indicação de alterações não salvas e botão de descartar.
- `confirm()` e `prompt()` do navegador trocados por diálogos próprios, acessíveis por teclado.
- A página `/cenas` usa o mesmo visual e o mesmo tema do painel.
- Todos os ids e chamadas à API do painel foram preservados; só o seletor de seção do celular deu lugar às abas, que
  rolam de lado.

### Adicionado
- Fontes Geist e Geist Mono (licença OFL) e ícones Lucide (ISC) embutidos no binário, sem CDN. Rotas públicas
  `/assets/fontes/geist-latin.woff2` e `/assets/fontes/geist-mono-latin.woff2`, com cache longo.
- Teste de integração das rotas de fontes.

## [0.20.4] - 2026-11-18

### Adicionado
- O painel avisa, ao buscar um título para indexar áudio e cenas, quantos arquivos ainda aguardam a assinatura (hash) em
  segundo plano, em vez de só falhar na hora de indexar.

### Testado
- Indexação e busca de cenas de ponta a ponta: lê o SRT, conta os trechos, respeita o progresso e os spoilers, substitui o
  índice ao reindexar e não devolve o texto antigo quando a legenda muda.
- Recusas de indexar cenas e áudio (título inexistente ou sem assinatura), versões preparadas (rotas vazias, chave
  desconhecida, só observa títulos com hash, uma sessão por usuário, ocupado enquanto há reprodução, expiração) e a
  assinatura de áudio (sem hash, assinatura já existente, arquivo alterado, trechos sem informação).
- Medida da busca de cenas: 0,2 a 0,3 s com 1 milhão de falas e 0,6 a 1,0 s com 3 milhões.

## [0.20.3] - 2026-11-18

### Corrigido
- Ajustar uma legenda SRT logo depois da primeira varredura salvava um ajuste que era **descartado em silêncio** quando o hash do
  vídeo passava a existir (a assinatura do ajuste inclui esse hash, que desde a v0.17.3 é calculado em segundo plano). Agora a
  prévia e o salvamento respondem 409 até o hash existir.
- As mensagens do painel para indexar áudio e cenas e para ajustar legendas explicam que a assinatura do arquivo ainda está
  sendo calculada, em vez de um erro genérico.

### Adicionado
- `GET /admin/api/status` informa `scan.signaturesPending`, quantos arquivos ainda esperam o hash.
- `RUSTYFIN_PREPARO_MAX_BYTES` documentado na tabela de variáveis (`0` impede novos preparos).

### Adicionado
- `tools/gpu_test/gpu_test.py`: testes do transcode por GPU para rodar fora do Docker (Quick Sync no Windows, VAAPI no Linux). Gera
  vídeos de teste, inclusive uma legenda PGS, e confere formatos, HDR, ABR, avanço, fMP4, 4K, AV1, entrelaçado, legenda de
  imagem queimada, sessões simultâneas e a volta para software.

### Testado
- Na GPU Intel real (Quick Sync, Windows nativo) com arquivos gerados: 4K (H.264 e HEVC), AV1, H.264 entrelaçado e legenda de
  imagem (PGS) queimada, em H.264 e em HEVC. Todos funcionam; resultados em `docs/reproducao.md`.

## [0.20.2] - 2026-11-18

### Corrigido
- H.264 de **10 bits** (Hi10P) falhava com a GPU Intel: ela não decodifica esse perfil e o ffmpeg não cai para a CPU sozinho.
  Agora só o HEVC usa 10 bits na decodificação por hardware; o H.264 de 10 bits é decodificado na CPU e codificado na GPU.

### Adicionado
- **Volta automática para software.** Quando o ffmpeg com GPU encerra com erro numa sessão HLS, o servidor refaz a sessão com
  `libx264` no mesmo ponto e registra um aviso, em vez de devolver 404 ou repetir o mesmo erro.

### Testado
- Numa GPU Intel real (Quick Sync, Windows nativo): H.264 8 e 10 bits, HEVC 8 e 10 bits, HDR10 com tone mapping, VP9, segmentos
  de 6 s exatos, avanço, ABR, fMP4, stream progressivo e três sessões simultâneas (4,8× cada com ~34% da CPU, contra 2,5× e ~97%
  do `libx264`).

## [0.20.1] - 2026-11-18

### Adicionado
- `tools/gpu-check.sh` (também em `/app/gpu-check.sh` na imagem): diagnóstico da GPU dentro do container. Testa o
  dispositivo, a permissão, o `vainfo`, a codificação e a decodificação por hardware e a velocidade contra o `libx264`, e
  imprime um resumo para colar numa issue.
- No Docker Desktop (WSL2) o log avisa que a GPU Intel não é repassada ao container e aponta o caminho nativo do Windows.
- Guia do Rustyfin nativo no Windows com o Quick Sync (`docs/reproducao.md#windows`).

### Alterado
- O aviso "ffmpeg falhou ao gerar miniatura" agora inclui a mensagem de erro do ffmpeg.

## [0.20.0] - 2026-11-18

### Adicionado
- **Limite automático de transcodificações.** Sem `RUSTYFIN_MAX_TRANSCODES` e sem valor salvo no painel, o servidor calcula o
  limite pelo hardware: 4 com GPU; senão metade das CPUs, de 2 a 8 (respeita o `--cpus` do Docker). O log e o painel mostram
  o valor em uso. Antes o padrão era sempre 2.
- **GPU no Docker em dois comandos.** `tools/gpu-setup.sh` detecta o dispositivo e o grupo `render` do host e grava o `.env`
  para o novo `docker-compose.gpu.yml`, que repassa `/dev/dri` e o `group_add`. Depois, `docker compose up -d`.
- Quando a GPU existe mas o container não tem permissão para abri-la, o log diz qual `group_add` falta, em vez de uma falha
  genérica do ffmpeg.

### Corrigido
- O limite de transcodificações salvo no painel era ignorado ao reiniciar o servidor (a subida só lia o ambiente). Agora o
  valor salvo vale, depois o do ambiente, depois o automático.

## [0.19.0] - 2026-11-18

### Adicionado
- **Decodificação por hardware.** Com um encoder de GPU ativo, o Rustyfin agora também decodifica H.264 e HEVC (8 e 10 bits,
  4:2:0) na GPU e mantém os quadros lá até o encoder (`scale_vaapi`/`vpp_qsv`), como o Jellyfin. Na subida o servidor testa a
  decodificação com um vídeo de exemplo; se falhar, a GPU só codifica. Legendas queimadas, HDR para SDR e ABR seguem pela
  CPU (decodifica na CPU e só o encode vai para a GPU). `RUSTYFIN_HWACCEL_DECODE=false` desliga a decodificação na GPU.
- **Quick Sync no Windows.** Com o Rustyfin rodando direto no Windows (fora do Docker) e um ffmpeg com QSV, o encoder `auto`
  escolhe `h264_qsv` na GPU Intel (via D3D11), sem `/dev/dri`.
- Controle de taxa por fabricante, como o Jellyfin: `-rc_mode VBR` no VAAPI (`CBR` com o driver `i965`, detectado na
  subida) e `maxrate = bitrate + 1` no Quick Sync.

### Corrigido
- Com o Quick Sync, os segmentos HLS saíam com ~10 s em vez de 6 s (o encoder ignora `-force_key_frames`), então os cortes não
  batiam com a playlist e a reprodução ficava lenta. Agora o intervalo de quadros-chave vem do fps do vídeo (`-g` e
  `-keyint_min`), como no Jellyfin.
- O `hwupload` do Quick Sync não usa mais `extra_hw_frames=64`, que o D3D11 do Windows recusa.

### Medido
- Numa Intel UHD (Tiger Lake) com o Rustyfin nativo no Windows, transcodificando 3 minutos de um filme 1080p para 700 kbps:
  `libx264` ≈ 7× o tempo real usando ≈ 85% da CPU do sistema; Quick Sync com decodificação na GPU ≈ 11,5× usando ≈ 21%.
  O modo "só codifica na GPU" fez 6,7× com ≈ 52%. O VAAPI no Linux ainda não foi exercitado numa GPU real.

## [0.18.0] - 2026-11-18

### Adicionado
- Aceleração por hardware com GPU Intel (e AMD) no Linux. O encoder padrão passa a ser `auto`: se o container enxerga a
  GPU (`/dev/dri`) e um quadro de teste codifica, o transcode usa `h264_vaapi`; senão segue em software (`libx264`).
  Também aceita `h264_vaapi` e `h264_qsv` (Quick Sync, experimental) escolhidos à mão; se o escolhido não funcionar, o
  servidor avisa no log e usa `libx264` em vez de quebrar a reprodução. O painel mostra o encoder realmente em uso.
- Os filtros (legendas queimadas, HDR para SDR, ABR) rodam na CPU e só o resultado sobe para a GPU, então todos os modos de
  transcode funcionam com o encoder de hardware. O vídeo copiado (remux) nunca abre a GPU.
- `RUSTYFIN_HWACCEL_DEVICE` (padrão `/dev/dri/renderD128`) escolhe o dispositivo de renderização.
- A imagem Docker (amd64) inclui os drivers Intel (`intel-media-va-driver-non-free`, `i965-va-driver`), as bibliotecas do
  Quick Sync e o `vainfo` (+69 MB). O `docker-compose.yml` traz o exemplo comentado para repassar a GPU.

### Observação
- Esta versão foi validada por testes dos argumentos do ffmpeg e dos fallbacks, mas **não numa GPU Intel real**: o Docker
  Desktop no Windows não repassa `/dev/dri` ao container. Quem testar numa máquina Linux com GPU Intel, por favor relate o
  resultado.

## [0.17.5] - 2026-11-18

### Corrigido
- O servidor ignorava o `SIGTERM`: como PID 1 no container, o `docker stop` esperava o prazo inteiro e terminava com
  `SIGKILL` (código 137), o que deixava todo reinício lento (3,6 s com o prazo curto desta máquina, 10 s no padrão do
  Docker). Agora `SIGTERM` e `SIGINT` encerram as transcodificações, fecham o banco (checkpoint do WAL) e saem com
  código 0: o reinício a quente caiu de 3,6 s para 0,8 s.

## [0.17.4] - 2026-11-17

### Corrigido
- Parar um filme transcodificado e abrir outro em seguida podia devolver 503 por até 90 s, porque o ffmpeg do primeiro seguia ocupando a vaga. Agora `Sessions/Playing/Stopped` encerra o ffmpeg na hora, e com o limite cheio a sessão parada há mais de 12 s cede a vaga. No benchmark, as 4 sessões simultâneas passaram de 2 para 4 bem-sucedidas.

### Alterado
- O x264 usa os mesmos ajustes de busca de movimento do Jellyfin (`subme=0`, `me=hex`, `rc_lookahead=10`): a velocidade de uma sessão transcodificada subiu de 3,0x para 13,8x o tempo real em 4 CPUs (Jellyfin: 12,2x). O benchmark contava 6 s por segmento e o Jellyfin usa 3 s, o que inflava o número dele; agora soma a duração real.

## [0.17.3] - 2026-11-17

### Corrigido
- A primeira varredura de uma biblioteca grande lia todos os arquivos inteiros para calcular o hash de conteúdo (286 s para 30 GB). Agora o hash só é calculado na varredura quando decide algo (arquivo substituído ou possível destino de um arquivo que sumiu) e o restante é preenchido em segundo plano: a mesma varredura leva 3 s. Um arquivo movido antes de o hash existir não é movido sozinho e vai para a fila de revisão do acervo.

## [0.17.2] - 2026-11-17

### Alterado
- Painel com diretório compacto de bibliotecas e coluna de operações.
- Busca de cenas com falas em destaque e resultados organizados em uma linha do tempo.

## [0.17.1] - 2026-11-17

### Alterado
- Painel administrativo com navegação lateral e manutenção agrupada abaixo das bibliotecas.
- Busca de cenas com status de carregamento, horários em coluna e atualização ao alternar spoilers.

## [0.17.0] - 2026-11-17

### Adicionado
- Sugestão de retomada por assinatura de áudio, com confirmação manual e fallback.
- Recomendações e preparo local de MP4 para conversões progressivas recorrentes.
- Busca autenticada de falas SRT com prévias filtradas pelo progresso do perfil.

## [0.16.0] - 2026-11-17

### Adicionado
- Mapeamento manual de retomada entre edições na revisão do acervo, com dois pontos,
  prévia por perfil e confirmação de cada posição.

## [0.15.0] - 2026-11-17

### Adicionado
- Fila de revisão em Bibliotecas para substituições, cópias ambíguas e possíveis novas edições.
  O administrador pode transferir favoritos e marcações de assistido para um destino confirmado.

## [0.14.0] - 2026-11-17

### Adicionado
- Ajuste reversível de legendas SRT externas e embutidas por título e faixa: atraso fixo,
  desvio progressivo por dois pontos e prévia no painel.

## [0.13.0] - 2026-11-17

### Alterado
- Mover um arquivo de mídia para outro caminho pode preservar o ID, o progresso e os favoritos.
  O scanner compara o SHA-256 e reaproveita o ID quando há uma única origem ausente e um
  único destino novo. Cópias simultâneas continuam como itens separados.

## [0.12.0] - 2026-11-17

### Adicionado
- Diagnóstico local antes do Play no painel. Compara até dois dispositivos, simula faixas
  de áudio e legenda e explica por que o servidor escolheria Direct Play, remux ou transcodificação.

## [0.11.0] - 2026-11-17

### Corrigido
- A varredura listava a pasta inteira a cada vídeo (um `stat` por entrada), o que a tornava quadrática: com 1.000 vídeos numa pasta levava 3,5 minutos e com 3.000 não terminava. Agora cada pasta é lida uma única vez: 1.000 arquivos em ~16 s, 3.000 em ~76 s, e um arquivo novo aparece em menos de 1 s.

### Adicionado
- Logotipo do projeto, com fundo transparente e uma variante para temas escuros, no `README` (que troca sozinho conforme o tema), no painel (cabeçalho e ícone da aba, também transparentes e com variante escura) e em `docs/assets/`, com uma imagem de pré-visualização social.

### Alterado
- **Compatibilidade com clientes Jellyfin:** capas e fundos exigem token no cabeçalho ou na query (`api_key`). Segmentos e arquivos de inicialização HLS também exigem token. As playlists já incluem a credencial nas URLs para players que não reenviam cabeçalhos. Avatares exibidos na tela de login continuam públicos. Veja a [documentação de segurança](docs/usuarios-e-seguranca.md).
- Episódios com e sem ano são agrupados quando a pasta da série tem um único ano conhecido. Séries homônimas de anos diferentes mantêm IDs distintos.
- Painel administrativo responsivo, com estado da varredura em Bibliotecas, listas compactas e diagnóstico de serviços.
- Documentação reorganizada em `docs/`: configuração, usuários e segurança, reprodução, clientes, arquitetura, API, solução de problemas, desempenho (antes `BENCHMARK.md`) e desenvolvimento. O `README` virou uma apresentação com início rápido e índice.
- Compilar o projeto agora exige **Rust 1.85 ou mais novo** (edição 2024). A imagem Docker não é afetada.
- Organização interna: biblioteca (`lib.rs`) separada do binário, `transcode` dividido em módulos, testes de integração em `tests/`, Clippy sem avisos na integração contínua e `AGENTS.md` com as diretrizes para agentes. Sem mudança de comportamento.

## [0.10.0] - 2026-11-17

### Adicionado
- Foto de perfil: `GET/POST/DELETE /Users/{id}/Images/Primary` e `PrimaryImageTag` no usuário. Aceita JPEG, PNG, WebP e GIF (até 8 MB, imagem crua ou base64 como o Jellyfin Web), só o próprio usuário ou um administrador troca. A tela de login mostra as fotos, e o painel permite enviar e remover.
- Perfil oculto (`IsHidden`): some da lista da tela de login, mas continua entrando ao digitar o nome. Configurável no painel e pela política do usuário.

## [0.9.0] - 2026-11-17

### Adicionado
- Aba **Sessões** no painel `/admin`: lista os dispositivos conectados (aparelho, app, usuário e último uso) e permite encerrar uma sessão ou todas. O token nunca é exposto.
- Expiração de tokens sem uso (`RUSTYFIN_TOKEN_TTL_DAYS`; por padrão nunca expira).
- Configurações do servidor no painel: nome (apps e descoberta automática), intervalo do scan e limite de transcodificações simultâneas. Aplicam-se na hora e têm prioridade sobre as variáveis de ambiente.

## [0.8.0] - 2026-11-17

### Adicionado
- Fotos das pessoas do elenco e da equipe: `People[].PrimaryImageTag`, `ImageTags` em `/Persons` e `/Items/{id}/Images/Primary` para a pessoa (baixada do TMDB na primeira requisição, com cache, `maxWidth` e ETag). Itens enriquecidos antes são completados em segundo plano.

## [0.7.0] - 2026-11-17

### Adicionado
- Elenco, diretores, roteiristas, estúdios, classificação indicativa, slogan e trailers do TMDB nos filmes, séries e episódios (herdam da série). Itens já enriquecidos são completados em segundo plano.
- `/Genres`, `/Studios`, `/Persons` e `/Items/Filters` com dados reais, e os filtros `Genres`, `Years` e `OfficialRatings` em `/Items`.

## [0.6.0] - 2026-11-17

### Adicionado
- Avanço livre em HLS: transcodificações completas oferecem uma playlist VOD com todos os segmentos e geram os segmentos sob demanda, reiniciando o ffmpeg no ponto pedido quando o usuário avança ou volta além do que já foi gerado. A sessão ociosa encerrada é recriada ao pedir um segmento. Com vídeo copiado (*remux*) a playlist continua crescendo.

## [0.5.1] - 2026-11-17

### Corrigido
- Direct Play na TV Samsung (Moonfin Tizen): arquivos MP4/M4V/MOV passam a ser informados como contêiner `mov` e o `PlaybackInfo` não envia mais `DirectStreamUrl`, como o Jellyfin; a TV monta a própria URL `stream.mov` e lê por trechos, abrindo em poucos segundos e permitindo avançar.
- O servidor HTTP envia os nomes de cabeçalho em `Title-Case` (`Accept-Ranges`, `Content-Range`...), como o Kestrel do Jellyfin.
- As respostas de vídeo trazem `Last-Modified` e `ETag` e respeitam `If-Range`; o `MediaSource` informa o `Bitrate`.
- Perfis de cliente que listam `mp4` ou `mov` reconhecem ambos para Direct Play.

## [0.5.0] - 2026-11-17

### Adicionado
- Capas e backdrops locais de séries e capas de temporadas, com preferência sobre as imagens correspondentes do TMDB.

## [0.4.0] - 2026-11-17

### Adicionado
- ABR em HLS MPEG-TS e fMP4. Transcodificações elegíveis oferecem duas qualidades simultâneas na playlist mestre.

## [0.3.0] - 2026-11-17

### Adicionado
- Legendas: trilhas de texto embutidas são extraídas (SRT/VTT/ASS) e entregues como `External` em `/Videos/{id}/{src}/Subtitles/{n}/Stream.{ext}`; legendas de imagem (PGS/DVD) são queimadas no transcode quando selecionadas.
- Trilhas informam título e flag de legenda forçada.
- Arquivos SRT com o mesmo nome do vídeo (ex.: `Filme.mkv` e `Filme.srt`) aparecem como trilhas externas após a varredura.
- HLS em fMP4 para perfis de cliente que pedem MP4 com protocolo HLS.
- Tone mapping de HDR PQ/HLG para SDR BT.709 na recodificação de vídeo, quando o FFmpeg oferece os filtros necessários.

## [0.2.0] - 2026-11-17

### Segurança
- Conta sem senha (como o `Admin` inicial) só autentica a partir de rede privada; de IP público o login é recusado.
- O log de requisições registra só método e caminho: o `api_key` da URL não vai mais para os logs.

### Alterado
- **IDs de séries e temporadas passam a incluir o ano** (do nome do arquivo ou da pasta da série): "Ghosts (2019)" e "Ghosts (2021)" são séries distintas. Os dados do TMDB e o poster da temporada migram sozinhos; progresso e favoritos não são afetados. Apps que guardaram o ID antigo precisam navegar de novo a partir da biblioteca.
- Direct Play lê o arquivo em blocos de 256 KB (era 4 KB): de ~22 para ~183 MB/s.
- Varredura em paralelo (`RUSTYFIN_SCAN_CONCURRENCY`), imagens redimensionadas (`maxWidth`/`maxHeight`/`quality`) com cache em disco e ETag/304, metadados do TMDB em lotes paralelos e pré-geração das miniaturas após cada varredura.

### Corrigido
- Varredura incompleta (erro de leitura em subpasta) ou falha ao ler as bibliotecas não apagam mais o catálogo nem o progresso.
- "Continuar assistindo" em biblioteca de séries retorna episódios; NextUp lê só séries já assistidas.
- O plano de reprodução usa o codec da faixa de áudio selecionada.
- IDs de item com hífen/maiúsculas são aceitos nos relatórios de progresso.
- Miniaturas geradas são renovadas quando o vídeo é substituído.
- Sempre sobra um administrador ativo, mesmo com pedidos simultâneos; salvar a chave do TMDB em paralelo não deixa o valor em uso desatualizado.

## [0.1.0] - 2026-11-17

Primeira versão.

### Adicionado
- Servidor de mídia em Rust (binário único + SQLite WAL) compatível com a API de clientes Jellyfin (Moonfin, Swiftfin, Findroid).
- Varredura automática paralela das pastas, com ffprobe, monitoramento de arquivos e parser de nomes (filmes e séries).
- Metadados do TMDB (sinopse, nota, gêneros, posters, arte por temporada) em lotes paralelos.
- Direct Play com `Range`, remux e transcodificação HLS via ffmpeg.
- Imagens com redimensionamento (`maxWidth`/`maxHeight`/`quality`), cache em disco, ETag/304 e pré-geração de miniaturas.
- Usuários com senha (Argon2), permissões por biblioteca, limite de tentativas e painel web em `/admin`.
- Descoberta automática na rede (UDP 7359).
- Imagem Docker com ffmpeg incluído.
