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
    private var ambiente: AmbienteServidor? = null

    companion object {
        const val ACTION_START = "com.rustyfin.server.START"
        const val ACTION_STOP = "com.rustyfin.server.STOP"
        const val ACTION_RESTART = "com.rustyfin.server.RESTART"
        const val CHANNEL_ID = "rustyfin_server_channel"
        const val NOTIFICATION_ID = 8097
        const val PORTA = 8097
        const val PREFS_NAME = "rustyfin_prefs"
        const val KEY_MEDIA_DIRS = "media_dirs"
        const val DEFAULT_MEDIA_DIRS = "/sdcard/Movies,/sdcard/Download"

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

        var onStateChanged: (() -> Unit)? = null

        fun getLogs(): String = RegistroServidor.ler()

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
                superaquecido = quente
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
            atualizarNotificacao(getString(R.string.running_at, novaUrl))
        }
        notificarEstado()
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
        acquireLocks()

        val binary = File(applicationInfo.nativeLibraryDir, "librustyfin.so")
        if (!binary.exists()) {
            registrarLog(getString(R.string.log_binary_missing, binary.absolutePath))
            finalizarGeracao(minhaGeracao, encerrarServico = true)
            return
        }

        val dataDir = File(filesDir, "data").apply { mkdirs() }
        val prefs = getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        val mediaDirs = prefs.getString(KEY_MEDIA_DIRS, DEFAULT_MEDIA_DIRS) ?: DEFAULT_MEDIA_DIRS

        Thread {
            var proc: Process? = null
            try {
                if (!geracaoAtiva(minhaGeracao)) return@Thread

                val ffmpegBin = File(applicationInfo.nativeLibraryDir, "libffmpeg.so")
                var ffmpegTest = "missing"
                if (ffmpegBin.exists()) {
                    ffmpegTest = try {
                        val tpb = ProcessBuilder(ffmpegBin.absolutePath, "-version")
                            .redirectErrorStream(true)
                        tpb.environment()["LD_LIBRARY_PATH"] = applicationInfo.nativeLibraryDir
                        val tp = tpb.start()
                        val out = tp.inputStream.bufferedReader().readLine() ?: ""
                        val ec = tp.waitFor()
                        "exit=$ec ($out)"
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
                env["RUSTYFIN_TRICKPLAY"] = "0"
                env["RUSTYFIN_MAX_TRANSCODES"] = "1"
                env["RUSTYFIN_PUBLIC_URL"] = "http://$ip:$PORTA"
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
                    atualizarNotificacao(getString(R.string.running_at, currentUrl))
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
            releaseLocks()
            notificarEstado()
            if (encerrarServico) {
                stopForeground(STOP_FOREGROUND_REMOVE)
                stopSelf()
            }
        }
    }

    private fun pararSincrono() {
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
        releaseLocks()
        notificarEstado()
    }

    private fun pararServidor(encerrarServico: Boolean) {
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
            releaseLocks()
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

    private fun acquireLocks() {
        if (wakeLock?.isHeld != true) {
            val pm = getSystemService(Context.POWER_SERVICE) as PowerManager
            wakeLock = pm.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "Rustyfin::ServerWakeLock")
                .apply {
                    setReferenceCounted(false)
                    acquire()
                }
        }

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
    }

    private fun releaseLocks() {
        try {
            if (wakeLock?.isHeld == true) wakeLock?.release()
        } catch (_: Exception) {}
        try {
            if (wifiLock?.isHeld == true) wifiLock?.release()
        } catch (_: Exception) {}
        wakeLock = null
        wifiLock = null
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
            .setSmallIcon(android.R.drawable.ic_media_play)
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
            process.also { process = null }
        }
        if (proc != null) {
            Thread { encerrarProcesso(proc) }.start()
        }
        releaseLocks()
        notificarEstado()
        super.onDestroy()
    }
}
