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
   - Gerencia `PowerManager.PARTIAL_WAKE_LOCK` (sempre com timeout de segurança de 15 min) e `WifiManager.WIFI_MODE_FULL_LOW_LATENCY` sob demanda conforme o perfil de energia (**Econômico**, **Equilibrado** ou **Desempenho**), além de `WifiManager.MulticastLock` (`CHANGE_WIFI_MULTICAST_STATE`) contínuo para receber broadcasts UDP `7359` de descoberta automática na rede local, liberando os bloqueios de energia quando o servidor está ocioso e ativando pausa térmica automática em caso de superaquecimento (`>= 45 °C` ou `THERMAL_STATUS_SEVERE`).
   - Gera e persiste um `RUSTYFIN_SERVER_ID` único por aparelho (e `RUSTYFIN_SERVER_NAME = "Rustyfin Mobile"`) para não conflitar com outros servidores Rustyfin na mesma rede.
   - Controla explicitamente os estados (`PARADO`, `INICIANDO`, `ATIVO`, `PARANDO`): só marca como **ATIVO** após resposta HTTP 200 em `/System/Ping` e permite parar/cancelar com segurança durante a inicialização.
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

- `RUSTYFIN_TRICKPLAY=0` (evita gerar centenas de miniaturas de seek em background)
- `RUSTYFIN_MAX_TRANSCODES=1` (limita transcodificações simultâneas na CPU)
- `RUSTYFIN_MEDIA_DIRS=/sdcard/Movies,/sdcard/Download` (editável pelo picker visual no app)

> **Atualizações:** o APK das releases é assinado sempre com a mesma chave a partir da 0.37.1. Quem tem uma versão
> anterior instalada precisa desinstalar o app uma vez antes de instalar a 0.37.1 (as versões antigas saíam com uma
> chave diferente a cada release, e o Android recusa atualizar). Desinstalar apaga o banco do app (bibliotecas,
> usuários e progresso); as pastas de mídia não são tocadas.

Na tela do app (interface Material Design 3 com 4 abas):

- **Início:** controle de iniciar/parar, endereço atualizado automaticamente ao trocar de Wi-Fi/Ethernet (toque para copiar ou use **Compartilhar**), **QR Code** para conectar outros aparelhos, resumo do acervo (filmes, séries, episódios, usuários) e leitura de bateria, temperatura e encoder.
- **Bibliotecas:** todas as do `/admin`, com botão **Varrer agora**, criação de **Nova biblioteca** e gestão de múltiplas pastas (**Adicionar**, **Substituir** com confirmação e **Remover**).
- **Sessões:** dispositivos conectados, resumo de transcodificações e opção para **Encerrar** individualmente ou todas as sessões.
- **Configurações:** perfis de bateria e desempenho (**Econômico**, **Equilibrado** e **Desempenho**), seletor experimental de encoder (**Software `libx264`** ou **MediaCodec HW** com fallback automático para `libx264`), **Jellyfin Web** opcional (`RUSTYFIN_WEB_DIR`), versão de compatibilidade da API Jellyfin (`RUSTYFIN_JELLYFIN_VERSION`), edição direta de nome do servidor, intervalo de varredura e limite de transcodificações; status de TMDB e OpenSubtitles; lista de usuários; **Testar conectividade e clientes** (API local, LAN, UDP `7359`, clientes Jellyfin, encoder de vídeo e `/web/`) com cópia de relatório; e **Logs do servidor** rotacionados em disco (até 512 KB) com **Copiar últimas 100 linhas**.

---

## 6. Teste rápido via ADB (sem APK)

Se quiser apenas testar o binário puro direto no aparelho conectado via USB (sem Foreground Service):

```powershell
adb shell mkdir -p /data/local/tmp/rustyfin-app/data
adb push target\aarch64-linux-android\release\rustyfin /data/local/tmp/rustyfin-app/rustyfin
adb shell "chmod +x /data/local/tmp/rustyfin-app/rustyfin"
adb shell "cd /data/local/tmp/rustyfin-app && RUSTYFIN_DATA_DIR=/data/local/tmp/rustyfin-app/data RUSTYFIN_MEDIA_DIRS=/sdcard/Movies,/sdcard/Download RUSTYFIN_TRICKPLAY=0 ./rustyfin"
```
