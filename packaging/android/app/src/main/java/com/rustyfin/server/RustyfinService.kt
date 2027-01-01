package com.rustyfin.server

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.net.wifi.WifiManager
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.PowerManager
import android.os.SystemClock
import androidx.core.app.NotificationCompat
import org.json.JSONObject
import java.io.BufferedReader
import java.io.File
import java.io.InputStreamReader
import java.net.HttpURLConnection
import java.net.Inet4Address
import java.net.NetworkInterface
import java.net.Proxy
import java.net.URL
import java.util.concurrent.TimeUnit

class RustyfinService : Service() {

    enum class Estado { PARADO, INICIANDO, ATIVO, RECUPERANDO, PARANDO }

    private val cicloLock = Any()
    private val avaliacaoEnergiaLock = Any()
    private val principal = Handler(Looper.getMainLooper())
    private var process: Process? = null
    private var geracao: Long = 0L
    private val politicaRecuperacao = PoliticaRecuperacao()
    private var recuperacaoPendente: Runnable? = null
    private var wakeLock: PowerManager.WakeLock? = null
    private val wifiLocks = mutableMapOf<Int, WifiManager.WifiLock>()
    private var multicastLock: WifiManager.MulticastLock? = null
    private var ambiente: AmbienteServidor? = null

    private val monitorEnergia = object : Runnable {
        override fun run() {
            synchronized(cicloLock) {
                if (estado != Estado.ATIVO) return
                val atual = geracao
                Thread { avaliarEnergiaELocks(atual) }.start()
                principal.postDelayed(this, INTERVALO_ENERGIA_MS)
            }
        }
    }

    private val monitorSaude = object : Runnable {
        override fun run() {
            synchronized(cicloLock) {
                if (estado != Estado.ATIVO) return
                val atual = geracao
                val proc = process
                Thread { verificarSaude(atual, proc) }.start()
            }
        }
    }

    companion object {
        const val ACTION_START = "com.rustyfin.server.START"
        const val ACTION_STOP = "com.rustyfin.server.STOP"
        const val ACTION_RESTART = "com.rustyfin.server.RESTART"
        const val ACTION_APLICAR_MODO = "com.rustyfin.server.APLICAR_MODO"
        const val EXTRA_MODO = "modo_energia"
        const val CHANNEL_ID = "rustyfin_server_channel"
        const val NOTIFICATION_ID = 8097
        const val PORTA = 8097
        const val PREFS_NAME = "rustyfin_prefs"
        const val KEY_MEDIA_DIRS = "media_dirs"
        private const val KEY_SERVIDOR_DESEJADO = "servidor_desejado"
        const val KEY_SERVER_ID = "server_id"
        const val KEY_MODO_ENERGIA = "modo_energia"
        const val KEY_WEB_DIR = "web_dir"
        const val KEY_JELLYFIN_VERSION = "jellyfin_version"
        const val KEY_VIDEO_ENCODER = "video_encoder"
        private const val KEY_TRICKPLAY_ECONOMICO = "trickplay_economico"
        const val DEFAULT_MEDIA_DIRS = "/sdcard/Movies,/sdcard/Download"
        private const val INTERVALO_ENERGIA_MS = 30_000L
        private const val INTERVALO_SAUDE_MS = 30_000L
        private const val TIMEOUT_INICIALIZACAO_MS = 60_000L
        private const val PING_TIMEOUT_MS = 2_000
        // Timeout de segurança recomendado pelo Android para nunca vazar WakeLock indefinidamente.
        private const val WAKELOCK_TIMEOUT_MS = 15 * 60 * 1000L

        @Volatile
        var estado: Estado = Estado.PARADO
            private set

        val isRunning: Boolean
            get() = estado == Estado.ATIVO

        @Volatile
        var currentIp: String = "127.0.0.1"
            private set

        @Volatile
        var currentUrl: String = "http://127.0.0.1:$PORTA"
            private set

        @Volatile
        var nivelBateria: Int = -1
            private set

        @Volatile
        var temperatura: Float? = null
            private set

        @Volatile
        var carregando: Boolean = false
            private set

        @Volatile
        var superaquecido: Boolean = false
            private set

        @Volatile
        var modoEnergia: ModoEnergia = ModoEnergia.EQUILIBRADO
            private set

        @Volatile
        var pausaTermicaAtiva: Boolean = false
            private set

        @Volatile
        var cpuLockAtivo: Boolean = false
            private set

        @Volatile
        var wifiLockAtivo: Boolean = false
            private set

        fun textoLocks(contexto: Context): String = contexto.getString(
            R.string.locks_status,
            contexto.getString(if (cpuLockAtivo) R.string.lock_requested else R.string.lock_released),
            contexto.getString(if (wifiLockAtivo) R.string.lock_requested else R.string.lock_released)
        )

        @Volatile
        var sessoesRecentes: Int = 0
            private set

        var onStateChanged: (() -> Unit)? = null

        fun getLogs(): String = RegistroServidor.ler()

        fun deveIniciarAutomaticamente(contexto: Context): Boolean =
            contexto.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
                .getBoolean(KEY_SERVIDOR_DESEJADO, true)

        fun lerModoSalvo(contexto: Context): ModoEnergia {
            val prefs = contexto.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
            return ModoEnergia.deId(prefs.getString(KEY_MODO_ENERGIA, ModoEnergia.EQUILIBRADO.id))
        }

        fun salvarModo(contexto: Context, modo: ModoEnergia) {
            modoEnergia = modo
            contexto.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
                .edit()
                .putString(KEY_MODO_ENERGIA, modo.id)
                .apply()
        }

        fun lerWebDir(contexto: Context): String =
            contexto.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
                .getString(KEY_WEB_DIR, "")?.trim().orEmpty()

        fun salvarWebDir(contexto: Context, caminho: String) {
            contexto.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
                .edit()
                .putString(KEY_WEB_DIR, caminho.trim())
                .apply()
        }

        fun temJellyfinWeb(contexto: Context): Boolean {
            val dir = lerWebDir(contexto)
            return dir.isNotEmpty() && File(dir, "index.html").isFile
        }

        fun lerVersaoJellyfin(contexto: Context): String =
            contexto.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
                .getString(KEY_JELLYFIN_VERSION, "")?.trim().orEmpty()

        fun salvarVersaoJellyfin(contexto: Context, versao: String) {
            contexto.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
                .edit()
                .putString(KEY_JELLYFIN_VERSION, versao.trim())
                .apply()
        }

        fun lerVideoEncoder(contexto: Context): String =
            contexto.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
                .getString(KEY_VIDEO_ENCODER, "libx264")
                ?.trim()
                ?.ifEmpty { "libx264" } ?: "libx264"

        fun salvarVideoEncoder(contexto: Context, encoder: String) {
            contexto.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
                .edit()
                .putString(KEY_VIDEO_ENCODER, encoder.trim().ifEmpty { "libx264" })
                .apply()
        }

        fun lerTrickplayEconomico(contexto: Context): Boolean =
            contexto.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
                .getBoolean(KEY_TRICKPLAY_ECONOMICO, false)

        fun salvarTrickplayEconomico(contexto: Context, ativo: Boolean) {
            contexto.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
                .edit()
                .putBoolean(KEY_TRICKPLAY_ECONOMICO, ativo)
                .apply()
        }

        fun detectLanIp(): String {
            return try {
                NetworkInterface.getNetworkInterfaces()?.toList()
                    ?.filter { it.isUp && !it.isLoopback }
                    ?.flatMap { it.inetAddresses.toList() }
                    ?.firstOrNull {
                        it is Inet4Address && !it.isLoopbackAddress && !it.isLinkLocalAddress
                    }
                    ?.hostAddress ?: "127.0.0.1"
            } catch (_: Exception) {
                "127.0.0.1"
            }
        }
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        createNotificationChannel()
        modoEnergia = lerModoSalvo(this)
        val ipInicial = detectLanIp()
        currentIp = ipInicial
        currentUrl = "http://$ipInicial:$PORTA"
        ambiente = AmbienteServidor(
            contexto = this,
            endereco = ::aoMudarIp,
            energia = { nivel, temp, plugado, quente ->
                nivelBateria = nivel
                temperatura = temp
                carregando = plugado
                val mudouQuente = superaquecido != quente
                superaquecido = quente
                if (mudouQuente) {
                    synchronized(cicloLock) {
                        if ((estado == Estado.INICIANDO || estado == Estado.RECUPERANDO) && quente) atualizarWifiLocks(false)
                    }
                    geracaoEmExecucao()?.let { atual -> Thread { avaliarEnergiaELocks(atual) }.start() }
                }
                notificarEstado()
            }
        ).also { it.iniciar() }
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        when (intent?.action) {
            ACTION_STOP -> {
                salvarServidorDesejado(false)
                pararServidor(encerrarServico = true)
                return START_NOT_STICKY
            }
            ACTION_START -> salvarServidorDesejado(true)
            ACTION_APLICAR_MODO -> {
                val novo = ModoEnergia.deId(intent.getStringExtra(EXTRA_MODO))
                salvarModo(this, novo)
                geracaoEmExecucao()?.let { atual ->
                    Thread {
                        if (!geracaoAtiva(atual)) return@Thread
                        aplicarConfiguracaoNoServidor(novo, forcarTermico = superaquecido)
                        avaliarEnergiaELocks(atual)
                    }.start()
                }
                notificarEstado()
                return if (estado == Estado.PARADO) START_NOT_STICKY else START_STICKY
            }
            ACTION_RESTART -> {
                if (!deveIniciarAutomaticamente(this)) {
                    if (estado == Estado.PARADO) stopSelf(startId)
                    return START_NOT_STICKY
                }
                val geracaoEsperada = synchronized(cicloLock) {
                    if (estado == Estado.PARANDO) return START_STICKY
                    geracao
                }
                val ip = currentIp.ifBlank { detectLanIp() }
                currentUrl = "http://$ip:$PORTA"
                startForegroundCompat(buildNotification(getString(R.string.starting_server)))
                Thread {
                    pararSincrono(geracaoEsperada)?.let { iniciarServidor(ip, geracaoEsperada = it) }
                }.start()
                return START_STICKY
            }
        }

        if (!deveIniciarAutomaticamente(this)) {
            if (estado == Estado.PARADO) stopSelf(startId)
            return START_NOT_STICKY
        }
        val deveIniciar = synchronized(cicloLock) {
            estado == Estado.PARADO
        }
        if (deveIniciar) {
            val ip = currentIp.ifBlank { detectLanIp() }
            currentUrl = "http://$ip:$PORTA"
            startForegroundCompat(buildNotification(getString(R.string.starting_server)))
            iniciarServidor(ip)
        }
        return START_STICKY
    }

    private fun salvarServidorDesejado(desejado: Boolean) {
        getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE).edit()
            .putBoolean(KEY_SERVIDOR_DESEJADO, desejado).apply()
    }

    private fun aoMudarIp(novoIp: String) {
        val ipEfetivo = novoIp.ifBlank { detectLanIp() }
        val novaUrl = "http://$ipEfetivo:$PORTA"
        if (novaUrl == currentUrl && ipEfetivo == currentIp) return
        currentIp = ipEfetivo
        currentUrl = novaUrl
        registrarLog(getString(R.string.log_ip_changed, novaUrl))
        if (estado == Estado.ATIVO) {
            atualizarNotificacao(textoNotificacaoAtiva())
        }
        notificarEstado()
    }

    private fun textoNotificacaoAtiva(): String = if (pausaTermicaAtiva) {
        "${getString(R.string.running_at, currentUrl)} • ${getString(R.string.thermal_paused)}"
    } else {
        getString(R.string.running_at, currentUrl)
    }

    private fun registrarLog(mensagem: String) {
        RegistroServidor.gravar(filesDir, mensagem)
    }

    private fun notificarEstado() {
        principal.post { onStateChanged?.invoke() }
    }

    private fun atualizarNotificacao(texto: String) {
        val nm = getSystemService(NotificationManager::class.java)
        nm.notify(NOTIFICATION_ID, buildNotification(texto))
    }

    private fun startForegroundCompat(notification: Notification) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            startForeground(
                NOTIFICATION_ID,
                notification,
                ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK
            )
        } else {
            startForeground(NOTIFICATION_ID, notification)
        }
    }

    private fun iniciarServidor(ip: String, geracaoEsperada: Long? = null, recuperacao: Boolean = false) {
        val minhaGeracao: Long
        synchronized(cicloLock) {
            val estadoEsperado = if (recuperacao) Estado.RECUPERANDO else Estado.PARADO
            if (estado != estadoEsperado || (geracaoEsperada != null && geracao != geracaoEsperada)) return
            // Nunca inicie um segundo executável sobre um processo que não conseguimos encerrar.
            if (process?.isAlive == true) {
                registrarLog(getString(R.string.log_recovery_termination_failed))
                finalizarGeracao(geracao, encerrarServico = true)
                return
            }
            process = null
            recuperacaoPendente = null
            if (!recuperacao) politicaRecuperacao.reiniciar()
            geracao++
            minhaGeracao = geracao
            estado = Estado.INICIANDO
            if (recuperacao) atualizarNotificacao(getString(R.string.starting_server))
            // Aquisição e mudança de estado são atômicas em relação a stop/restart.
            renovarCpuLock()
            atualizarWifiLocks(!superaquecido)
            acquireMulticastLock()
        }
        notificarEstado()

        val binary = File(applicationInfo.nativeLibraryDir, "librustyfin.so")
        if (!binary.exists()) {
            registrarLog(getString(R.string.log_binary_missing, binary.absolutePath))
            finalizarGeracao(minhaGeracao, encerrarServico = true)
            return
        }

        Thread {
            var motivo = getString(R.string.log_recovery_process_lost)
            try {
                if (!geracaoAtiva(minhaGeracao)) return@Thread
                val dataDir = File(filesDir, "data").apply { mkdirs() }
                val prefs = getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
                val mediaDirs = prefs.getString(KEY_MEDIA_DIRS, DEFAULT_MEDIA_DIRS) ?: DEFAULT_MEDIA_DIRS
                val serverId = prefs.getString(KEY_SERVER_ID, null) ?: java.util.UUID.randomUUID().toString()
                    .replace("-", "")
                    .also { prefs.edit().putString(KEY_SERVER_ID, it).apply() }
                val modo = modoEnergia

                val ffmpegBin = File(applicationInfo.nativeLibraryDir, "libffmpeg.so")
                var ffmpegTest = "missing"
                if (ffmpegBin.exists() && recuperacao) {
                    ffmpegTest = "libx264=not-repeated"
                } else if (ffmpegBin.exists()) {
                    ffmpegTest = try {
                        // -version pode funcionar mesmo sem o encoder de fallback.
                        val tpb = ProcessBuilder(
                            ffmpegBin.absolutePath, "-nostdin", "-hide_banner", "-loglevel", "error",
                            "-f", "lavfi", "-i", "color=size=64x64:rate=1",
                            "-frames:v", "1", "-c:v", "libx264", "-threads", "1",
                            "-pix_fmt", "yuv420p", "-f", "null", "-"
                        ).redirectErrorStream(true)
                        tpb.environment()["LD_LIBRARY_PATH"] = applicationInfo.nativeLibraryDir
                        val tp = tpb.start()
                        try {
                            if (!tp.waitFor(10, TimeUnit.SECONDS)) {
                                "libx264=timeout"
                            } else {
                                val ec = tp.exitValue()
                                val detalhe = tp.inputStream.bufferedReader().use { it.readLine() ?: "" }
                                if (ec == 0) "libx264=ok" else "libx264=exit=$ec ($detalhe)"
                            }
                        } finally {
                            if (tp.isAlive) tp.destroyForcibly()
                            tp.inputStream.close()
                        }
                    } catch (e: Exception) {
                        "err=${e.message}"
                    }
                }

                if (!geracaoAtiva(minhaGeracao)) return@Thread

                registrarLog(
                    getString(R.string.log_starting, currentUrl, ffmpegBin.absolutePath, ffmpegTest)
                )
                val pb = ProcessBuilder(binary.absolutePath)
                pb.directory(filesDir)
                pb.redirectErrorStream(true)
                val env = pb.environment()
                env["RUSTYFIN_DATA_DIR"] = dataDir.absolutePath
                env["RUSTYFIN_MEDIA_DIRS"] = mediaDirs
                env["RUSTYFIN_HOST"] = "0.0.0.0"
                env["RUSTYFIN_PORT"] = PORTA.toString()
                env["RUSTYFIN_SERVER_ID"] = serverId
                env["RUSTYFIN_SERVER_NAME"] = "Rustyfin Mobile"
                env.putAll(PoliticaTrickplay.variaveis(lerTrickplayEconomico(this)))
                env["RUSTYFIN_MAX_TRANSCODES"] = modo.maxTranscodes.toString()
                env["RUSTYFIN_SCAN_INTERVAL_SECS"] = modo.scanIntervalSecs.toString()
                env["RUSTYFIN_VIDEO_ENCODER"] = lerVideoEncoder(this)
                env["RUSTYFIN_PUBLIC_URL"] = "http://$ip:$PORTA"
                val senhaPainel = SegredoPainel.obter(this)
                PainelLocal.senha = senhaPainel
                env["RUSTYFIN_ADMIN_PASSWORD"] = senhaPainel
                val webDir = lerWebDir(this)
                if (webDir.isNotEmpty() && File(webDir, "index.html").isFile) {
                    env["RUSTYFIN_WEB_DIR"] = webDir
                }
                val versaoJellyfin = lerVersaoJellyfin(this)
                if (versaoJellyfin.isNotEmpty()) {
                    env["RUSTYFIN_JELLYFIN_VERSION"] = versaoJellyfin
                }
                env["LD_LIBRARY_PATH"] = applicationInfo.nativeLibraryDir
                if (ffmpegBin.exists()) {
                    env["RUSTYFIN_FFMPEG"] = ffmpegBin.absolutePath
                }
                val ffprobeBin = File(applicationInfo.nativeLibraryDir, "libffprobe.so")
                if (ffprobeBin.exists()) {
                    env["RUSTYFIN_FFPROBE"] = ffprobeBin.absolutePath
                }

                val iniciado = synchronized(cicloLock) {
                    // O lançamento e o registro do processo são atômicos em relação ao stop.
                    if (geracao != minhaGeracao || estado != Estado.INICIANDO) return@Thread
                    pb.start().also { process = it }
                }

                // A leitura do stdout não pode atrasar a detecção do encerramento do processo.
                Thread {
                    try {
                        BufferedReader(InputStreamReader(iniciado.inputStream)).use { reader ->
                            var line: String?
                            while (reader.readLine().also { line = it } != null) {
                                if (!geracaoAtiva(minhaGeracao)) break
                                line?.let { registrarLog(it) }
                            }
                        }
                    } catch (_: Exception) {
                        // O pipe fecha normalmente quando o processo é encerrado.
                    }
                }.apply {
                    name = "Rustyfin-stdout-$minhaGeracao"
                    isDaemon = true
                }.start()

                Thread { aguardarProntidao(iniciado, minhaGeracao) }.start()
                val code = iniciado.waitFor()
                motivo = getString(R.string.log_exited, code)
            } catch (e: Exception) {
                motivo = getString(R.string.log_error, e.message ?: e.toString())
            } finally {
                // O encerramento intencional já invalidou a geração; não deve disparar recuperação.
                solicitarRecuperacao(minhaGeracao, motivo)
            }
        }.start()
    }

    private fun pingLocal(timeoutMs: Int): Boolean = try {
        val conn = (URL("${PainelLocal.LOCAL}/System/Ping").openConnection(Proxy.NO_PROXY) as HttpURLConnection)
        try {
            conn.requestMethod = "GET"
            conn.connectTimeout = timeoutMs
            conn.readTimeout = timeoutMs
            conn.instanceFollowRedirects = false
            conn.responseCode in 200..299
        } finally {
            conn.disconnect()
        }
    } catch (_: Exception) {
        false
    }

    private fun aguardarProntidao(proc: Process, minhaGeracao: Long) {
        val limite = SystemClock.elapsedRealtime() + TIMEOUT_INICIALIZACAO_MS
        while (SystemClock.elapsedRealtime() < limite) {
            if (!geracaoAtiva(minhaGeracao)) return
            if (!proc.isAlive) return // A thread de waitFor já trata a saída.
            if (pingLocal(timeoutMs = 800)) {
                val ativou = synchronized(cicloLock) {
                    if (geracao == minhaGeracao && estado == Estado.INICIANDO && process === proc && proc.isAlive) {
                        estado = Estado.ATIVO
                        if (politicaRecuperacao.tentativasUsadas > 0) {
                            registrarLog(getString(R.string.log_recovery_success, politicaRecuperacao.tentativasUsadas))
                        }
                        politicaRecuperacao.pronto(SystemClock.elapsedRealtime())
                        atualizarNotificacao(textoNotificacaoAtiva())
                        principal.removeCallbacks(monitorSaude)
                        principal.postDelayed(monitorSaude, INTERVALO_SAUDE_MS)
                        principal.removeCallbacks(monitorEnergia)
                        principal.postDelayed(monitorEnergia, INTERVALO_ENERGIA_MS)
                        true
                    } else {
                        false
                    }
                }
                if (ativou) {
                    registrarLog(getString(R.string.log_ready, currentUrl))
                    notificarEstado()
                    if (geracaoAtiva(minhaGeracao)) aplicarConfiguracaoNoServidor(modoEnergia, forcarTermico = superaquecido)
                    avaliarEnergiaELocks(minhaGeracao)
                }
                return
            }
            try {
                Thread.sleep(250)
            } catch (_: InterruptedException) {
                return
            }
        }
        solicitarRecuperacao(minhaGeracao, getString(R.string.log_recovery_start_timeout, TIMEOUT_INICIALIZACAO_MS / 1000L))
    }

    /** Verifica somente loopback: queda de Wi-Fi não é falha do processo Rust. */
    private fun verificarSaude(minhaGeracao: Long, proc: Process?) {
        if (!geracaoAtiva(minhaGeracao)) return
        val respondeu = proc?.isAlive == true && pingLocal(PING_TIMEOUT_MS)
        val motivo = synchronized(cicloLock) {
            if (geracao != minhaGeracao || estado != Estado.ATIVO || process !== proc) return
            if (proc?.isAlive != true) {
                getString(R.string.log_recovery_process_lost)
            } else {
                val recuperar = politicaRecuperacao.registrarPing(respondeu, SystemClock.elapsedRealtime())
                if (!respondeu) registrarLog(getString(
                    R.string.log_recovery_ping_failed,
                    politicaRecuperacao.falhasConsecutivas,
                    PoliticaRecuperacao.MAX_FALHAS_PING
                ))
                if (recuperar) {
                    getString(R.string.log_recovery_unresponsive)
                } else {
                    // Só um ping em andamento por geração; o próximo é agendado ao concluir.
                    principal.postDelayed(monitorSaude, INTERVALO_SAUDE_MS)
                    null
                }
            }
        }
        if (motivo != null) solicitarRecuperacao(minhaGeracao, motivo)
    }

    private fun cancelarMonitores() {
        principal.removeCallbacks(monitorEnergia)
        principal.removeCallbacks(monitorSaude)
        recuperacaoPendente?.let { principal.removeCallbacks(it) }
        recuperacaoPendente = null
    }

    /** O primeiro detector que invalidar a geração ganha; os demais não reiniciam novamente. */
    private fun solicitarRecuperacao(minhaGeracao: Long, motivo: String) {
        val proc: Process?
        val geracaoRecuperacao: Long
        val atraso: Long?
        synchronized(cicloLock) {
            if (geracao != minhaGeracao || (estado != Estado.ATIVO && estado != Estado.INICIANDO)) return
            cancelarMonitores()
            registrarLog(motivo)
            geracao++
            geracaoRecuperacao = geracao
            proc = process
            estado = Estado.RECUPERANDO
            sessoesRecentes = 0
            pausaTermicaAtiva = false
            renovarCpuLock()
            atualizarWifiLocks(modoEnergia.manterWifi(0, superaquecido, bateriaBaixa()))
            atraso = politicaRecuperacao.proximoAtrasoMs()
            if (atraso != null) {
                val mensagem = getString(
                    R.string.log_recovery_scheduled,
                    politicaRecuperacao.tentativasUsadas,
                    PoliticaRecuperacao.MAX_TENTATIVAS,
                    atraso / 1000L
                )
                registrarLog(mensagem)
                atualizarNotificacao(mensagem)
            } else {
                registrarLog(getString(R.string.log_recovery_exhausted))
                atualizarNotificacao(getString(R.string.stopping_server))
            }
        }
        notificarEstado()
        Thread {
            val terminou = proc == null || encerrarProcesso(proc)
            synchronized(cicloLock) {
                // Mantenha process até a confirmação de saída, inclusive durante uma parada manual.
                if (terminou && process === proc) process = null
                if (geracao != geracaoRecuperacao || estado != Estado.RECUPERANDO) return@Thread
                if (!terminou || atraso == null) {
                    if (!terminou) registrarLog(getString(R.string.log_recovery_termination_failed))
                    finalizarGeracao(geracaoRecuperacao, encerrarServico = true)
                    return@Thread
                }
                val tarefa = Runnable {
                    iniciarServidor(currentIp.ifBlank { detectLanIp() }, geracaoRecuperacao, recuperacao = true)
                }
                recuperacaoPendente = tarefa
                principal.postDelayed(tarefa, atraso)
            }
        }.start()
    }

    /** Aplica limites do perfil ativo (ou pausa térmica) diretamente na API local sem reiniciar o servidor. */
    private fun aplicarConfiguracaoNoServidor(modo: ModoEnergia, forcarTermico: Boolean) {
        val scanSecs = if (forcarTermico) 0L else modo.scanIntervalSecs
        val maxTx = if (forcarTermico) 1 else modo.maxTranscodes
        try {
            PainelLocal.salvarConfiguracoes(
                JSONObject()
                    .put("scanIntervalSecs", scanSecs)
                    .put("maxTranscodes", maxTx)
            )
            if (!forcarTermico) {
                registrarLog(getString(R.string.log_mode_applied, modo.id, scanSecs, maxTx))
            }
        } catch (_: Exception) {
            // Se o painel exigir login ou ainda estiver ocupado, tenta novamente no próximo ciclo.
        }
    }

    private fun geracaoEmExecucao(): Long? = synchronized(cicloLock) {
        if (estado == Estado.ATIVO) geracao else null
    }

    private fun bateriaBaixa(): Boolean = !carregando && nivelBateria in 0..19

    /** Renova a CPU antes de chamar a API local e só altera locks da geração atual. */
    private fun avaliarEnergiaELocks(minhaGeracao: Long) {
        synchronized(avaliacaoEnergiaLock) {
            val mudouTermico = synchronized(cicloLock) {
                if (geracao != minhaGeracao || estado != Estado.ATIVO) return
                renovarCpuLock()
                atualizarWifiLocks(modoEnergia.manterWifi(sessoesRecentes, superaquecido, bateriaBaixa()))
                val mudou = pausaTermicaAtiva != superaquecido
                pausaTermicaAtiva = superaquecido
                if (mudou) {
                    registrarLog(getString(if (pausaTermicaAtiva) R.string.log_thermal_pause else R.string.log_thermal_resume))
                    atualizarNotificacao(textoNotificacaoAtiva())
                }
                mudou
            }
            // Não mantenha cicloLock durante chamadas HTTP.
            if (mudouTermico && geracaoAtiva(minhaGeracao)) {
                aplicarConfiguracaoNoServidor(modoEnergia, forcarTermico = superaquecido)
            }

            // 2. Perfil efetivo (Desempenho fora do carregador com bateria < 20% recua para Equilibrado)
            val modoEfetivo = if (
                modoEnergia == ModoEnergia.DESEMPENHO &&
                !carregando &&
                nivelBateria in 0..19
            ) {
                ModoEnergia.EQUILIBRADO
            } else {
                modoEnergia
            }

            // 3. Contagem de sessões ativas recentes
            val agoraSegs = System.currentTimeMillis() / 1000L
            val janela = if (pausaTermicaAtiva) 120L else modoEfetivo.janelaInatividadeSegs
            val recentes = try {
                PainelLocal.sessoes().count { it.lastUsed > 0L && (agoraSegs - it.lastUsed) <= janela }
            } catch (_: Exception) {
                sessoesRecentes
            }
            synchronized(cicloLock) {
                // Um stop/restart pode ter acontecido enquanto a consulta HTTP estava em andamento.
                if (geracao != minhaGeracao || estado != Estado.ATIVO) return
                sessoesRecentes = recentes
                atualizarWifiLocks(modoEnergia.manterWifi(recentes, superaquecido, bateriaBaixa()))
            }
            notificarEstado()
        }
    }

    private fun geracaoAtiva(minhaGeracao: Long): Boolean = synchronized(cicloLock) {
        geracao == minhaGeracao && (estado == Estado.ATIVO || estado == Estado.INICIANDO)
    }

    private fun finalizarGeracao(minhaGeracao: Long, encerrarServico: Boolean) {
        val mudou = synchronized(cicloLock) {
            if (geracao != minhaGeracao) {
                false
            } else {
                geracao++
                estado = Estado.PARADO
                cancelarMonitores()
                limparEnergia()
                if (encerrarServico) {
                    salvarServidorDesejado(false)
                    stopForeground(STOP_FOREGROUND_REMOVE)
                    stopSelf()
                }
                true
            }
        }
        if (mudou) notificarEstado()
    }

    private fun pararSincrono(geracaoEsperada: Long): Long? {
        val proc: Process?
        val geracaoParada: Long
        synchronized(cicloLock) {
            if (estado == Estado.PARANDO || geracao != geracaoEsperada) return null
            cancelarMonitores()
            geracao++
            geracaoParada = geracao
            proc = process
            estado = Estado.PARANDO
        }
        notificarEstado()
        if (proc != null) registrarLog(getString(R.string.log_restarting))
        val terminou = proc == null || encerrarProcesso(proc)
        synchronized(cicloLock) {
            if (terminou && process === proc) process = null
            if (geracao != geracaoParada || estado != Estado.PARANDO) return null
            if (!terminou) {
                registrarLog(getString(R.string.log_recovery_termination_failed))
                finalizarGeracao(geracaoParada, encerrarServico = true)
                return null
            }
            limparEnergia()
            estado = Estado.PARADO
        }
        notificarEstado()
        return geracaoParada
    }

    private fun pararServidor(encerrarServico: Boolean) {
        val proc: Process?
        val tinhaAtividade: Boolean
        val geracaoParada: Long
        synchronized(cicloLock) {
            cancelarMonitores()
            geracao++
            geracaoParada = geracao
            proc = process
            tinhaAtividade = estado != Estado.PARADO
            estado = Estado.PARANDO
        }
        if (tinhaAtividade) {
            registrarLog(getString(R.string.log_stopping))
            atualizarNotificacao(getString(R.string.stopping_server))
            notificarEstado()
        }
        Thread {
            val terminou = proc == null || encerrarProcesso(proc)
            synchronized(cicloLock) {
                if (terminou && process === proc) process = null
                if (geracao != geracaoParada || estado != Estado.PARANDO) return@Thread
                if (!terminou) registrarLog(getString(R.string.log_recovery_termination_failed))
                finalizarGeracao(geracaoParada, encerrarServico)
            }
        }.start()
    }

    /** Confirma a morte do processo antes de permitir outra tentativa de inicialização. */
    private fun encerrarProcesso(proc: Process): Boolean {
        if (!proc.isAlive) return true
        try {
            proc.destroy()
            if (proc.waitFor(2, TimeUnit.SECONDS)) return true
        } catch (_: Exception) {}
        try {
            proc.destroyForcibly()
            if (proc.waitFor(2, TimeUnit.SECONDS)) return true
        } catch (_: Exception) {}
        return !proc.isAlive
    }

    // Chamadas abaixo devem ocorrer exclusivamente sob cicloLock.
    private fun renovarCpuLock() {
        try {
            if (wakeLock == null) {
                val pm = getSystemService(Context.POWER_SERVICE) as PowerManager
                wakeLock = pm.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "Rustyfin::ServerWakeLock")
                    .apply { setReferenceCounted(false) }
            }
            // O servidor precisa receber a primeira requisição também depois de horas ocioso.
            // O timeout ainda limita um eventual vazamento se o monitor deixar de renovar.
            wakeLock?.acquire(WAKELOCK_TIMEOUT_MS)
        } catch (e: Exception) {
            registrarLog(getString(R.string.log_lock_error, "CPU", e.message.orEmpty()))
        }
        cpuLockAtivo = wakeLock?.isHeld == true
    }

    /** HIGH_PERF funciona com a tela apagada até API 33 (quando suportado pelo hardware).
     * A partir da API 34, ele equivale a LOW_LATENCY, que só atua com tela ligada e app em primeiro plano.
     */
    private fun modosDeWifiLock(): List<Int> = buildList {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            @Suppress("DEPRECATION")
            add(WifiManager.WIFI_MODE_FULL_HIGH_PERF)
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            add(WifiManager.WIFI_MODE_FULL_LOW_LATENCY)
        }
    }

    private fun atualizarWifiLocks(manter: Boolean) {
        val antes = wifiLockAtivo
        if (manter) {
            val wm = applicationContext.getSystemService(Context.WIFI_SERVICE) as? WifiManager
            for (modo in if (wm != null) modosDeWifiLock() else emptyList()) {
                try {
                    // Guarda a referência antes de adquirir e tenta novamente se o lock deixou de ser mantido.
                    val lock = wifiLocks.getOrPut(modo) {
                        checkNotNull(wm).createWifiLock(modo, "Rustyfin::WifiLock").apply { setReferenceCounted(false) }
                    }
                    if (!lock.isHeld) lock.acquire()
                } catch (e: Exception) {
                    registrarLog(getString(R.string.log_lock_error, "Wi-Fi/$modo", e.message.orEmpty()))
                }
            }
        } else {
            wifiLocks.values.forEach { lock ->
                try {
                    if (lock.isHeld) lock.release()
                } catch (e: Exception) {
                    registrarLog(getString(R.string.log_lock_error, "Wi-Fi", e.message.orEmpty()))
                }
            }
            // Se a liberação falhar, mantenha a referência para tentar novamente no próximo ciclo.
            wifiLocks.entries.removeAll { !it.value.isHeld }
        }
        wifiLockAtivo = wifiLocks.values.any { it.isHeld }
        if (antes != wifiLockAtivo) {
            registrarLog(getString(if (wifiLockAtivo) R.string.log_wifi_acquired else R.string.log_wifi_released))
        }
    }

    private fun limparEnergia() {
        pausaTermicaAtiva = false
        sessoesRecentes = 0
        try {
            if (wakeLock?.isHeld == true) wakeLock?.release()
        } catch (e: Exception) {
            registrarLog(getString(R.string.log_lock_error, "CPU", e.message.orEmpty()))
        }
        if (wakeLock?.isHeld != true) wakeLock = null
        cpuLockAtivo = wakeLock?.isHeld == true
        atualizarWifiLocks(false)
        releaseMulticastLock()
    }

    private fun acquireMulticastLock() {
        if (multicastLock?.isHeld == true) return
        try {
            val wm = applicationContext.getSystemService(Context.WIFI_SERVICE) as WifiManager
            multicastLock = wm.createMulticastLock("Rustyfin::MulticastLock").apply {
                setReferenceCounted(false)
                acquire()
            }
        } catch (_: Exception) {}
    }

    private fun releaseMulticastLock() {
        try {
            if (multicastLock?.isHeld == true) multicastLock?.release()
        } catch (_: Exception) {}
        if (multicastLock?.isHeld != true) multicastLock = null
    }

    private fun createNotificationChannel() {
        val channel = NotificationChannel(
            CHANNEL_ID,
            getString(R.string.channel_name),
            NotificationManager.IMPORTANCE_LOW
        ).apply {
            description = getString(R.string.channel_description)
        }
        val nm = getSystemService(NotificationManager::class.java)
        nm.createNotificationChannel(channel)
    }

    private fun buildNotification(text: String): Notification {
        val openIntent = PendingIntent.getActivity(
            this,
            0,
            Intent(this, MainActivity::class.java),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        )
        val stopIntent = PendingIntent.getService(
            this,
            1,
            Intent(this, RustyfinService::class.java).apply { action = ACTION_STOP },
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        )

        return NotificationCompat.Builder(this, CHANNEL_ID)
            .setSmallIcon(R.drawable.ic_stat_rustyfin)
            .setColor(getColor(R.color.rustyfin_accent))
            .setContentTitle(getString(R.string.app_name))
            .setContentText(text)
            .setOngoing(true)
            .setContentIntent(openIntent)
            .addAction(android.R.drawable.ic_media_pause, getString(R.string.stop), stopIntent)
            .build()
    }

    override fun onDestroy() {
        ambiente?.encerrar()
        ambiente = null
        val proc = synchronized(cicloLock) {
            geracao++
            estado = Estado.PARADO
            cancelarMonitores()
            limparEnergia()
            process.also { process = null }
        }
        if (proc != null) {
            Thread { encerrarProcesso(proc) }.start()
        }
        notificarEstado()
        super.onDestroy()
    }
}
