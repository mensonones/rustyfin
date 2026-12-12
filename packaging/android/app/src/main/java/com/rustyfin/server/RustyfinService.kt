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
import android.os.IBinder
import android.os.PowerManager
import androidx.core.app.NotificationCompat
import java.io.BufferedReader
import java.io.File
import java.io.InputStreamReader
import java.net.Inet4Address
import java.net.NetworkInterface
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.TimeUnit

class RustyfinService : Service() {

    private var process: Process? = null
    private var wakeLock: PowerManager.WakeLock? = null
    private var wifiLock: WifiManager.WifiLock? = null

    @Volatile
    private var stopping = false

    companion object {
        const val ACTION_START = "com.rustyfin.server.START"
        const val ACTION_STOP = "com.rustyfin.server.STOP"
        const val ACTION_RESTART = "com.rustyfin.server.RESTART"
        const val CHANNEL_ID = "rustyfin_server_channel"
        const val NOTIFICATION_ID = 8097
        const val PREFS_NAME = "rustyfin_prefs"
        const val KEY_MEDIA_DIRS = "media_dirs"
        const val DEFAULT_MEDIA_DIRS = "/sdcard/Movies,/sdcard/Download"

        @Volatile
        var isRunning: Boolean = false
            private set

        @Volatile
        var currentUrl: String = "http://localhost:8097"
            private set

        private val logLines = CopyOnWriteArrayList<String>()
        var onStateChanged: (() -> Unit)? = null
        @Volatile
        private var logFile: File? = null

        fun getLogs(): String = logLines.joinToString("\n")

        private fun appendLog(line: String) {
            logLines.add(line)
            while (logLines.size > 120) {
                logLines.removeAt(0)
            }
            try {
                logFile?.appendText(line + "\n")
            } catch (_: Exception) {}
            onStateChanged?.invoke()
        }

        fun detectLanIp(): String {
            return try {
                NetworkInterface.getNetworkInterfaces()?.toList()
                    ?.filter { it.isUp && !it.isLoopback }
                    ?.flatMap { it.inetAddresses.toList() }
                    ?.firstOrNull { it is Inet4Address && !it.isLoopbackAddress }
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
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        when (intent?.action) {
            ACTION_STOP -> {
                stopServer()
                stopSelf()
                return START_NOT_STICKY
            }
            ACTION_RESTART -> {
                val ip = detectLanIp()
                currentUrl = "http://$ip:8097"
                startForegroundCompat(buildNotification(getString(R.string.running_at, currentUrl)))
                Thread {
                    stopServerSync()
                    startServer(ip)
                }.start()
                return START_STICKY
            }
        }

        if (!isRunning) {
            val ip = detectLanIp()
            currentUrl = "http://$ip:8097"
            startForegroundCompat(buildNotification(getString(R.string.running_at, currentUrl)))
            startServer(ip)
        }
        return START_STICKY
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

    private fun startServer(ip: String) {
        stopping = false
        acquireLocks()

        val binary = File(applicationInfo.nativeLibraryDir, "librustyfin.so")
        if (!binary.exists()) {
            appendLog(getString(R.string.log_binary_missing, binary.absolutePath))
            stopSelf()
            return
        }

        val dataDir = File(filesDir, "data").apply { mkdirs() }
        logFile = File(filesDir, "rustyfin.log").apply { writeText("") }
        val prefs = getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        val mediaDirs = prefs.getString(KEY_MEDIA_DIRS, DEFAULT_MEDIA_DIRS) ?: DEFAULT_MEDIA_DIRS

        Thread {
            try {
                val ffmpegBin = File(applicationInfo.nativeLibraryDir, "libffmpeg.so")
                var ffmpegTest = "missing"
                if (ffmpegBin.exists()) {
                    ffmpegTest = try {
                        val tpb = ProcessBuilder(ffmpegBin.absolutePath, "-version").redirectErrorStream(true)
                        tpb.environment()["LD_LIBRARY_PATH"] = applicationInfo.nativeLibraryDir
                        val tp = tpb.start()
                        val out = tp.inputStream.bufferedReader().readLine() ?: ""
                        val ec = tp.waitFor()
                        "exit=$ec ($out)"
                    } catch (e: Exception) {
                        "err=${e.message}"
                    }
                }
                appendLog(getString(R.string.log_starting, currentUrl, ffmpegBin.absolutePath, ffmpegTest))
                val pb = ProcessBuilder(binary.absolutePath)
                pb.directory(filesDir)
                pb.redirectErrorStream(true)
                val env = pb.environment()
                env["RUSTYFIN_DATA_DIR"] = dataDir.absolutePath
                env["RUSTYFIN_MEDIA_DIRS"] = mediaDirs
                env["RUSTYFIN_HOST"] = "0.0.0.0"
                env["RUSTYFIN_PORT"] = "8097"
                env["RUSTYFIN_TRICKPLAY"] = "0"
                env["RUSTYFIN_MAX_TRANSCODES"] = "1"
                env["RUSTYFIN_PUBLIC_URL"] = "http://$ip:8097"
                env["LD_LIBRARY_PATH"] = applicationInfo.nativeLibraryDir
                // Mensagens do servidor no idioma do aparelho (português ou inglês).
                env["RUSTYFIN_LANG"] = if (java.util.Locale.getDefault().language == "pt") "pt-BR" else "en"
                if (ffmpegBin.exists()) {
                    env["RUSTYFIN_FFMPEG"] = ffmpegBin.absolutePath
                }
                val ffprobeBin = File(applicationInfo.nativeLibraryDir, "libffprobe.so")
                if (ffprobeBin.exists()) {
                    env["RUSTYFIN_FFPROBE"] = ffprobeBin.absolutePath
                }

                val proc = pb.start()
                process = proc
                isRunning = true
                onStateChanged?.invoke()

                BufferedReader(InputStreamReader(proc.inputStream)).use { reader ->
                    var line: String?
                    while (reader.readLine().also { line = it } != null) {
                        line?.let { appendLog(it) }
                    }
                }

                val code = proc.waitFor()
                appendLog(getString(R.string.log_exited, code))
            } catch (e: Exception) {
                appendLog(getString(R.string.log_error, e.message ?: e.toString()))
            } finally {
                process = null
                isRunning = false
                releaseLocks()
                onStateChanged?.invoke()
                if (!stopping) {
                    stopForeground(STOP_FOREGROUND_REMOVE)
                    stopSelf()
                }
            }
        }.start()
    }

    private fun stopServerSync() {
        stopping = true
        val proc = process ?: return
        appendLog(getString(R.string.log_restarting))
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

    private fun stopServer() {
        stopping = true
        val proc = process ?: return
        appendLog(getString(R.string.log_stopping))
        proc.destroy()
        Thread {
            try {
                if (!proc.waitFor(2, TimeUnit.SECONDS)) {
                    proc.destroyForcibly()
                }
            } catch (_: Exception) {
                proc.destroyForcibly()
            }
        }.start()
    }

    private fun acquireLocks() {
        val pm = getSystemService(Context.POWER_SERVICE) as PowerManager
        wakeLock = pm.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "Rustyfin::ServerWakeLock").apply {
            setReferenceCounted(false)
            acquire()
        }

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
        stopServer()
        releaseLocks()
        super.onDestroy()
    }
}
