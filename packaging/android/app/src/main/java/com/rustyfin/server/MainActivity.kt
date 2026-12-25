package com.rustyfin.server

import android.Manifest
import android.animation.LayoutTransition
import android.animation.ObjectAnimator
import android.animation.ValueAnimator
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
import android.os.Handler
import android.os.Looper
import android.provider.DocumentsContract
import android.provider.Settings
import android.text.TextUtils
import android.view.Gravity
import android.view.HapticFeedbackConstants
import android.view.View
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import androidx.activity.result.contract.ActivityResultContracts
import androidx.core.app.ActivityCompat
import androidx.core.content.ContextCompat
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean

class MainActivity : TelaServidor() {

    private lateinit var urlText: TextView
    private lateinit var libsList: LinearLayout
    private lateinit var toggleButton: TextView
    private lateinit var adminButton: TextView
    private lateinit var permButton: TextView

    /** Pedido pendente ao abrir o seletor de pastas do Android. */
    private data class PedidoPasta(val biblioteca: Biblioteca, val substituir: Boolean)

    private var pedidoPendente: PedidoPasta? = null

    /** Executor único para chamadas ao painel local (`127.0.0.1:8097`). */
    private val executorPainel = Executors.newSingleThreadExecutor()

    private val handler = Handler(Looper.getMainLooper())
    private val buscando = AtomicBoolean(false)
    @Volatile private var ultimasBibliotecas: List<Biblioteca>? = null
    private val atualizarBibliotecas = object : Runnable {
        override fun run() {
            fetchLibrariesFromServer()
            handler.postDelayed(this, INTERVALO_MS)
        }
    }

    /** Estado já desenhado (as animações só rodam quando ele muda). */
    private var estadoNaTela: RustyfinService.Estado? = null
    private var pulso: ObjectAnimator? = null
    private var ultimoLog = ""

    private companion object {
        const val INTERVALO_MS = 5_000L
    }

    /** Sem nenhuma biblioteca no servidor: as duas que o app oferece criar. */
    private fun bibliotecasPadrao(): List<Biblioteca> = listOf(
        Biblioteca(getString(R.string.library_movies), "movies", emptyList()),
        Biblioteca(getString(R.string.library_shows), "tvshows", emptyList()),
    )

    private val pickFolderLauncher = registerForActivityResult(
        ActivityResultContracts.OpenDocumentTree()
    ) { uri ->
        val pedido = pedidoPendente
        pedidoPendente = null
        if (uri == null || pedido == null) return@registerForActivityResult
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
            toast(getString(R.string.start_server_to_apply, pedido.biblioteca.nome))
            return@registerForActivityResult
        }

        if (pedido.substituir && pedido.biblioteca.pastas.isNotEmpty()) {
            confirmar(
                titulo = R.string.confirm_replace_title,
                mensagem = getString(
                    R.string.confirm_replace_message,
                    pedido.biblioteca.nome,
                    pedido.biblioteca.pastas.size,
                    path
                ),
                acao = R.string.replace_folder
            ) {
                aplicarPasta(pedido.biblioteca, path, substituir = true)
            }
        } else {
            aplicarPasta(pedido.biblioteca, path, substituir = pedido.substituir)
        }
    }

    private fun aplicarPasta(alvo: Biblioteca, path: String, substituir: Boolean) {
        executorPainel.execute {
            try {
                PainelLocal.salvar(alvo, path, substituir)
                runOnUiThread {
                    toast(getString(R.string.library_path_set, alvo.nome, path))
                    ultimasBibliotecas = null
                    fetchLibrariesFromServer()
                }
            } catch (e: PainelLocal.Falha) {
                runOnUiThread {
                    if (e.codigo == 409) {
                        toast(getString(R.string.library_conflict, alvo.nome))
                    } else {
                        toast(getString(R.string.library_update_failed, alvo.nome))
                    }
                    ultimasBibliotecas = null
                    fetchLibrariesFromServer()
                }
            } catch (_: Exception) {
                runOnUiThread {
                    toast(getString(R.string.library_update_failed, alvo.nome))
                }
            }
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        WindowCompat.setDecorFitsSystemWindows(window, false)
        window.statusBarColor = Color.TRANSPARENT
        window.navigationBarColor = Color.TRANSPARENT

        val conteudo = pagina().apply {
            layoutTransition = LayoutTransition()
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

        conteudo.bloco(cabecalho)
        conteudo.bloco(cartaoServidor)
        conteudo.addView(permButton, LinearLayout.LayoutParams(-1, dp(48)).apply {
            bottomMargin = dp(14)
        })
        conteudo.bloco(cartaoBibliotecas)
        conteudo.bloco(cartaoLogs)

        val scroll = ScrollView(this).apply {
            setBackgroundColor(Color.parseColor(FUNDO))
            isFillViewport = true
            addView(conteudo)
        }

        ViewCompat.setOnApplyWindowInsetsListener(conteudo) { view, windowInsets ->
            val insets = windowInsets.getInsets(
                WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.ime()
            )
            view.setPadding(
                dp(18) + insets.left,
                dp(14) + insets.top,
                dp(18) + insets.right,
                dp(18) + insets.bottom
            )
            WindowInsetsCompat.CONSUMED
        }

        setContentView(scroll)
        animarEntrada(listOf(cabecalho, cartaoServidor, cartaoBibliotecas, cartaoLogs))
        requestNotificationPermissionIfNeeded()

        if (temAcessoAosArquivos() && RustyfinService.estado == RustyfinService.Estado.PARADO) {
            val startIntent = Intent(this, RustyfinService::class.java).apply {
                action = RustyfinService.ACTION_START
            }
            ContextCompat.startForegroundService(this, startIntent)
        }
    }

    override fun onDestroy() {
        executorPainel.shutdownNow()
        super.onDestroy()
    }

    // ---- Cartões específicos da tela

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
            setOnClickListener {
                it.performHapticFeedback(HapticFeedbackConstants.VIRTUAL_KEY)
                copiar(getString(R.string.address_label), text.toString())
                toast(getString(R.string.url_copied))
            }
        }
        cartao.addView(urlText)

        toggleButton = botao(getString(R.string.start_server), Estilo.PRIMARIO) {
            val intent = Intent(this@MainActivity, RustyfinService::class.java)
            when (RustyfinService.estado) {
                RustyfinService.Estado.ATIVO, RustyfinService.Estado.INICIANDO -> {
                    intent.action = RustyfinService.ACTION_STOP
                    startService(intent)
                }
                RustyfinService.Estado.PARADO -> {
                    intent.action = RustyfinService.ACTION_START
                    ContextCompat.startForegroundService(this@MainActivity, intent)
                }
                RustyfinService.Estado.PARANDO -> Unit
            }
        }
        adminButton = botao(getString(R.string.open_admin), Estilo.TONAL) {
            val url = if (RustyfinService.isRunning) {
                "${RustyfinService.currentUrl}/admin"
            } else {
                "${PainelLocal.LOCAL}/admin"
            }
            startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url)))
        }

        val botoes = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            addView(toggleButton, LinearLayout.LayoutParams(0, dp(48), 1.2f).apply {
                marginEnd = dp(10)
            })
            addView(adminButton, LinearLayout.LayoutParams(0, dp(48), 1f))
        }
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
        topo.addView(
            tituloDeCartao(getString(R.string.libraries_title)),
            LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f)
        )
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

    // ---- Bibliotecas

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
            val linha = libraryRow(b, semPasta)
            libsList.addView(
                linha,
                LinearLayout.LayoutParams(
                    LinearLayout.LayoutParams.MATCH_PARENT,
                    LinearLayout.LayoutParams.WRAP_CONTENT
                ).apply { if (i < bibliotecas.size - 1) bottomMargin = dp(8) }
            )
        }
    }

    private fun libraryRow(b: Biblioteca, semPasta: String): LinearLayout {
        val row = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            background = superficie(Color.parseColor(SUPERFICIE_2), dp(16).toFloat(), Color.parseColor(BORDA))
            setPadding(dp(14), dp(12), dp(14), dp(12))
        }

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
        nomeLinha.addView(
            TextView(this).apply {
                text = rotuloDoTipo(b.tipo)
                textSize = 10f
                setTypeface(null, Typeface.BOLD)
                setTextColor(Color.parseColor(LARANJA))
                background = superficie(Color.parseColor("#2A1A10"), dp(8).toFloat())
                setPadding(dp(7), dp(2), dp(7), dp(2))
            },
            LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.WRAP_CONTENT,
                LinearLayout.LayoutParams.WRAP_CONTENT
            ).apply { marginStart = dp(8) }
        )

        val pathView = TextView(this).apply {
            text = if (b.pastas.isEmpty()) semPasta else b.pastas.joinToString("\n")
            textSize = 11f
            typeface = Typeface.MONOSPACE
            setTextColor(Color.parseColor(TEXTO_SUAVE))
            setPadding(0, dp(4), 0, dp(10))
            maxLines = 4
            ellipsize = TextUtils.TruncateAt.MIDDLE
        }

        val acoes = if (b.pastas.isEmpty()) {
            linha(
                botao(getString(R.string.choose), Estilo.TONAL, compacto = true) {
                    pedidoPendente = PedidoPasta(b, substituir = false)
                    pickFolderLauncher.launch(null)
                }
            )
        } else {
            linha(
                botao(getString(R.string.add_folder), Estilo.TONAL, compacto = true) {
                    pedidoPendente = PedidoPasta(b, substituir = false)
                    pickFolderLauncher.launch(null)
                },
                botao(getString(R.string.replace_folder), Estilo.CONTORNO, compacto = true) {
                    pedidoPendente = PedidoPasta(b, substituir = true)
                    pickFolderLauncher.launch(null)
                }
            )
        }

        row.addView(nomeLinha)
        row.addView(pathView)
        row.addView(acoes)
        return row
    }

    /** Busca as bibliotecas e redesenha a lista só quando algo mudou. Não sobrepõe buscas. */
    private fun fetchLibrariesFromServer() {
        when (RustyfinService.estado) {
            RustyfinService.Estado.PARADO, RustyfinService.Estado.PARANDO -> {
                ultimasBibliotecas = null
                mostrarAviso(getString(R.string.server_stopped_paren))
                return
            }
            RustyfinService.Estado.INICIANDO -> {
                ultimasBibliotecas = null
                mostrarAviso(getString(R.string.server_starting_paren))
                return
            }
            RustyfinService.Estado.ATIVO -> Unit
        }

        if (!buscando.compareAndSet(false, true)) return
        executorPainel.execute {
            try {
                val bibliotecas = PainelLocal.bibliotecas().ifEmpty { bibliotecasPadrao() }
                if (bibliotecas != ultimasBibliotecas) {
                    runOnUiThread {
                        ultimasBibliotecas = bibliotecas
                        mostrarBibliotecas(bibliotecas)
                    }
                }
            } catch (_: Exception) {
                // Servidor pode estar reiniciando ou temporariamente ocupado; tenta no próximo ciclo.
            } finally {
                buscando.set(false)
            }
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
        var ultimoEstado = RustyfinService.estado
        RustyfinService.onStateChanged = {
            runOnUiThread {
                val agora = RustyfinService.estado
                refreshUi()
                if (agora != ultimoEstado) {
                    ultimasBibliotecas = null
                    fetchLibrariesFromServer()
                }
                ultimoEstado = agora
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
        estadoNaTela = null
        super.onPause()
    }

    private fun temAcessoAosArquivos(): Boolean =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) Environment.isExternalStorageManager() else true

    private fun refreshUi() {
        val estado = RustyfinService.estado
        if (estadoNaTela != estado) {
            mostrarEstado(estado, animar = estadoNaTela != null)
            estadoNaTela = estado
        }

        val ip = if (estado == RustyfinService.Estado.PARADO) {
            RustyfinService.detectLanIp()
        } else {
            RustyfinService.currentIp
        }
        urlText.text = when (estado) {
            RustyfinService.Estado.ATIVO, RustyfinService.Estado.INICIANDO -> RustyfinService.currentUrl
            RustyfinService.Estado.PARADO, RustyfinService.Estado.PARANDO ->
                getString(R.string.url_stopped, ip)
        }
        permButton.visibility = if (temAcessoAosArquivos()) View.GONE else View.VISIBLE

        val log = RustyfinService.getLogs().ifEmpty { getString(R.string.waiting_startup) }
        if (log != ultimoLog) {
            ultimoLog = log
            val noFim = logScroll.scrollY + logScroll.height >= logText.height - dp(48)
            logText.text = log
            if (noFim) logScroll.post { logScroll.fullScroll(View.FOCUS_DOWN) }
        }
    }

    /** Selo de status, botão principal e pulso do ponto, refletindo os 4 estados do serviço. */
    private fun mostrarEstado(estado: RustyfinService.Estado, animar: Boolean) {
        val (corHex, fundoHex, rotuloRes, pulsar) = when (estado) {
            RustyfinService.Estado.ATIVO -> Quad(VERDE, "#0F2A1B", R.string.status_running, true)
            RustyfinService.Estado.INICIANDO -> Quad(AMBAR, "#2A1E0A", R.string.status_starting, true)
            RustyfinService.Estado.PARANDO -> Quad(AMBAR, "#2A1E0A", R.string.status_stopping, false)
            RustyfinService.Estado.PARADO -> Quad(VERMELHO, "#2A1215", R.string.status_stopped, false)
        }

        val corStatus = Color.parseColor(corHex)
        val fundoStatus = Color.parseColor(fundoHex)
        statusText.text = getString(rotuloRes)
        statusText.setTextColor(corStatus)
        (statusDot.background as? GradientDrawable)?.setColor(corStatus)

        val pilula = statusPill.background as? GradientDrawable
            ?: superficie(fundoStatus, dp(999).toFloat()).also { statusPill.background = it }
        if (animar) {
            val corAnterior = pilula.color?.defaultColor ?: fundoStatus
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
        pulso = if (pulsar) {
            ObjectAnimator.ofFloat(statusDot, View.ALPHA, 1f, 0.25f).apply {
                duration = 900
                repeatCount = ValueAnimator.INFINITE
                repeatMode = ValueAnimator.REVERSE
                start()
            }
        } else {
            null
        }

        when (estado) {
            RustyfinService.Estado.PARADO -> {
                toggleButton.text = getString(R.string.start_server)
                aplicarEstilo(toggleButton, Estilo.PRIMARIO)
                toggleButton.habilitar(true)
            }
            RustyfinService.Estado.INICIANDO, RustyfinService.Estado.ATIVO -> {
                toggleButton.text = getString(R.string.stop_server)
                aplicarEstilo(toggleButton, Estilo.PRIMARIO, corPrimaria = Color.parseColor("#B91C1C"))
                toggleButton.habilitar(true)
            }
            RustyfinService.Estado.PARANDO -> {
                toggleButton.text = getString(R.string.stopping_server)
                aplicarEstilo(toggleButton, Estilo.TONAL)
                toggleButton.habilitar(false)
            }
        }

        adminButton.habilitar(estado == RustyfinService.Estado.ATIVO)
    }

    private data class Quad(val cor: String, val fundo: String, val rotulo: Int, val pulsar: Boolean)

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
