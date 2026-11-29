package com.rustyfin.server

import android.Manifest
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Color
import android.graphics.Typeface
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Environment
import android.provider.DocumentsContract
import android.provider.Settings
import android.view.Gravity
import android.view.View
import android.widget.Button
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import android.widget.Toast
import androidx.activity.result.contract.ActivityResultContracts
import androidx.appcompat.app.AppCompatActivity
import androidx.core.app.ActivityCompat
import androidx.core.content.ContextCompat

class MainActivity : AppCompatActivity() {

    private lateinit var statusText: TextView
    private lateinit var urlText: TextView
    private lateinit var mediaInput: EditText
    private lateinit var toggleButton: Button
    private lateinit var adminButton: Button
    private lateinit var permButton: Button
    private lateinit var logText: TextView
    private lateinit var logScroll: ScrollView

    private val pickFolderLauncher = registerForActivityResult(
        ActivityResultContracts.OpenDocumentTree()
    ) { uri ->
        if (uri == null) return@registerForActivityResult
        val path = treeUriToPath(uri)
        if (path == null) {
            Toast.makeText(this, "Não foi possível resolver o caminho dessa pasta.", Toast.LENGTH_SHORT).show()
            return@registerForActivityResult
        }

        val current = mediaInput.text.toString()
            .split(",")
            .map { it.trim() }
            .filter { it.isNotEmpty() }
            .toMutableList()

        if (!current.contains(path)) {
            current.add(path)
        }
        val updated = current.joinToString(",")
        mediaInput.setText(updated)
        getSharedPreferences(RustyfinService.PREFS_NAME, Context.MODE_PRIVATE)
            .edit()
            .putString(RustyfinService.KEY_MEDIA_DIRS, updated)
            .apply()

        Toast.makeText(this, "Pasta adicionada: $path", Toast.LENGTH_SHORT).show()

        if (RustyfinService.isRunning) {
            val restartIntent = Intent(this, RustyfinService::class.java).apply {
                action = RustyfinService.ACTION_RESTART
            }
            ContextCompat.startForegroundService(this, restartIntent)
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        val prefs = getSharedPreferences(RustyfinService.PREFS_NAME, Context.MODE_PRIVATE)
        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(Color.parseColor("#0F1115"))
            setPadding(48, 72, 48, 48)
        }

        val title = TextView(this).apply {
            text = "Rustyfin Server"
            textSize = 24f
            setTypeface(null, Typeface.BOLD)
            setTextColor(Color.WHITE)
        }

        statusText = TextView(this).apply {
            textSize = 15f
            setPadding(0, 12, 0, 4)
        }

        urlText = TextView(this).apply {
            textSize = 14f
            setTextColor(Color.parseColor("#9CA3AF"))
            setPadding(0, 0, 0, 20)
        }

        val mediaLabel = TextView(this).apply {
            text = "Pastas de mídia:"
            textSize = 13f
            setTextColor(Color.parseColor("#D1D5DB"))
            setPadding(0, 0, 0, 8)
        }

        mediaInput = EditText(this).apply {
            setText(prefs.getString(RustyfinService.KEY_MEDIA_DIRS, RustyfinService.DEFAULT_MEDIA_DIRS))
            setTextColor(Color.WHITE)
            setBackgroundColor(Color.parseColor("#1B1F27"))
            setPadding(24, 20, 24, 20)
            textSize = 13f
        }

        val pickerRow = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(0, 12, 0, 0)
        }

        val pickButton = Button(this).apply {
            text = "Escolher Pasta"
            setOnClickListener { pickFolderLauncher.launch(null) }
        }

        val clearButton = Button(this).apply {
            text = "Limpar"
            setOnClickListener {
                mediaInput.setText("")
                prefs.edit().putString(RustyfinService.KEY_MEDIA_DIRS, "").apply()
            }
        }

        pickerRow.addView(pickButton, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1.5f).apply {
            marginEnd = 12
        })
        pickerRow.addView(clearButton, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f).apply {
            marginStart = 12
        })

        val buttonRow = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(0, 20, 0, 12)
        }

        toggleButton = Button(this).apply {
            setOnClickListener {
                val dirs = mediaInput.text.toString().trim().ifEmpty { RustyfinService.DEFAULT_MEDIA_DIRS }
                mediaInput.setText(dirs)
                prefs.edit().putString(RustyfinService.KEY_MEDIA_DIRS, dirs).apply()

                val intent = Intent(this@MainActivity, RustyfinService::class.java)
                if (RustyfinService.isRunning) {
                    intent.action = RustyfinService.ACTION_STOP
                    startService(intent)
                } else {
                    intent.action = RustyfinService.ACTION_START
                    ContextCompat.startForegroundService(this@MainActivity, intent)
                }
            }
        }

        adminButton = Button(this).apply {
            text = "Abrir /admin"
            setOnClickListener {
                val url = if (RustyfinService.isRunning) "${RustyfinService.currentUrl}/admin" else "http://127.0.0.1:8097/admin"
                startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url)))
            }
        }

        buttonRow.addView(toggleButton, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f).apply {
            marginEnd = 12
        })
        buttonRow.addView(adminButton, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f).apply {
            marginStart = 12
        })

        permButton = Button(this).apply {
            text = "Permitir acesso aos arquivos"
            setOnClickListener {
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                    val intent = Intent(
                        Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION,
                        Uri.parse("package:$packageName")
                    )
                    startActivity(intent)
                }
            }
        }

        val logLabel = TextView(this).apply {
            text = "Logs do servidor:"
            textSize = 13f
            setTextColor(Color.parseColor("#D1D5DB"))
            setPadding(0, 16, 0, 8)
        }

        logText = TextView(this).apply {
            setTextColor(Color.parseColor("#D1FAE5"))
            textSize = 11f
            typeface = Typeface.MONOSPACE
            setPadding(20, 20, 20, 20)
        }

        logScroll = ScrollView(this).apply {
            setBackgroundColor(Color.parseColor("#111318"))
            addView(logText)
        }

        root.addView(title)
        root.addView(statusText)
        root.addView(urlText)
        root.addView(mediaLabel)
        root.addView(mediaInput)
        root.addView(pickerRow)
        root.addView(buttonRow)
        root.addView(permButton)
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
        RustyfinService.onStateChanged = { runOnUiThread { refreshUi() } }
        refreshUi()
    }

    override fun onPause() {
        RustyfinService.onStateChanged = null
        super.onPause()
    }

    private fun refreshUi() {
        val running = RustyfinService.isRunning
        statusText.text = if (running) "● Servidor ativo" else "○ Servidor parado"
        statusText.setTextColor(Color.parseColor(if (running) "#34D399" else "#F87171"))
        val ip = RustyfinService.detectLanIp()
        urlText.text = if (running) RustyfinService.currentUrl else "http://$ip:8097 (pronto para iniciar)"
        toggleButton.text = if (running) "Parar Servidor" else "Iniciar Servidor"
        adminButton.isEnabled = running

        val hasAllFiles = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            Environment.isExternalStorageManager()
        } else {
            true
        }
        permButton.visibility = if (hasAllFiles) View.GONE else View.VISIBLE

        logText.text = RustyfinService.getLogs().ifEmpty { "Aguardando inicialização..." }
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
