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
import androidx.core.app.NotificationCompat
import org.json.JSONObject
import java.io.BufferedReader
import java.io.File
import java.io.InputStreamReader
import java.net.HttpURLConnection
import java.net.Inet4Address
import java.net.NetworkInterface
import java.net.URL
import java.util.concurrent.TimeUnit

class RustyfinService : Service() {

    enum class Estado { PARADO, INICIANDO, ATIVO, PARANDO }

    private val cicloLock = Any()
    private val principal = Handler(Looper.getMainLooper())
    private var process: Process? = null
    private var geracao: Long = 0L
    private var wakeLock: PowerManager.WakeLock? = null
    private var wifiLock: WifiManager.WifiLock? = null
    private var multicastLock: WifiManager.MulticastLock? = null
    private var ambiente: AmbienteServidor? = null

    private val monitorEnergia = object : Runnable {
        override fun run() {
            if (estado == Estado.ATIVO) {
                Thread { avaliarEnergiaELocks() }.start()
                principal.postDelayed(this, INTERVALO_ENERGIA_MS)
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
        const val KEY_SERVER_ID = "server_id"
        const val KEY_MODO_ENERGIA = "modo_energia"
        const val KEY_WEB_DIR = "web_dir"
        const val KEY_JELLYFIN_VERSION = "jellyfin_version"
        const val KEY_VIDEO_ENCODER = "video_encoder"
        const val DEFAULT_MEDIA_DIRS = "/sdcard/Movies,/sdcard/Download"
        private const val INTERVALO_ENERGIA_MS = 30_000L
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
        var locksAtivos: Boolean = false
            private set

        @Volatile
        var sessoesRecentes: Int = 0
            private set

        var onStateChanged: (() -> Unit)? = null

        fun getLogs(): String = RegistroServidor.ler()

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
                if (mudouQuente && estado == Estado.ATIVO) {
                    Thread { avaliarEnergiaELocks() }.start()
                }
                notificarEstado()
            }
        ).also { it.iniciar() }
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        when (intent?.action) {
            ACTION_STOP -> {
                pararServidor(encerrarServico = true)
                return START_NOT_STICKY
            }
            ACTION_APLICAR_MODO -> {
                val novo = ModoEnergia.deId(intent.getStringExtra(EXTRA_MODO))
                salvarModo(this, novo)
                if (estado == Estado.ATIVO) {
                    Thread {
                        aplicarConfiguracaoNoServidor(novo, forcarTermico = superaquecido)
                        avaliarEnergiaELocks()
                    }.start()
                }
                notificarEstado()
                return if (estado == Estado.PARADO) START_NOT_STICKY else START_STICKY
            }
            ACTION_RESTART -> {
                val ip = currentIp.ifBlank { detectLanIp() }
                currentUrl = "http://$ip:$PORTA"
                startForegroundCompat(buildNotification(getString(R.string.starting_server)))
                Thread {
                    pararSincrono()
                    iniciarServidor(ip)
                }.start()
                return START_STICKY
            }
        }

        val deveIniciar = synchronized(cicloLock) {
            estado == Estado.PARADO || estado == Estado.PARANDO
        }
        if (deveIniciar) {
            val ip = currentIp.ifBlank { detectLanIp() }
            currentUrl = "http://$ip:$PORTA"
            startForegroundCompat(buildNotification(getString(R.string.starting_server)))
            iniciarServidor(ip)
        }
        return START_STICKY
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

    private fun iniciarServidor(ip: String) {
        val minhaGeracao: Long
        synchronized(cicloLock) {
            if (estado == Estado.INICIANDO || estado == Estado.ATIVO) return
            geracao++
            minhaGeracao = geracao
            estado = Estado.INICIANDO
        }
        notificarEstado()
        // Durante a inicialização, mantém locks temporariamente para garantir subida rápida.
        acquireLocks(registrar = false)

        val binary = File(applicationInfo.nativeLibraryDir, "librustyfin.so")
        if (!binary.exists()) {
            registrarLog(getString(R.string.log_binary_missing, binary.absolutePath))
            finalizarGeracao(minhaGeracao, encerrarServico = true)
            return
        }

        val dataDir = File(filesDir, "data").apply { mkdirs() }
        val prefs = getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        val mediaDirs = prefs.getString(KEY_MEDIA_DIRS, DEFAULT_MEDIA_DIRS) ?: DEFAULT_MEDIA_DIRS
        val serverId = prefs.getString(KEY_SERVER_ID, null) ?: java.util.UUID.randomUUID().toString()
            .replace("-", "")
            .also { prefs.edit().putString(KEY_SERVER_ID, it).apply() }
        val modo = modoEnergia
        acquireMulticastLock()

        Thread {
            var proc: Process? = null
            try {
                if (!geracaoAtiva(minhaGeracao)) return@Thread

                val ffmpegBin = File(applicationInfo.nativeLibraryDir, "libffmpeg.so")
                var ffmpegTest = "missing"
                if (ffmpegBin.exists()) {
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
                env["RUSTYFIN_TRICKPLAY"] = "0"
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

                val iniciado = pb.start()
                val abortado = synchronized(cicloLock) {
                    if (geracao != minhaGeracao) {
                        true
                    } else {
                        process = iniciado
                        false
                    }
                }
                if (abortado) {
                    encerrarProcesso(iniciado)
                    return@Thread
                }
                proc = iniciado

                // Aguarda resposta real da API antes de anunciar o servidor como ATIVO.
                Thread { aguardarProntidao(iniciado, minhaGeracao) }.start()

                BufferedReader(InputStreamReader(iniciado.inputStream)).use { reader ->
                    var line: String?
                    while (reader.readLine().also { line = it } != null) {
                        line?.let { registrarLog(it) }
                    }
                }

                val code = iniciado.waitFor()
                registrarLog(getString(R.string.log_exited, code))
            } catch (e: Exception) {
                registrarLog(getString(R.string.log_error, e.message ?: e.toString()))
            } finally {
                if (proc != null) {
                    synchronized(cicloLock) {
                        if (process === proc) process = null
                    }
                }
                finalizarGeracao(minhaGeracao, encerrarServico = true)
            }
        }.start()
    }

    private fun aguardarProntidao(proc: Process, minhaGeracao: Long) {
        val pingUrl = URL("${PainelLocal.LOCAL}/System/Ping")
        for (tentativa in 0 until 60) {
            if (!geracaoAtiva(minhaGeracao) || !proc.isAlive) return
            val respondeu = try {
                val conn = (pingUrl.openConnection() as HttpURLConnection).apply {
                    requestMethod = "GET"
                    connectTimeout = 800
                    readTimeout = 800
                }
                try {
                    conn.responseCode in 200..299
                } finally {
                    conn.disconnect()
                }
            } catch (_: Exception) {
                false
            }
            if (respondeu) {
                val ativou = synchronized(cicloLock) {
                    if (geracao == minhaGeracao && estado == Estado.INICIANDO) {
                        estado = Estado.ATIVO
                        true
                    } else {
                        false
                    }
                }
                if (ativou) {
                    registrarLog(getString(R.string.log_ready, currentUrl))
                    aplicarConfiguracaoNoServidor(modoEnergia, forcarTermico = superaquecido)
                    avaliarEnergiaELocks()
                    atualizarNotificacao(textoNotificacaoAtiva())
                    principal.removeCallbacks(monitorEnergia)
                    principal.postDelayed(monitorEnergia, INTERVALO_ENERGIA_MS)
                    notificarEstado()
                }
                return
            }
            try {
                Thread.sleep(250)
            } catch (_: InterruptedException) {
                return
            }
        }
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

    /** Avalia proteção térmica e gerencia WakeLock/WifiLock sob demanda conforme o modo de energia. */
    private fun avaliarEnergiaELocks() {
        if (estado != Estado.ATIVO) return

        // 1. Proteção térmica automática
        val quenteAgora = superaquecido
        if (quenteAgora && !pausaTermicaAtiva) {
            pausaTermicaAtiva = true
            registrarLog(getString(R.string.log_thermal_pause))
            aplicarConfiguracaoNoServidor(modoEnergia, forcarTermico = true)
            atualizarNotificacao(textoNotificacaoAtiva())
        } else if (!quenteAgora && pausaTermicaAtiva) {
            pausaTermicaAtiva = false
            registrarLog(getString(R.string.log_thermal_resume))
            aplicarConfiguracaoNoServidor(modoEnergia, forcarTermico = false)
            atualizarNotificacao(textoNotificacaoAtiva())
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
        sessoesRecentes = recentes

        // 4. Gestão inteligente de WakeLock e WifiLock
        val manterLocks = when {
            pausaTermicaAtiva -> recentes > 0
            modoEfetivo.locksSempreAtivos -> true
            else -> recentes > 0
        }

        if (manterLocks) {
            acquireLocks(registrar = !locksAtivos)
        } else {
            releaseLocks(registrar = locksAtivos)
        }
        notificarEstado()
    }

    private fun geracaoAtiva(minhaGeracao: Long): Boolean = synchronized(cicloLock) {
        geracao == minhaGeracao && estado != Estado.PARANDO && estado != Estado.PARADO
    }

    private fun finalizarGeracao(minhaGeracao: Long, encerrarServico: Boolean) {
        val mudou = synchronized(cicloLock) {
            if (geracao != minhaGeracao) {
                false
            } else {
                estado = Estado.PARADO
                true
            }
        }
        if (mudou) {
            principal.removeCallbacks(monitorEnergia)
            pausaTermicaAtiva = false
            sessoesRecentes = 0
            releaseLocks(registrar = false)
            notificarEstado()
            if (encerrarServico) {
                stopForeground(STOP_FOREGROUND_REMOVE)
                stopSelf()
            }
        }
    }

    private fun pararSincrono() {
        principal.removeCallbacks(monitorEnergia)
        val proc: Process?
        synchronized(cicloLock) {
            geracao++
            proc = process
            process = null
            if (estado != Estado.PARADO) {
                estado = Estado.PARANDO
            }
        }
        notificarEstado()
        if (proc != null) {
            registrarLog(getString(R.string.log_restarting))
            encerrarProcesso(proc)
        }
        synchronized(cicloLock) {
            estado = Estado.PARADO
        }
        pausaTermicaAtiva = false
        sessoesRecentes = 0
        releaseLocks(registrar = false)
        notificarEstado()
    }

    private fun pararServidor(encerrarServico: Boolean) {
        principal.removeCallbacks(monitorEnergia)
        val proc: Process?
        val tinhaAtividade: Boolean
        synchronized(cicloLock) {
            geracao++
            proc = process
            process = null
            tinhaAtividade = estado != Estado.PARADO
            if (tinhaAtividade) {
                estado = Estado.PARANDO
            }
        }
        if (tinhaAtividade) {
            registrarLog(getString(R.string.log_stopping))
            atualizarNotificacao(getString(R.string.stopping_server))
            notificarEstado()
        }
        Thread {
            if (proc != null) {
                encerrarProcesso(proc)
            }
            synchronized(cicloLock) {
                if (estado == Estado.PARANDO) {
                    estado = Estado.PARADO
                }
            }
            pausaTermicaAtiva = false
            sessoesRecentes = 0
            releaseLocks(registrar = false)
            notificarEstado()
            if (encerrarServico) {
                stopForeground(STOP_FOREGROUND_REMOVE)
                stopSelf()
            }
        }.start()
    }

    private fun encerrarProcesso(proc: Process) {
        proc.destroy()
        try {
            if (!proc.waitFor(2, TimeUnit.SECONDS)) {
                proc.destroyForcibly()
                proc.waitFor(1, TimeUnit.SECONDS)
            }
        } catch (_: Exception) {
            proc.destroyForcibly()
        }
    }

    @Synchronized
    private fun acquireLocks(registrar: Boolean) {
        val pm = getSystemService(Context.POWER_SERVICE) as PowerManager
        if (wakeLock == null) {
            wakeLock = pm.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "Rustyfin::ServerWakeLock")
                .apply { setReferenceCounted(false) }
        }
        // Renova o timeout de segurança para seguir as boas práticas do Android.
        wakeLock?.acquire(WAKELOCK_TIMEOUT_MS)

        if (wifiLock?.isHeld != true) {
            val wm = applicationContext.getSystemService(Context.WIFI_SERVICE) as WifiManager
            val lockMode = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                WifiManager.WIFI_MODE_FULL_LOW_LATENCY
            } else {
                @Suppress("DEPRECATION")
                WifiManager.WIFI_MODE_FULL_HIGH_PERF
            }
            wifiLock = wm.createWifiLock(lockMode, "Rustyfin::WifiLock").apply {
                setReferenceCounted(false)
                acquire()
            }
        }
        val jaEstava = locksAtivos
        locksAtivos = true
        if (registrar && !jaEstava) {
            registrarLog(getString(R.string.log_locks_acquired, sessoesRecentes))
        }
    }

    @Synchronized
    private fun releaseLocks(registrar: Boolean) {
        try {
            if (wakeLock?.isHeld == true) wakeLock?.release()
        } catch (_: Exception) {}
        try {
            if (wifiLock?.isHeld == true) wifiLock?.release()
        } catch (_: Exception) {}
        wakeLock = null
        wifiLock = null
        val estavaAtivo = locksAtivos
        locksAtivos = false
        if (registrar && estavaAtivo) {
            registrarLog(getString(R.string.log_locks_released))
        }
    }

    @Synchronized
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

    @Synchronized
    private fun releaseMulticastLock() {
        try {
            if (multicastLock?.isHeld == true) multicastLock?.release()
        } catch (_: Exception) {}
        multicastLock = null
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
        principal.removeCallbacks(monitorEnergia)
        ambiente?.encerrar()
        ambiente = null
        val proc = synchronized(cicloLock) {
            geracao++
            estado = Estado.PARADO
            process.also { process = null }
        }
        if (proc != null) {
            Thread { encerrarProcesso(proc) }.start()
        }
        pausaTermicaAtiva = false
        sessoesRecentes = 0
        releaseLocks(registrar = false)
        notificarEstado()
        super.onDestroy()
    }
}
