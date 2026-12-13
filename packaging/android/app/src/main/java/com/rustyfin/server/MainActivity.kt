package com.rustyfin.server

import android.Manifest
import android.animation.LayoutTransition
import android.animation.ObjectAnimator
import android.animation.ValueAnimator
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.res.ColorStateList
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.Drawable
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.RippleDrawable
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Environment
import android.os.Handler
import android.os.Looper
import android.provider.DocumentsContract
import android.provider.Settings
import android.text.TextUtils
import android.view.Gravity
import android.view.HapticFeedbackConstants
import android.view.MotionEvent
import android.view.View
import android.view.animation.DecelerateInterpolator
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
import java.util.concurrent.atomic.AtomicBoolean

class MainActivity : AppCompatActivity() {

    private lateinit var statusPill: LinearLayout
    private lateinit var statusDot: View
    private lateinit var statusText: TextView
    private lateinit var urlText: TextView
    private lateinit var libsList: LinearLayout
    private lateinit var toggleButton: TextView
    private lateinit var adminButton: TextView
    private lateinit var permButton: TextView
    private lateinit var logText: TextView
    private lateinit var logScroll: ScrollView

    /** Uma biblioteca do servidor (`/admin/api/folders`), achada pelo nome nas rotas de pastas. */
    private data class Biblioteca(val nome: String, val tipo: String, val pastas: List<String>)

    /** Sem nenhuma biblioteca no servidor: as duas que o app oferece criar. */
    private fun bibliotecasPadrao(): List<Biblioteca> = listOf(
        Biblioteca(getString(R.string.library_movies), "movies", emptyList()),
        Biblioteca(getString(R.string.library_shows), "tvshows", emptyList()),
    )

    private var pendingLibraryTarget: Biblioteca? = null

    /** A lista vem do servidor a cada [INTERVALO_MS] enquanto a tela está aberta, para mostrar as
     *  bibliotecas e pastas criadas ou mudadas no /admin (inclusive por outro aparelho). */
    private val handler = Handler(Looper.getMainLooper())
    private val buscando = AtomicBoolean(false)
    @Volatile private var ultimoJson: String? = null
    private val atualizarBibliotecas = object : Runnable {
        override fun run() {
            fetchLibrariesFromServer()
            handler.postDelayed(this, INTERVALO_MS)
        }
    }

    /** Estado já desenhado (as animações só rodam quando ele muda). */
    private var rodandoNaTela: Boolean? = null
    private var pulso: ObjectAnimator? = null
    private var ultimoLog = ""

    private companion object {
        const val INTERVALO_MS = 5_000L
        const val LINHAS_PARA_COPIAR = 100

        // Paleta escura do app.
        const val FUNDO = "#0A0C10"
        const val SUPERFICIE = "#12151C"
        const val SUPERFICIE_2 = "#181C26"
        const val BORDA = "#232A38"
        const val TEXTO = "#F1F5F9"
        const val TEXTO_SUAVE = "#94A3B8"
        const val LARANJA = "#F97316"
        const val ROSA = "#EC4899"
        const val VERDE = "#22C55E"
        const val VERMELHO = "#EF4444"
        const val AMBAR = "#F59E0B"
    }

    private val pickFolderLauncher = registerForActivityResult(
        ActivityResultContracts.OpenDocumentTree()
    ) { uri ->
        val targetLib = pendingLibraryTarget
        if (uri == null || targetLib == null) return@registerForActivityResult
        val path = treeUriToPath(uri)
        if (path == null) {
            toast(getString(R.string.folder_path_unresolved))
            return@registerForActivityResult
        }

        if (!RustyfinService.isRunning) {
            getSharedPreferences(RustyfinService.PREFS_NAME, Context.MODE_PRIVATE)
                .edit()
                .putString(RustyfinService.KEY_MEDIA_DIRS, path)
                .apply()
            toast(getString(R.string.start_server_to_apply, targetLib.nome))
            return@registerForActivityResult
        }

        Thread {
            val ok = updateLibraryPath(targetLib, path)
            runOnUiThread {
                if (ok) {
                    toast(getString(R.string.library_path_set, targetLib.nome, path))
                    ultimoJson = null
                    fetchLibrariesFromServer()
                } else {
                    toast(getString(R.string.library_update_failed, targetLib.nome))
                }
            }
        }.start()
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        WindowCompat.setDecorFitsSystemWindows(window, false)
        window.statusBarColor = Color.TRANSPARENT
        window.navigationBarColor = Color.TRANSPARENT

        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(Color.parseColor(FUNDO))
        }

        ViewCompat.setOnApplyWindowInsetsListener(root) { view, windowInsets ->
            val insets = windowInsets.getInsets(
                WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.ime()
            )
            view.setPadding(
                dp(18) + insets.left,
                dp(14) + insets.top,
                dp(18) + insets.right,
                dp(14) + insets.bottom
            )
            WindowInsetsCompat.CONSUMED
        }

        val cabecalho = montarCabecalho()
        val cartaoServidor = montarCartaoServidor()

        permButton = botao(getString(R.string.allow_file_access), Estilo.AVISO) {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                val intent = Intent(
                    Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION,
                    Uri.parse("package:$packageName")
                )
                startActivity(intent)
            }
        }

        val cartaoBibliotecas = montarCartaoBibliotecas()
        val cartaoLogs = montarCartaoLogs()

        val largura = LinearLayout.LayoutParams.MATCH_PARENT
        val altura = LinearLayout.LayoutParams.WRAP_CONTENT
        root.addView(cabecalho, LinearLayout.LayoutParams(largura, altura).apply {
            bottomMargin = dp(14)
        })
        root.addView(cartaoServidor, LinearLayout.LayoutParams(largura, altura).apply {
            bottomMargin = dp(12)
        })
        root.addView(permButton, LinearLayout.LayoutParams(largura, dp(48)).apply {
            bottomMargin = dp(12)
        })
        root.addView(cartaoBibliotecas, LinearLayout.LayoutParams(largura, altura).apply {
            bottomMargin = dp(12)
        })
        root.addView(cartaoLogs, LinearLayout.LayoutParams(largura, 0, 1f))
        root.layoutTransition = LayoutTransition()

        setContentView(root)
        animarEntrada(listOf(cabecalho, cartaoServidor, cartaoBibliotecas, cartaoLogs))
        requestNotificationPermissionIfNeeded()

        if (temAcessoAosArquivos() && !RustyfinService.isRunning) {
            val startIntent = Intent(this, RustyfinService::class.java).apply {
                action = RustyfinService.ACTION_START
            }
            ContextCompat.startForegroundService(this, startIntent)
        }
    }

    // ---- Montagem da tela

    private fun montarCabecalho(): View {
        val linha = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }
        val titulos = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        titulos.addView(TextView(this).apply {
            text = getString(R.string.app_name)
            textSize = 24f
            setTypeface(Typeface.create("sans-serif-medium", Typeface.BOLD))
            setTextColor(Color.parseColor(TEXTO))
            letterSpacing = -0.01f
        })
        titulos.addView(TextView(this).apply {
            text = versaoDoApp()
            textSize = 12f
            setTextColor(Color.parseColor(TEXTO_SUAVE))
        })

        statusDot = View(this).apply {
            background = GradientDrawable().apply {
                shape = GradientDrawable.OVAL
                setColor(Color.parseColor(VERMELHO))
            }
        }
        statusText = TextView(this).apply {
            textSize = 12f
            setTypeface(null, Typeface.BOLD)
            letterSpacing = 0.04f
        }
        statusPill = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(dp(12), dp(6), dp(14), dp(6))
            addView(statusDot, LinearLayout.LayoutParams(dp(8), dp(8)).apply { marginEnd = dp(8) })
            addView(statusText)
        }

        linha.addView(titulos, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
        linha.addView(statusPill)
        return linha
    }

    private fun montarCartaoServidor(): View {
        val cartao = cartao(destaque = true)
        cartao.addView(rotuloPequeno(getString(R.string.address_label)))
        urlText = TextView(this).apply {
            textSize = 19f
            typeface = Typeface.MONOSPACE
            setTextColor(Color.parseColor(TEXTO))
            setPadding(0, dp(4), 0, dp(14))
            maxLines = 1
            ellipsize = TextUtils.TruncateAt.END
            // Tocar no endereço copia (para colar no app da TV ou no navegador).
            setOnClickListener {
                it.performHapticFeedback(HapticFeedbackConstants.VIRTUAL_KEY)
                copiar(getString(R.string.address_label), text.toString())
                toast(getString(R.string.url_copied))
            }
        }
        cartao.addView(urlText)

        val botoes = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }
        toggleButton = botao(getString(R.string.start_server), Estilo.PRIMARIO) {
            val intent = Intent(this@MainActivity, RustyfinService::class.java)
            if (RustyfinService.isRunning) {
                intent.action = RustyfinService.ACTION_STOP
                startService(intent)
            } else {
                intent.action = RustyfinService.ACTION_START
                ContextCompat.startForegroundService(this@MainActivity, intent)
            }
        }
        adminButton = botao(getString(R.string.open_admin), Estilo.TONAL) {
            val url = if (RustyfinService.isRunning) {
                "${RustyfinService.currentUrl}/admin"
            } else {
                "http://127.0.0.1:8097/admin"
            }
            startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url)))
        }
        botoes.addView(toggleButton, LinearLayout.LayoutParams(0, dp(48), 1.2f).apply {
            marginEnd = dp(10)
        })
        botoes.addView(adminButton, LinearLayout.LayoutParams(0, dp(48), 1f))
        cartao.addView(botoes)
        return cartao
    }

    private fun montarCartaoBibliotecas(): View {
        val cartao = cartao()
        val topo = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(0, 0, 0, dp(12))
        }
        topo.addView(tituloDeCartao(getString(R.string.libraries_title)),
            LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
        topo.addView(rotuloPequeno(getString(R.string.libraries_hint)))
        cartao.addView(topo)

        libsList = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            layoutTransition = LayoutTransition().apply {
                enableTransitionType(LayoutTransition.CHANGING)
            }
        }
        cartao.addView(libsList)
        mostrarAviso(getString(R.string.loading))
        return cartao
    }

    private fun montarCartaoLogs(): View {
        val cartao = cartao()
        val topo = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(0, 0, 0, dp(10))
        }
        topo.addView(tituloDeCartao(getString(R.string.server_logs)),
            LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
        val copiarLogs = botao(getString(R.string.copy_logs), Estilo.CONTORNO, compacto = true) {
            copiarUltimasLinhas()
        }
        topo.addView(copiarLogs, LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.WRAP_CONTENT, dp(34)
        ))
        cartao.addView(topo)

        logText = TextView(this).apply {
            setTextColor(Color.parseColor("#A7F3D0"))
            textSize = 11f
            typeface = Typeface.MONOSPACE
            setLineSpacing(0f, 1.25f)
            setPadding(dp(12), dp(10), dp(12), dp(10))
            setTextIsSelectable(true)
        }
        logScroll = ScrollView(this).apply {
            background = superficie(Color.parseColor("#0C0F15"), dp(14).toFloat(), Color.parseColor(BORDA))
            isVerticalScrollBarEnabled = true
            isSmoothScrollingEnabled = true
            addView(logText)
        }
        cartao.addView(logScroll, LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, 0, 1f
        ))
        return cartao
    }

    // ---- Componentes visuais

    private enum class Estilo { PRIMARIO, TONAL, CONTORNO, AVISO }

    private fun dp(v: Int): Int = (v * resources.displayMetrics.density).toInt()

    private fun superficie(cor: Int, raio: Float, borda: Int? = null): GradientDrawable =
        GradientDrawable().apply {
            setColor(cor)
            cornerRadius = raio
            if (borda != null) setStroke(dp(1), borda)
        }

    /** Fundo com o efeito de toque (ripple) do sistema, recortado pelos cantos arredondados. */
    private fun comToque(fundo: Drawable, raio: Float): RippleDrawable {
        val mascara = superficie(Color.WHITE, raio)
        return RippleDrawable(ColorStateList.valueOf(Color.argb(56, 255, 255, 255)), fundo, mascara)
    }

    private fun cartao(destaque: Boolean = false): LinearLayout = LinearLayout(this).apply {
        orientation = LinearLayout.VERTICAL
        setPadding(dp(18), dp(16), dp(18), dp(16))
        val raio = dp(22).toFloat()
        background = if (destaque) {
            GradientDrawable(
                GradientDrawable.Orientation.TL_BR,
                intArrayOf(Color.parseColor("#1F1712"), Color.parseColor(SUPERFICIE))
            ).apply {
                cornerRadius = raio
                setStroke(dp(1), Color.parseColor("#3A2A1F"))
            }
        } else {
            superficie(Color.parseColor(SUPERFICIE), raio, Color.parseColor(BORDA))
        }
        elevation = dp(2).toFloat()
    }

    private fun tituloDeCartao(texto: String): TextView = TextView(this).apply {
        text = texto
        textSize = 15f
        setTypeface(Typeface.create("sans-serif-medium", Typeface.BOLD))
        setTextColor(Color.parseColor(TEXTO))
    }

    private fun rotuloPequeno(texto: String): TextView = TextView(this).apply {
        text = texto
        textSize = 11f
        letterSpacing = 0.03f
        setTextColor(Color.parseColor(TEXTO_SUAVE))
    }

    /** Botão leve (sem o estilo do tema), com ripple, leve encolhida ao tocar e vibração curta. */
    private fun botao(
        texto: String,
        estilo: Estilo,
        compacto: Boolean = false,
        aoTocar: () -> Unit
    ): TextView = TextView(this).apply {
        text = texto
        gravity = Gravity.CENTER
        textSize = if (compacto) 12f else 14f
        setTypeface(Typeface.create("sans-serif-medium", Typeface.BOLD))
        isClickable = true
        isFocusable = true
        maxLines = 1
        ellipsize = TextUtils.TruncateAt.END
        val h = if (compacto) dp(12) else dp(18)
        setPadding(h, 0, h, 0)
        aplicarEstilo(this, estilo)
        setOnClickListener {
            it.performHapticFeedback(HapticFeedbackConstants.VIRTUAL_KEY)
            aoTocar()
        }
        setOnTouchListener { v, evento ->
            when (evento.actionMasked) {
                MotionEvent.ACTION_DOWN ->
                    v.animate().scaleX(0.97f).scaleY(0.97f).setDuration(90).start()
                MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL ->
                    v.animate().scaleX(1f).scaleY(1f).setDuration(160).start()
            }
            false
        }
    }

    private fun aplicarEstilo(view: TextView, estilo: Estilo, corPrimaria: Int? = null) {
        val raio = dp(14).toFloat()
        val fundo: Drawable = when (estilo) {
            Estilo.PRIMARIO -> if (corPrimaria != null) {
                superficie(corPrimaria, raio)
            } else {
                GradientDrawable(
                    GradientDrawable.Orientation.LEFT_RIGHT,
                    intArrayOf(Color.parseColor(LARANJA), Color.parseColor(ROSA))
                ).apply { cornerRadius = raio }
            }
            Estilo.TONAL -> superficie(Color.parseColor(SUPERFICIE_2), raio, Color.parseColor(BORDA))
            Estilo.CONTORNO -> superficie(Color.TRANSPARENT, raio, Color.parseColor("#334155"))
            Estilo.AVISO -> superficie(Color.parseColor("#2A1E0A"), raio, Color.parseColor(AMBAR))
        }
        view.background = comToque(fundo, raio)
        view.setTextColor(
            when (estilo) {
                Estilo.AVISO -> Color.parseColor(AMBAR)
                Estilo.CONTORNO -> Color.parseColor("#CBD5E1")
                else -> Color.WHITE
            }
        )
    }

    /** Os cartões sobem e aparecem um depois do outro. */
    private fun animarEntrada(views: List<View>) {
        views.forEachIndexed { i, v ->
            v.alpha = 0f
            v.translationY = dp(18).toFloat()
            v.animate()
                .alpha(1f)
                .translationY(0f)
                .setStartDelay(70L * i)
                .setDuration(380)
                .setInterpolator(DecelerateInterpolator(2f))
                .start()
        }
    }

    private fun toast(texto: String) {
        Toast.makeText(this, texto, Toast.LENGTH_SHORT).show()
    }

    private fun copiar(rotulo: String, texto: String) {
        val clipboard = getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
        clipboard.setPrimaryClip(ClipData.newPlainText(rotulo, texto))
    }

    /** Copia as últimas [LINHAS_PARA_COPIAR] linhas do log (para colar numa conversa ou num relato de erro). */
    private fun copiarUltimasLinhas() {
        val linhas = RustyfinService.getLogs().lines().filter { it.isNotBlank() }.takeLast(LINHAS_PARA_COPIAR)
        if (linhas.isEmpty()) {
            toast(getString(R.string.logs_empty))
            return
        }
        copiar(getString(R.string.server_logs), linhas.joinToString("\n"))
        toast(getString(R.string.logs_copied, linhas.size))
    }

    private fun versaoDoApp(): String = try {
        "v" + (packageManager.getPackageInfo(packageName, 0).versionName ?: "")
    } catch (_: Exception) {
        ""
    }

    // ---- Bibliotecas

    /** Uma linha de texto no lugar da lista (carregando, servidor parado). */
    private fun mostrarAviso(texto: String) {
        libsList.removeAllViews()
        libsList.addView(TextView(this).apply {
            text = texto
            textSize = 12f
            setTextColor(Color.parseColor(TEXTO_SUAVE))
            setPadding(dp(2), dp(4), 0, dp(4))
        })
    }

    private fun rotuloDoTipo(tipo: String): String = when (tipo) {
        "movies" -> getString(R.string.type_movies)
        "tvshows" -> getString(R.string.type_tvshows)
        "anime" -> getString(R.string.type_anime)
        else -> tipo
    }

    private fun mostrarBibliotecas(bibliotecas: List<Biblioteca>) {
        libsList.removeAllViews()
        val semPasta = getString(R.string.no_folder)
        bibliotecas.forEachIndexed { i, b ->
            val linha = libraryRow(b) {
                pendingLibraryTarget = b
                pickFolderLauncher.launch(null)
            }
            linha.findViewWithTag<TextView>("pasta").text =
                if (b.pastas.isEmpty()) semPasta else b.pastas.joinToString(", ")
            libsList.addView(linha, LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                LinearLayout.LayoutParams.WRAP_CONTENT
            ).apply { if (i < bibliotecas.size - 1) bottomMargin = dp(8) })
        }
    }

    private fun libraryRow(b: Biblioteca, onPick: () -> Unit): LinearLayout {
        val row = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            background = superficie(Color.parseColor(SUPERFICIE_2), dp(16).toFloat(), Color.parseColor(BORDA))
            setPadding(dp(14), dp(10), dp(10), dp(10))
        }
        val info = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }

        val nomeLinha = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }
        nomeLinha.addView(TextView(this).apply {
            text = b.nome
            textSize = 14f
            setTypeface(Typeface.create("sans-serif-medium", Typeface.BOLD))
            setTextColor(Color.parseColor(TEXTO))
            maxLines = 1
            ellipsize = TextUtils.TruncateAt.END
        })
        nomeLinha.addView(TextView(this).apply {
            text = rotuloDoTipo(b.tipo)
            textSize = 10f
            setTypeface(null, Typeface.BOLD)
            setTextColor(Color.parseColor(LARANJA))
            background = superficie(Color.parseColor("#2A1A10"), dp(8).toFloat())
            setPadding(dp(7), dp(2), dp(7), dp(2))
        }, LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT
        ).apply { marginStart = dp(8) })

        val pathView = TextView(this).apply {
            tag = "pasta"
            textSize = 11f
            typeface = Typeface.MONOSPACE
            setTextColor(Color.parseColor(TEXTO_SUAVE))
            setPadding(0, dp(3), 0, 0)
            maxLines = 2
            ellipsize = TextUtils.TruncateAt.MIDDLE
        }

        info.addView(nomeLinha)
        info.addView(pathView)

        val pickBtn = botao(getString(R.string.choose), Estilo.TONAL, compacto = true, aoTocar = onPick)

        row.addView(info, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f).apply {
            marginEnd = dp(8)
        })
        row.addView(pickBtn, LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, dp(36)))
        return row
    }

    private fun lerBibliotecas(json: String): List<Biblioteca> {
        val arr = JSONArray(json)
        return (0 until arr.length()).map { i ->
            val obj = arr.getJSONObject(i)
            val locs = obj.optJSONArray("Locations")
            val pastas = if (locs == null) emptyList<String>() else (0 until locs.length()).map { locs.getString(it) }
            // `RustyfinType` traz o tipo de verdade (como "anime"); `CollectionType` é o que os apps conhecem.
            val tipo = obj.optString("RustyfinType").ifEmpty { obj.optString("CollectionType", "movies") }
            Biblioteca(obj.optString("Name"), tipo, pastas)
        }
    }

    /** Busca as bibliotecas e redesenha a lista só quando algo mudou. Não sobrepõe buscas. */
    private fun fetchLibrariesFromServer() {
        if (!RustyfinService.isRunning) {
            ultimoJson = null
            mostrarAviso(getString(R.string.server_stopped_paren))
            return
        }
        if (!buscando.compareAndSet(false, true)) return
        // Logo depois de o servidor subir, ele pode demorar a responder: tenta mais vezes na primeira carga.
        val tentativas = if (ultimoJson == null) 8 else 1
        Thread {
            try {
                var json: String? = null
                for (attempt in 0 until tentativas) {
                    json = try {
                        httpRequest("GET", "http://127.0.0.1:8097/admin/api/folders")
                    } catch (_: Exception) {
                        null
                    }
                    if (json != null) break
                    Thread.sleep(400)
                }
                val resposta = json
                if (resposta != null && resposta != ultimoJson) {
                    val bibliotecas = lerBibliotecas(resposta).ifEmpty { bibliotecasPadrao() }
                    runOnUiThread {
                        ultimoJson = resposta
                        mostrarBibliotecas(bibliotecas)
                    }
                }
            } catch (_: Exception) {
            } finally {
                buscando.set(false)
            }
        }.start()
    }

    /** Troca as pastas da biblioteca por `newPath` (criando a biblioteca se ela não existir mais). */
    private fun updateLibraryPath(biblioteca: Biblioteca, newPath: String): Boolean {
        return try {
            val json = httpRequest("GET", "http://127.0.0.1:8097/admin/api/folders") ?: return false
            val atual = lerBibliotecas(json).firstOrNull { it.nome == biblioteca.nome }
            val encLib = URLEncoder.encode(biblioteca.nome, "UTF-8")
            if (atual == null) {
                val encTipo = URLEncoder.encode(biblioteca.tipo, "UTF-8")
                httpRequest("POST", "http://127.0.0.1:8097/admin/api/folders?collectionType=$encTipo&name=$encLib")
            } else {
                for (oldPath in atual.pastas) {
                    if (oldPath != newPath) {
                        val encOld = URLEncoder.encode(oldPath, "UTF-8")
                        httpRequest("DELETE", "http://127.0.0.1:8097/admin/api/folders/paths?name=$encLib&path=$encOld")
                    }
                }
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

    // ---- Ciclo de vida e estado

    override fun onResume() {
        super.onResume()
        var wasRunning = RustyfinService.isRunning
        RustyfinService.onStateChanged = {
            runOnUiThread {
                val nowRunning = RustyfinService.isRunning
                refreshUi()
                if (nowRunning != wasRunning) {
                    ultimoJson = null
                    fetchLibrariesFromServer()
                }
                wasRunning = nowRunning
            }
        }
        refreshUi()
        handler.removeCallbacks(atualizarBibliotecas)
        handler.post(atualizarBibliotecas)
    }

    override fun onPause() {
        RustyfinService.onStateChanged = null
        handler.removeCallbacks(atualizarBibliotecas)
        pulso?.cancel()
        pulso = null
        rodandoNaTela = null
        super.onPause()
    }

    private fun temAcessoAosArquivos(): Boolean =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) Environment.isExternalStorageManager() else true

    private fun refreshUi() {
        val running = RustyfinService.isRunning
        if (rodandoNaTela != running) {
            mostrarEstado(running, animar = rodandoNaTela != null)
            rodandoNaTela = running
        }

        val ip = RustyfinService.detectLanIp()
        urlText.text = if (running) RustyfinService.currentUrl else getString(R.string.url_stopped, ip)
        permButton.visibility = if (temAcessoAosArquivos()) View.GONE else View.VISIBLE

        val log = RustyfinService.getLogs().ifEmpty { getString(R.string.waiting_startup) }
        if (log != ultimoLog) {
            ultimoLog = log
            // Só acompanha o fim do log se o usuário não estiver lendo mais acima.
            val noFim = logScroll.scrollY + logScroll.height >= logText.height - dp(48)
            logText.text = log
            if (noFim) logScroll.post { logScroll.fullScroll(View.FOCUS_DOWN) }
        }
    }

    /** Selo de status, botão principal e pulso do ponto verde, com transição de cor. */
    private fun mostrarEstado(running: Boolean, animar: Boolean) {
        val corStatus = Color.parseColor(if (running) VERDE else VERMELHO)
        val fundoStatus = Color.parseColor(if (running) "#0F2A1B" else "#2A1215")
        statusText.text = getString(if (running) R.string.status_running else R.string.status_stopped)
        statusText.setTextColor(corStatus)
        (statusDot.background as? GradientDrawable)?.setColor(corStatus)
        val pilula = statusPill.background as? GradientDrawable
            ?: superficie(fundoStatus, dp(999).toFloat()).also { statusPill.background = it }
        val corAnterior = Color.parseColor(if (running) "#2A1215" else "#0F2A1B")
        if (animar) {
            ValueAnimator.ofArgb(corAnterior, fundoStatus).apply {
                duration = 300
                addUpdateListener { pilula.setColor(it.animatedValue as Int) }
                start()
            }
        } else {
            pilula.setColor(fundoStatus)
        }

        pulso?.cancel()
        statusDot.alpha = 1f
        pulso = if (running) {
            ObjectAnimator.ofFloat(statusDot, View.ALPHA, 1f, 0.25f).apply {
                duration = 900
                repeatCount = ValueAnimator.INFINITE
                repeatMode = ValueAnimator.REVERSE
                start()
            }
        } else {
            null
        }

        toggleButton.text = getString(if (running) R.string.stop_server else R.string.start_server)
        aplicarEstilo(
            toggleButton,
            Estilo.PRIMARIO,
            corPrimaria = if (running) Color.parseColor("#B91C1C") else null
        )
        adminButton.isEnabled = running
        adminButton.animate().alpha(if (running) 1f else 0.45f).setDuration(200).start()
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
