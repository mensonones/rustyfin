# Rustyfin no Android (Servidor de Mídia no Smartphone)

> 🇺🇸 [Read in English](en/android.md)

Este guia documenta o passo a passo para compilar, empacotar e rodar o **Rustyfin** nativamente em um smartphone Android (ARM64 / `aarch64`, testado no Galaxy S23 FE com Android 16) usando o projeto em [`packaging/android`](../packaging/android).

---

## 1. Arquitetura no Android

Para rodar com desempenho nativo e sem ser encerrado pelo gerenciamento de energia do Android 15/16:

1. **Binário nativo em `jniLibs` (`librustyfin.so`)**:
   - No Android 10+, o SELinux bloqueia `execve()` em arquivos gravados na pasta de dados do app (`filesDir`).
   - Empacotar o executável Rust como `app/src/main/jniLibs/arm64-v8a/librustyfin.so` com `packaging.jniLibs.useLegacyPackaging = true` e `android:extractNativeLibs="true"` faz o sistema extrair o binário para `applicationInfo.nativeLibraryDir` com permissão de execução.
2. **Foreground Service (`mediaPlayback`), estados, rede e logs**:
   - O `RustyfinService` usa `foregroundServiceType="mediaPlayback"` (que não sofre o limite de 6 horas imposto ao tipo `dataSync` no Android 15/16).
   - Mantém o `PowerManager.PARTIAL_WAKE_LOCK` em todos os perfis enquanto o servidor estiver ativo, inclusive ocioso, renovando a cada 30 s (timeout de segurança de 15 min). **Econômico** solicita WifiLocks apenas com sessões recentes; **Equilibrado** e **Desempenho** os mantêm enquanto ativos, exceto sem sessões recentes quando a bateria está abaixo de 20% e fora do carregador. Em superaquecimento (`>= 45 °C` ou `THERMAL_STATUS_SEVERE`), libera os WifiLocks e reduz atividades do servidor, mas mantém a CPU para responder a clientes. O `WifiManager.MulticastLock` permite descoberta UDP `7359` e é liberado junto aos outros locks ao parar o servidor. O consumo em repouso pode aumentar.
   - Solicita `WIFI_MODE_FULL_HIGH_PERF` até Android 13 (API 33, depende do hardware) e `WIFI_MODE_FULL_LOW_LATENCY` a partir do Android 10. No Android 14+ o HIGH_PERF foi substituído por LOW_LATENCY, que não atua com a tela apagada. Isenção de otimização de bateria é relevante para Doze; o app pede uma vez automaticamente e mostra o estado real em Configurações > Perfil de energia, onde também permite solicitar novamente. Essas medidas não garantem Wi-Fi sem economia em todos os aparelhos.
   - Gera e persiste um `RUSTYFIN_SERVER_ID` único por aparelho (e `RUSTYFIN_SERVER_NAME = "Rustyfin Mobile"`) para não conflitar com outros servidores Rustyfin na mesma rede.
   - Controla explicitamente os estados (`PARADO`, `INICIANDO`, `ATIVO`, `RECUPERANDO`, `PARANDO`): só marca como **ATIVO** após resposta HTTP 2xx em `/System/Ping`, com timeout de inicialização de 60 s após lançar o executável. O watchdog verifica a API via loopback a cada 30 s (três falhas consecutivas acionam a recuperação) e também detecta o encerramento do processo nativo independentemente do stdout.
   - Na recuperação, cancela os monitores antigos, encerra o processo anterior e tenta novamente após 5, 10 e 20 s, no máximo três vezes. O orçamento só volta ao máximo após 5 min de pings saudáveis ou uma partida manual. O botão **Parar servidor** cancela a recuperação e deixa o servidor parado mesmo ao reabrir a interface. Caso o orçamento seja esgotado, é necessário iniciar manualmente. O watchdog usa somente localhost; não tenta recuperar o servidor por uma queda de Wi-Fi nem contornar um encerramento imposto pelo Android.
   - Monitora mudanças de rede Wi-Fi/Ethernet (`AmbienteServidor` com `ConnectivityManager.NetworkCallback`) para atualizar automaticamente o endereço exibido e a notificação sem precisar reiniciar o app.
   - Rotaciona o arquivo de log em disco (`RegistroServidor`: `rustyfin.log` → `rustyfin.log.1`, limite de 512 KB) e mantém as últimas 120 linhas em memória.
3. **Acesso direto ao armazenamento e bibliotecas independentes**:
   - Com `MANAGE_EXTERNAL_STORAGE`, o binário Rust lê `/sdcard/...` diretamente via `std::fs`, `walkdir` e `inotify` sem passar por wrappers SAF lentos.
   - O banco SQLite (`/admin`) é a fonte da verdade das bibliotecas. Na UI (`MainActivity`), o cartão de bibliotecas lista **todas** as bibliotecas do servidor, inclusive as criadas no `/admin` (atualizado a cada 5 s enquanto o app está aberto). Sem nenhuma, ele oferece **Filmes** e **Séries**. Cada biblioteca aceita múltiplas pastas (**Adicionar**) ou substituição atômica (**Substituir**, via `PUT /admin/api/folders/paths` com diálogo de confirmação e detecção de edição concorrente). O seletor usa `ActivityResultContracts.OpenDocumentTree()` e converte a URI (`primary:Pasta` → `/sdcard/Pasta`, volumes externos → `/storage/<id>/Pasta`).

> **Nota sobre GPU / TPU / NPU no smartphone**: a TPU/NPU do celular é voltada para inferência de IA e não participa do servidor HTTP nem de codificação de vídeo. Para máxima performance e menor aquecimento/consumo de bateria, priorize **Direct Play** e **Remux** (`-c:v copy`).

---

## 2. Pré-requisitos no PC

- **Rust** com o target Android ARM64:
  ```bash
  rustup target add aarch64-linux-android
  ```
- **Android SDK** (`platforms/android-36` ou superior) e **Android NDK** (testado com NDK `27.1.12297006`).
- **Java 17 ou 21** e **Gradle 8.14.9** (ou wrapper).
- **ADB** conectado ao aparelho (`adb devices -l`).

---

## 3. Compilar o Rustyfin para Android (`aarch64`) com alinhamento de 16 KB

Dispositivos com Android 15/16 exigem que todos os segmentos `PT_LOAD` de arquivos em `jniLibs/` tenham **alinhamento de página de 16 KB (`16384`)**. Sem isso, o sistema exibe um aviso de incompatibilidade ao abrir o app.

### No Windows (PowerShell)

```powershell
Set-Location "C:\Users\menso\Documents\rustyfin"
$ndk = "$env:LOCALAPPDATA\Android\Sdk\ndk\27.1.12297006\toolchains\llvm\prebuilt\windows-x86_64\bin"

$env:CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER = "$ndk\aarch64-linux-android28-clang.cmd"
$env:CC_aarch64_linux_android = "$ndk\aarch64-linux-android28-clang.cmd"
$env:AR_aarch64_linux_android = "$ndk\llvm-ar.exe"
$env:RUSTFLAGS = "-C link-arg=-Wl,-z,max-page-size=16384 -C link-arg=-Wl,-z,common-page-size=16384"

cargo build --release --target aarch64-linux-android --bin rustyfin
```

### No Linux / macOS

```bash
NDK="$ANDROID_HOME/ndk/27.1.12297006/toolchains/llvm/prebuilt/linux-x86_64/bin"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$NDK/aarch64-linux-android28-clang"
export CC_aarch64_linux_android="$NDK/aarch64-linux-android28-clang"
export AR_aarch64_linux_android="$NDK/llvm-ar"
export RUSTFLAGS="-C link-arg=-Wl,-z,max-page-size=16384 -C link-arg=-Wl,-z,common-page-size=16384"

cargo build --release --target aarch64-linux-android --bin rustyfin
```

### Verificar o alinhamento ELF

```powershell
& "$ndk\llvm-readobj.exe" --program-headers target\aarch64-linux-android\release\rustyfin | Select-String -Pattern "Type:|Alignment:" -Context 0,1
```

Todos os blocos `PT_LOAD` devem mostrar `Alignment: 16384`.

Copie o binário para o projeto Android:

```powershell
Copy-Item target\aarch64-linux-android\release\rustyfin packaging\android\app\src\main\jniLibs\arm64-v8a\librustyfin.so -Force
```

---

**Dados nas atualizações (0.53.0+):** fotos de perfil e legendas baixadas passam do cache antigo para `files/data/userdata` no armazenamento privado do app. A primeira inicialização copia os arquivos referenciados sem apagar os originais. Atualize o APK por cima; não limpe os dados do app nem apague o cache antigo antes de verificar a migração.

## 4. (Opcional) Embutir `ffmpeg` e `ffprobe` para miniaturas, análise e remux

Sem `ffmpeg`/`ffprobe`, o Rustyfin funciona em **Direct Play**, mas os vídeos ficam como *"Não analisado"* e clientes como o Moonfin não recebem `ImageTags` / `BackdropImageTags`. Para habilitar análise completa, miniaturas (`/Items/{id}/Images/Primary`) e remux/transcode:

1. **Use binários compilados para Android Bionic (NDK)**, nunca binários Linux estáticos (`musl`/`glibc`), pois o filtro `seccomp-bpf` de apps Android mata binários Linux estáticos com **`SIGSYS` (código de saída `159`)**.
2. **Garanta alinhamento de 16 KB** nos segmentos `PT_LOAD` (ex.: `ffmpeg-9.0/bin/ffmpeg` e `ffmpeg-9.0/bin/ffprobe` do repositório `hzw1199/Android-FFmpeg-Prebuilt`, que possuem `Alignment: 16384` e usam apenas bibliotecas do sistema Android).
3. **Se o binário escolhido depender de `libc++_shared.so`**, copie a `libc++_shared.so` do NDK para `jniLibs/arm64-v8a/` e defina `LD_LIBRARY_PATH` apontando para `nativeLibraryDir`.
4. Copie os executáveis como `packaging/android/app/src/main/jniLibs/arm64-v8a/libffmpeg.so` e `libffprobe.so`. O `RustyfinService` detecta ambos automaticamente e exporta `RUSTYFIN_FFMPEG` e `RUSTYFIN_FFPROBE`.

> **Nota sobre TMDB**: a partir da versão `0.36.1`, o Rustyfin usa `reqwest` com `rustls` + `webpki-roots` embutidos, então a busca de metadados e capas do TMDB funciona nativamente no Android sem depender de `curl`.

> **Nota sobre miniaturas**: em vídeos muito curtos (menores que ~5 segundos), o seek padrão de `5.0s` quando a duração ainda não está indexada pode ultrapassar o fim do vídeo e retornar 404 para aquela miniatura específica.

---

## 5. Compilar o APK e instalar via ADB

Ajuste `sdk.dir` em `packaging/android/local.properties` se necessário e gere o APK:

```powershell
Set-Location packaging\android
gradle assembleDebug --no-daemon
```

Instale no smartphone, conceda acesso total aos arquivos e abra o app:

```powershell
adb install -r app\build\outputs\apk\debug\app-debug.apk
adb shell appops set com.rustyfin.server MANAGE_EXTERNAL_STORAGE allow
adb shell am start -n com.rustyfin.server/.MainActivity
```

O servidor iniciará automaticamente na porta **`8097`** com as variáveis recomendadas para smartphone:

- `RUSTYFIN_TRICKPLAY=0` por padrão (evita gerar centenas de miniaturas de seek em background). Desde a v0.60.0, com o servidor parado, em **Configurações → Bateria e desempenho → Ativar miniaturas ao avançar** é possível optar por 160 px a cada 30 s e orçamento de 64 MiB para novas gerações. A opção é persistida e vale no próximo início. Mesmo nesse modo a geração pode consumir CPU/bateria e aquecer o aparelho; mantenha desativada se a prioridade for autonomia. As folhas existentes são preservadas ao desativar. Ainda é necessária validação física do consumo e da prévia no cliente.
- `RUSTYFIN_MAX_TRANSCODES=1` (limita transcodificações simultâneas na CPU)
- `RUSTYFIN_MEDIA_DIRS=/sdcard/Movies,/sdcard/Download` (editável pelo picker visual no app)

> **Atualizações:** o APK das releases é assinado sempre com a mesma chave a partir da 0.37.1. Quem tem uma versão
> anterior instalada precisa desinstalar o app uma vez antes de instalar a 0.37.1 (as versões antigas saíam com uma
> chave diferente a cada release, e o Android recusa atualizar). Desinstalar apaga o banco do app (bibliotecas,
> usuários e progresso); as pastas de mídia não são tocadas.

Na tela do app (interface Material Design 3 com 5 abas):

- **Início:** controle de iniciar/parar, endereço atualizado automaticamente ao trocar de Wi-Fi/Ethernet (toque para copiar ou use **Compartilhar**), **QR Code** para conectar outros aparelhos, resumo do acervo (filmes, séries, episódios, usuários) e leitura de bateria, temperatura e encoder. A partir da 0.55.0, exibe também RSS/CPU do processo Rustyfin, espaço livre, cache recriável e contagens de reprodução/HLS/eventos; valores indisponíveis aparecem como “—”. O histórico por categoria fica em Diagnóstico do painel web.
- **Bibliotecas:** todas as do `/admin`, com botão **Varrer agora**, criação de **Nova biblioteca** e gestão de múltiplas pastas (**Adicionar**, **Substituir** com confirmação e **Remover**), renomear e excluir bibliotecas (sem apagar a mídia, com confirmação).
- **Acervo:** consulta paginada (20 títulos), pesquisa por título, série ou caminho, filtro por biblioteca e pendências (metadados, capa, legenda, assinatura e análise), agrupamento de episódios por série e detalhes técnicos. Mostra capa e imagem de fundo já cadastradas (quando disponíveis); toque na miniatura para ampliar em tela cheia e feche pelo X ou pelo botão Voltar. Não carrega vídeos nem busca imagens de provedores externos.
- **Sessões:** dispositivos conectados, resumo de transcodificações e opção para **Encerrar** individualmente ou todas as sessões.
- **Configurações:** perfis de bateria e desempenho (**Econômico**, **Equilibrado** e **Desempenho**), seletor experimental de encoder (**Software `libx264`** ou **MediaCodec HW** com fallback automático para `libx264`), **Jellyfin Web** opcional (`RUSTYFIN_WEB_DIR`), versão de compatibilidade da API Jellyfin (`RUSTYFIN_JELLYFIN_VERSION`), edição direta de nome do servidor, intervalo de varredura e limite de transcodificações; configuração nativa de TMDB (chave e idioma) e OpenSubtitles (chave, usuário e senha), com remoção confirmada; gerenciamento nativo de usuários (criar, renomear, senha, permissões, desativar/excluir) e Quick Connect; **Testar conectividade e clientes** (API local, LAN, UDP `7359`, clientes Jellyfin, encoder de vídeo e `/web/`) com cópia de relatório; e **Logs do servidor** rotacionados em disco (até 512 KB) com **Copiar últimas 100 linhas**. A rolagem do cartão é independente da tela: arraste dentro do log, inclusive nas bordas. O acompanhamento automático só é feito perto do fim e pausa durante o arrasto ou seleção de texto.

---

## 6. Teste rápido via ADB (sem APK)

Se quiser apenas testar o binário puro direto no aparelho conectado via USB (sem Foreground Service):

```powershell
adb shell mkdir -p /data/local/tmp/rustyfin-app/data
adb push target\aarch64-linux-android\release\rustyfin /data/local/tmp/rustyfin-app/rustyfin
adb shell "chmod +x /data/local/tmp/rustyfin-app/rustyfin"
adb shell "cd /data/local/tmp/rustyfin-app && RUSTYFIN_DATA_DIR=/data/local/tmp/rustyfin-app/data RUSTYFIN_MEDIA_DIRS=/sdcard/Movies,/sdcard/Download RUSTYFIN_TRICKPLAY=0 ./rustyfin"
```


### Validação de reprodução com a tela apagada

Em um aparelho físico (preferencialmente um com Android 14+ e um com Android 10–13):

1. Instale o APK, conceda o acesso aos arquivos e a isenção de bateria; confirme o estado em Configurações. Negue/revogue a isenção em outro teste e confirme que o botão permite solicitar novamente sem repetir o pedido automaticamente.
2. Com o perfil Equilibrado, reproduza por Direct Play e por HLS durante pelo menos 60 minutos com a tela do servidor apagada. Registre eventuais falhas e os logs HTTP; teste também formar uma nova sessão após 30 minutos ocioso.
3. Repita em Econômico e Desempenho. Em Econômico, a reserva de Wi-Fi pode ser liberada quando não houver sessões recentes, mas a reserva da CPU deve permanecer enquanto o servidor estiver rodando.
4. Pare o servidor durante uma avaliação de energia ou reinicie várias vezes. Verifique com `adb shell dumpsys power` e `adb shell dumpsys wifi` que os locks Rustyfin não ficam mantidos após a parada e que voltam a ser solicitados ao iniciar.
5. Teste a proteção térmica em condição controlada, sem aquecer fisicamente o aparelho de propósito: todos os WifiLocks de desempenho devem ser liberados, e os limites térmicos do servidor aplicados. Não confunda a isenção de bateria com uma garantia de Wi-Fi de alto desempenho no Android 14+.

Testes unitários dos perfis: em `packaging/android`, execute `./gradlew :app:testDebugUnitTest` (ou `gradle :app:testDebugUnitTest` se estiver usando Gradle instalado).


### Validação do watchdog

Os testes unitários da política estão em `PoliticaRecuperacaoTest.kt` e podem ser executados com `gradle -p packaging/android :app:testDebugUnitTest`. Eles cobrem falhas consecutivas, backoff, orçamento, estabilização e partida manual.

Em um dispositivo de teste com o APK instalado:

1. Encerre apenas o processo Rust nativo com uma ferramenta de depuração, sem parar o serviço Android. Confirme o estado RECUPERANDO, tentativa em 5 s, retorno a ATIVO e nova reprodução.
2. Simule a API local sem resposta (mantendo o processo vivo) e confirme que uma ou duas falhas consecutivas não causam reinício; a terceira deve iniciar recuperação. Simule também uma partida cuja API nunca responde: o timeout deve impedir INICIANDO indefinido.
3. Durante o backoff, pressione **Parar servidor** pela interface ou notificação e aguarde mais de 20 s. Não deve haver nova tentativa; reabrir/recriar a tela também não deve iniciar o servidor. O usuário pode iniciá-lo novamente pelo botão.
4. Introduza falhas repetidas antes de 5 min de estabilidade: a quarta falha deve esgotar o orçamento e deixar o serviço parado. Confirme que não há dois processos servindo simultaneamente.
5. Desconecte e reconecte o Wi-Fi mantendo a API local saudável. Não deve haver reinício nativo. Repita a reprodução com a tela apagada para validar junto à política de energia.

O watchdog recupera disponibilidade para novas requisições; não garante retomar automaticamente uma reprodução interrompida. O Android ainda pode encerrar todo o aplicativo, e as restrições de Wi-Fi com a tela apagada continuam aplicáveis.

### Administração nativa: verificação no aparelho

1. Em Configurações → Usuários, crie um usuário comum de teste, renomeie e defina uma senha. Verifique o login por um cliente.
2. Em Gerenciar → Permissões, restrinja o acesso a uma biblioteca, desative e reative a conta. Confira no cliente e no painel web. O servidor deve recusar desativar, excluir ou rebaixar o último administrador.
3. No cliente/TV, inicie Quick Connect; digite o código de seis dígitos no app, selecione o usuário e autorize. Confira também um código vencido.
4. Crie uma biblioteca de teste, adicione uma pasta, renomeie e exclua a biblioteca. Confirme que os arquivos de mídia não foram alterados. Para testar conflitos, abra a mesma administração no painel web e edite a biblioteca ou a política enquanto um diálogo nativo está aberto.
5. Pare o servidor: as operações nativas devem ficar indisponíveis. O painel web permanece como alternativa para avatar, preferências de reprodução e demais recursos avançados.

As operações usam a mesma API autenticada em `127.0.0.1`, sem proxy, novas permissões ou WebView. Senhas não são exibidas nem persistidas pelo formulário.


### Metadados e acervo: verificação no aparelho

- Em Configurações → Bateria e desempenho não há mudança de política de energia. Em Metadados, configure TMDB e OpenSubtitles. A chave e senha atuais nunca são preenchidas nos campos; deixe-os vazios para preservar os valores salvos. Alterar o usuário para vazio remove o usuário. As ações de remoção limpam explicitamente a chave do TMDB ou as três credenciais do OpenSubtitles, após confirmação. O servidor solicita uma varredura quando a configuração muda. Verifique a configuração no painel web. Os indicadores mostram se existe uma chave configurada, não se o serviço remoto aceitou a credencial.
- A verificação de concorrência compara os campos públicos e as máscaras devolvidas pela API; não detecta toda mudança de um segredo que continua configurado. O app envia apenas os campos editados, sem regravar configurações do servidor não relacionadas.
- Na aba Acervo, pesquise por título/série/caminho, selecione uma biblioteca e um filtro de pendência e avance/volte páginas. O resumo é do acervo completo; o total de resultados corresponde aos filtros. Abra Detalhes para ver caminho, codecs, resolução, duração e tamanho. Os episódios são agrupados por série dentro de cada página. A lista não é um player.
- Confira títulos com capa, fundo, ambos ou nenhum; toque em cada imagem e feche pelo X e pelo Voltar. A ampliação preserva as proporções. Arquivos ausentes ou inválidos mostram indisponibilidade. O app usa uma fila sequencial de miniaturas e outra de ampliação, aceita até 12 MiB por arquivo temporário e decodifica imagens reduzidas (256 px na lista, 1600 px na ampliação); não inicia FFmpeg para essas imagens.
- Saia da aba durante uma consulta e volte; resultados antigos devem ser descartados. Desligue o servidor com a aba aberta e confirme que a consulta fica indisponível. O acervo não é consultado de cinco em cinco segundos e mantém no máximo uma página de resultados.
