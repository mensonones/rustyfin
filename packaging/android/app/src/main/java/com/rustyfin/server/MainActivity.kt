package com.rustyfin.server

import android.Manifest
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Environment
import android.provider.DocumentsContract
import android.provider.Settings
import android.text.TextUtils
import android.view.Gravity
import android.view.View
import android.widget.Button
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import android.widget.Toast
import androidx.activity.result.contract.ActivityResultContracts
import androidx.appcompat.app.AppCompatActivity
import androidx.core.app.ActivityCompat
import androidx.core.content.ContextCompat
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import org.json.JSONArray
import java.net.HttpURLConnection
import java.net.URL
import java.net.URLEncoder

class MainActivity : AppCompatActivity() {

    private lateinit var statusBadge: TextView
    private lateinit var urlText: TextView
    private lateinit var moviesPathText: TextView
    private lateinit var seriesPathText: TextView
    private lateinit var toggleButton: Button
    private lateinit var adminButton: Button
    private lateinit var permButton: Button
    private lateinit var logText: TextView
    private lateinit var logScroll: ScrollView

    /** As duas bibliotecas que o app gerencia: achadas pelo ID fixo do servidor (o nome padrão muda com o idioma). */
    private enum class Biblioteca(val id: String, val tipo: String, val nomesPadrao: Set<String>) {
        FILMES("f137a2dd21bbc1b99aa5c0f6bf02a805", "movies", setOf("Filmes", "Movies")),
        SERIES("7b2a4f1e9c3d4a58b6e1d0f3a9c52e47", "tvshows", setOf("Séries", "Shows")),
    }

    private fun rotulo(b: Biblioteca): String =
        getString(if (b == Biblioteca.FILMES) R.string.library_movies else R.string.library_shows)

    /** A biblioteca do servidor que corresponde a `b`: pelo ID ou, se foi recriada, pelo nome padrão. */
    private fun corresponde(obj: org.json.JSONObject, b: Biblioteca): Boolean =
        obj.optString("ItemId") == b.id || obj.optString("Name") in b.nomesPadrao

    private var pendingLibraryTarget: Biblioteca = Biblioteca.FILMES

    private val pickFolderLauncher = registerForActivityResult(
        ActivityResultContracts.OpenDocumentTree()
    ) { uri ->
        if (uri == null) return@registerForActivityResult
        val path = treeUriToPath(uri)
        if (path == null) {
            Toast.makeText(this, getString(R.string.folder_path_unresolved), Toast.LENGTH_SHORT).show()
            return@registerForActivityResult
        }

        val targetLib = pendingLibraryTarget
        if (!RustyfinService.isRunning) {
            getSharedPreferences(RustyfinService.PREFS_NAME, Context.MODE_PRIVATE)
                .edit()
                .putString(RustyfinService.KEY_MEDIA_DIRS, path)
                .apply()
            Toast.makeText(this, getString(R.string.start_server_to_apply, rotulo(targetLib)), Toast.LENGTH_SHORT).show()
            return@registerForActivityResult
        }

        Thread {
            val ok = updateLibraryPath(targetLib, path)
            runOnUiThread {
                if (ok) {
                    Toast.makeText(this, getString(R.string.library_path_set, rotulo(targetLib), path), Toast.LENGTH_SHORT).show()
                    fetchLibrariesFromServer()
                } else {
                    Toast.makeText(this, getString(R.string.library_update_failed, rotulo(targetLib)), Toast.LENGTH_SHORT).show()
                }
            }
        }.start()
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        WindowCompat.setDecorFitsSystemWindows(window, false)

        val density = resources.displayMetrics.density
        fun dp(v: Int) = (v * density).toInt()

        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(Color.parseColor("#0B0D12"))
        }

        ViewCompat.setOnApplyWindowInsetsListener(root) { view, windowInsets ->
            val insets = windowInsets.getInsets(
                WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.ime()
            )
            view.setPadding(
                dp(20) + insets.left,
                dp(16) + insets.top,
                dp(20) + insets.right,
                dp(16) + insets.bottom
            )
            WindowInsetsCompat.CONSUMED
        }

        // Cabeçalho com título e badge de status
        val headerCard = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            background = cardDrawable("#141821", "#232938", dp(14))
            setPadding(dp(16), dp(14), dp(16), dp(14))
        }

        val headerTop = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }

        val title = TextView(this).apply {
            text = getString(R.string.app_name)
            textSize = 20f
            setTypeface(null, Typeface.BOLD)
            setTextColor(Color.WHITE)
        }

        statusBadge = TextView(this).apply {
            textSize = 12f
            setTypeface(null, Typeface.BOLD)
            setPadding(dp(10), dp(4), dp(10), dp(4))
        }

        headerTop.addView(title, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
        headerTop.addView(statusBadge)

        urlText = TextView(this).apply {
            textSize = 13f
            typeface = Typeface.MONOSPACE
            setTextColor(Color.parseColor("#94A3B8"))
            setPadding(0, dp(6), 0, 0)
        }

        headerCard.addView(headerTop)
        headerCard.addView(urlText)

        // Cartão de bibliotecas (Filmes e Séries independentes)
        val libsCard = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            background = cardDrawable("#141821", "#232938", dp(14))
            setPadding(dp(16), dp(14), dp(16), dp(14))
        }

        val libsTitle = TextView(this).apply {
            text = getString(R.string.libraries_title)
            textSize = 13f
            setTypeface(null, Typeface.BOLD)
            setTextColor(Color.parseColor("#E2E8F0"))
            setPadding(0, 0, 0, dp(10))
        }
        libsCard.addView(libsTitle)

        val (moviesRow, moviesPath) = libraryRow(rotulo(Biblioteca.FILMES), ::dp) {
            pendingLibraryTarget = Biblioteca.FILMES
            pickFolderLauncher.launch(null)
        }
        moviesPathText = moviesPath

        val (seriesRow, seriesPath) = libraryRow(rotulo(Biblioteca.SERIES), ::dp) {
            pendingLibraryTarget = Biblioteca.SERIES
            pickFolderLauncher.launch(null)
        }
        seriesPathText = seriesPath

        libsCard.addView(moviesRow, LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT,
            LinearLayout.LayoutParams.WRAP_CONTENT
        ).apply { bottomMargin = dp(8) })
        libsCard.addView(seriesRow)

        // Ações do servidor
        val buttonRow = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(0, dp(12), 0, 0)
        }

        toggleButton = styledButton(getString(R.string.start_server), "#10B981", Color.WHITE, dp(10)) {
            val intent = Intent(this@MainActivity, RustyfinService::class.java)
            if (RustyfinService.isRunning) {
                intent.action = RustyfinService.ACTION_STOP
                startService(intent)
            } else {
                intent.action = RustyfinService.ACTION_START
                ContextCompat.startForegroundService(this@MainActivity, intent)
            }
        }

        adminButton = styledButton(getString(R.string.open_admin), "#1E2432", Color.WHITE, dp(10)) {
            val url = if (RustyfinService.isRunning) "${RustyfinService.currentUrl}/admin" else "http://127.0.0.1:8097/admin"
            startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url)))
        }

        buttonRow.addView(toggleButton, LinearLayout.LayoutParams(0, dp(44), 1.2f).apply { marginEnd = dp(8) })
        buttonRow.addView(adminButton, LinearLayout.LayoutParams(0, dp(44), 1f))

        permButton = styledButton(getString(R.string.allow_file_access), "#D97706", Color.WHITE, dp(10)) {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                val intent = Intent(
                    Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION,
                    Uri.parse("package:$packageName")
                )
                startActivity(intent)
            }
        }

        // Container de logs
        val logLabel = TextView(this).apply {
            text = getString(R.string.server_logs)
            textSize = 12f
            setTypeface(null, Typeface.BOLD)
            setTextColor(Color.parseColor("#94A3B8"))
            setPadding(dp(2), dp(14), 0, dp(6))
        }

        logText = TextView(this).apply {
            setTextColor(Color.parseColor("#A7F3D0"))
            textSize = 11f
            typeface = Typeface.MONOSPACE
            setLineSpacing(0f, 1.25f)
            setPadding(dp(12), dp(12), dp(12), dp(12))
        }

        logScroll = ScrollView(this).apply {
            background = cardDrawable("#0F131B", "#232938", dp(14))
            clipToPadding = false
            addView(logText)
        }

        root.addView(headerCard, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT).apply {
            bottomMargin = dp(12)
        })
        root.addView(libsCard)
        root.addView(buttonRow)
        root.addView(permButton, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, dp(44)).apply {
            topMargin = dp(10)
        })
        root.addView(logLabel)
        root.addView(logScroll, LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT,
            0,
            1f
        ))

        setContentView(root)
        requestNotificationPermissionIfNeeded()

        val hasAllFiles = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            Environment.isExternalStorageManager()
        } else {
            true
        }
        if (hasAllFiles && !RustyfinService.isRunning) {
            val startIntent = Intent(this, RustyfinService::class.java).apply {
                action = RustyfinService.ACTION_START
            }
            ContextCompat.startForegroundService(this, startIntent)
        }
    }

    private fun libraryRow(
        label: String,
        dp: (Int) -> Int,
        onPick: () -> Unit
    ): Pair<LinearLayout, TextView> {
        val row = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            background = cardDrawable("#0B0D12", "#2D3548", dp(10))
            setPadding(dp(12), dp(8), dp(8), dp(8))
        }

        val info = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
        }

        val nameView = TextView(this).apply {
            text = label
            textSize = 13f
            setTypeface(null, Typeface.BOLD)
            setTextColor(Color.WHITE)
        }

        val pathView = TextView(this).apply {
            text = getString(R.string.loading)
            textSize = 11f
            typeface = Typeface.MONOSPACE
            setTextColor(Color.parseColor("#94A3B8"))
            maxLines = 1
            ellipsize = TextUtils.TruncateAt.MIDDLE
        }

        info.addView(nameView)
        info.addView(pathView)

        val pickBtn = styledButton(getString(R.string.choose), "#2563EB", Color.WHITE, dp(8), onPick)

        row.addView(info, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f).apply {
            marginEnd = dp(8)
        })
        row.addView(pickBtn, LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, dp(36)))

        return row to pathView
    }

    private fun fetchLibrariesFromServer() {
        if (!RustyfinService.isRunning) {
            moviesPathText.text = getString(R.string.server_stopped_paren)
            seriesPathText.text = getString(R.string.server_stopped_paren)
            return
        }
        Thread {
            try {
                var json: String? = null
                for (attempt in 0 until 8) {
                    json = try {
                        httpRequest("GET", "http://127.0.0.1:8097/admin/api/folders")
                    } catch (_: Exception) {
                        null
                    }
                    if (json != null) break
                    Thread.sleep(400)
                }
                if (json == null) return@Thread
                val arr = JSONArray(json)
                val semPasta = getString(R.string.no_folder)
                var movies = semPasta
                var series = semPasta
                for (i in 0 until arr.length()) {
                    val obj = arr.getJSONObject(i)
                    val locs = obj.optJSONArray("Locations")
                    val list = mutableListOf<String>()
                    if (locs != null) {
                        for (j in 0 until locs.length()) {
                            list.add(locs.getString(j))
                        }
                    }
                    val text = if (list.isEmpty()) semPasta else list.joinToString(", ")
                    if (corresponde(obj, Biblioteca.FILMES)) movies = text
                    if (corresponde(obj, Biblioteca.SERIES)) series = text
                }
                runOnUiThread {
                    moviesPathText.text = movies
                    seriesPathText.text = series
                }
            } catch (_: Exception) {}
        }.start()
    }

    private fun updateLibraryPath(biblioteca: Biblioteca, newPath: String): Boolean {
        return try {
            val json = httpRequest("GET", "http://127.0.0.1:8097/admin/api/folders") ?: return false
            val arr = JSONArray(json)
            // As rotas de pastas usam o nome: o da biblioteca encontrada, ou o rótulo no idioma do aparelho se for criada.
            var libraryName = rotulo(biblioteca)
            var found = false
            for (i in 0 until arr.length()) {
                val obj = arr.getJSONObject(i)
                if (!found && corresponde(obj, biblioteca)) {
                    found = true
                    libraryName = obj.optString("Name")
                    val encLib = URLEncoder.encode(libraryName, "UTF-8")
                    val locs = obj.optJSONArray("Locations")
                    if (locs != null) {
                        for (j in 0 until locs.length()) {
                            val oldPath = locs.getString(j)
                            if (oldPath != newPath) {
                                val encOld = URLEncoder.encode(oldPath, "UTF-8")
                                httpRequest("DELETE", "http://127.0.0.1:8097/admin/api/folders/paths?name=$encLib&path=$encOld")
                            }
                        }
                    }
                }
            }
            val encLib = URLEncoder.encode(libraryName, "UTF-8")
            if (!found) {
                httpRequest("POST", "http://127.0.0.1:8097/admin/api/folders?collectionType=${biblioteca.tipo}&name=$encLib")
            }
            val encNew = URLEncoder.encode(newPath, "UTF-8")
            httpRequest("POST", "http://127.0.0.1:8097/admin/api/folders/paths?name=$encLib&path=$encNew") != null
        } catch (_: Exception) {
            false
        }
    }

    private fun httpRequest(method: String, urlStr: String): String? {
        val conn = (URL(urlStr).openConnection() as HttpURLConnection).apply {
            requestMethod = method
            connectTimeout = 3000
            readTimeout = 5000
        }
        return try {
            val code = conn.responseCode
            if (code in 200..299) {
                conn.inputStream.bufferedReader().use { it.readText() }
            } else {
                null
            }
        } finally {
            conn.disconnect()
        }
    }

    private fun cardDrawable(fillHex: String, strokeHex: String, radiusPx: Int): GradientDrawable {
        return GradientDrawable().apply {
            setColor(Color.parseColor(fillHex))
            setStroke(2, Color.parseColor(strokeHex))
            cornerRadius = radiusPx.toFloat()
        }
    }

    private fun styledButton(
        label: String,
        fillHex: String,
        textColor: Int,
        radiusPx: Int,
        onClick: () -> Unit
    ): Button {
        return Button(this).apply {
            text = label
            isAllCaps = false
            textSize = 13f
            setTypeface(null, Typeface.BOLD)
            setTextColor(textColor)
            background = GradientDrawable().apply {
                setColor(Color.parseColor(fillHex))
                cornerRadius = radiusPx.toFloat()
            }
            setPadding(24, 0, 24, 0)
            setOnClickListener { onClick() }
        }
    }

    private fun treeUriToPath(uri: Uri): String? {
        val docId = DocumentsContract.getTreeDocumentId(uri) ?: return null
        val parts = docId.split(":", limit = 2)
        val volume = parts[0]
        val relPath = parts.getOrNull(1)?.trim('/') ?: ""
        return when {
            volume == "primary" && relPath.isEmpty() -> "/sdcard"
            volume == "primary" -> "/sdcard/$relPath"
            relPath.isEmpty() -> "/storage/$volume"
            else -> "/storage/$volume/$relPath"
        }
    }

    override fun onResume() {
        super.onResume()
        var wasRunning = RustyfinService.isRunning
        RustyfinService.onStateChanged = {
            runOnUiThread {
                val nowRunning = RustyfinService.isRunning
                refreshUi()
                if (nowRunning && !wasRunning) {
                    fetchLibrariesFromServer()
                }
                wasRunning = nowRunning
            }
        }
        refreshUi()
        fetchLibrariesFromServer()
    }

    override fun onPause() {
        RustyfinService.onStateChanged = null
        super.onPause()
    }

    private fun refreshUi() {
        val running = RustyfinService.isRunning
        val dp = resources.displayMetrics.density
        val radius = (999 * dp)
        statusBadge.text = getString(if (running) R.string.status_running else R.string.status_stopped)
        statusBadge.setTextColor(Color.parseColor(if (running) "#34D399" else "#F87171"))
        statusBadge.background = GradientDrawable().apply {
            setColor(Color.parseColor(if (running) "#123026" else "#2D161A"))
            cornerRadius = radius
        }

        val ip = RustyfinService.detectLanIp()
        urlText.text = if (running) RustyfinService.currentUrl else getString(R.string.url_stopped, ip)

        toggleButton.text = getString(if (running) R.string.stop_server else R.string.start_server)
        (toggleButton.background as? GradientDrawable)?.setColor(
            Color.parseColor(if (running) "#DC2626" else "#10B981")
        )
        adminButton.isEnabled = running
        adminButton.alpha = if (running) 1f else 0.5f

        val hasAllFiles = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            Environment.isExternalStorageManager()
        } else {
            true
        }
        permButton.visibility = if (hasAllFiles) View.GONE else View.VISIBLE

        logText.text = RustyfinService.getLogs().ifEmpty { getString(R.string.waiting_startup) }
        logScroll.post { logScroll.fullScroll(View.FOCUS_DOWN) }
    }

    private fun requestNotificationPermissionIfNeeded() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            if (ContextCompat.checkSelfPermission(this, Manifest.permission.POST_NOTIFICATIONS)
                != PackageManager.PERMISSION_GRANTED
            ) {
                ActivityCompat.requestPermissions(
                    this,
                    arrayOf(Manifest.permission.POST_NOTIFICATIONS),
                    100
                )
            }
        }
    }
}
