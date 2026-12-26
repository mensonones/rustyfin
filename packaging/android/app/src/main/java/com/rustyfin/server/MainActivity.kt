package com.rustyfin.server

import android.Manifest
import android.animation.ObjectAnimator
import android.animation.ValueAnimator
import android.content.ClipData
import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.res.ColorStateList
import android.graphics.Color
import android.graphics.drawable.GradientDrawable
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Environment
import android.os.Handler
import android.os.Looper
import android.os.PersistableBundle
import android.provider.DocumentsContract
import android.view.View
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.ScrollView
import androidx.activity.result.contract.ActivityResultContracts
import androidx.core.app.ActivityCompat
import androidx.core.content.ContextCompat
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import com.google.android.material.bottomnavigation.BottomNavigationView
import com.google.android.material.dialog.MaterialAlertDialogBuilder
import com.google.android.material.navigation.NavigationBarView
import org.json.JSONObject
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean

class MainActivity : TelaServidor() {

    private lateinit var abaInicio: AbaInicio
    private lateinit var abaBibliotecas: AbaBibliotecas
    private lateinit var abaSessoes: AbaSessoes
    private lateinit var abaConfiguracoes: AbaConfiguracoes
    private lateinit var scrollConteudo: ScrollView
    private lateinit var barraNavegacao: BottomNavigationView

    private var abaAtual: Int = R.id.nav_home

    /** Pedido pendente ao abrir o seletor de pastas do Android. */
    private data class PedidoPasta(val biblioteca: Biblioteca, val substituir: Boolean)

    private var pedidoPendente: PedidoPasta? = null

    /** Executor único para chamadas ao painel local (`127.0.0.1:8097`). */
    private val executorPainel = Executors.newSingleThreadExecutor()

    private val handler = Handler(Looper.getMainLooper())
    private val buscando = AtomicBoolean(false)

    @Volatile private var ultimoStatus: StatusServidor? = null
    @Volatile private var ultimasBibliotecas: List<Biblioteca>? = null
    @Volatile private var ultimasSessoes: List<SessaoCliente>? = null
    @Volatile private var ultimaConfig: ConfigServidor? = null
    @Volatile private var ultimosUsuarios: List<UsuarioResumo>? = null

    private val atualizarDados = object : Runnable {
        override fun run() {
            carregarDadosAbaAtiva()
            handler.postDelayed(this, INTERVALO_MS)
        }
    }

    /** Estado já desenhado (as animações só rodam quando ele muda). */
    private var estadoNaTela: RustyfinService.Estado? = null
    private var pulso: ObjectAnimator? = null
    private var ultimoLog = ""

    private companion object {
        const val INTERVALO_MS = 5_000L
        const val CHAVE_ABA = "aba_atual"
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

    private val pickWebDirLauncher = registerForActivityResult(
        ActivityResultContracts.OpenDocumentTree()
    ) { uri ->
        if (uri == null) return@registerForActivityResult
        val path = treeUriToPath(uri)
        if (path == null) {
            toast(getString(R.string.folder_path_unresolved))
            return@registerForActivityResult
        }
        if (!java.io.File(path, "index.html").isFile) {
            toast(getString(R.string.jellyfin_web_invalid))
            return@registerForActivityResult
        }
        RustyfinService.salvarWebDir(this, path)
        aplicarCompatibilidadeEReiniciar(getString(R.string.jellyfin_web_set))
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        WindowCompat.setDecorFitsSystemWindows(window, false)
        RustyfinService.salvarModo(this, RustyfinService.lerModoSalvo(this))
        PainelLocal.senha = SegredoPainel.obter(this)
        abaAtual = savedInstanceState?.getInt(CHAVE_ABA, R.id.nav_home) ?: R.id.nav_home

        val cabecalho = montarCabecalho()

        abaInicio = AbaInicio(
            tela = this,
            aoAlternarServidor = ::alternarServidor,
            aoAbrirAdmin = ::abrirAdmin,
            aoAbrirWeb = ::abrirJellyfinWeb
        )
        abaBibliotecas = AbaBibliotecas(
            tela = this,
            aoEscolherPasta = { lib, substituir ->
                pedidoPendente = PedidoPasta(lib, substituir)
                pickFolderLauncher.launch(null)
            },
            aoRemoverPasta = ::removerPasta,
            aoCriarBiblioteca = ::criarBiblioteca,
            aoVarrerAgora = ::varrerAgora
        )
        abaSessoes = AbaSessoes(
            tela = this,
            aoRevogarSessao = ::revogarSessao,
            aoRevogarTodas = ::revogarTodasSessoes
        )
        abaConfiguracoes = AbaConfiguracoes(
            tela = this,
            aoSelecionarModo = ::selecionarModoEnergia,
            aoSelecionarEncoder = { encoder ->
                if (encoder != RustyfinService.lerVideoEncoder(this)) {
                    RustyfinService.salvarVideoEncoder(this, encoder)
                    aplicarCompatibilidadeEReiniciar(getString(R.string.hw_accel_saved))
                }
            },
            aoEscolherPastaWeb = { pickWebDirLauncher.launch(null) },
            aoLimparPastaWeb = {
                RustyfinService.salvarWebDir(this, "")
                aplicarCompatibilidadeEReiniciar(getString(R.string.jellyfin_web_cleared))
            },
            aoEscolherVersaoCompat = { versao ->
                RustyfinService.salvarVersaoJellyfin(this, versao)
                aplicarCompatibilidadeEReiniciar(getString(R.string.compat_saved))
            },
            aoTestarDiagnostico = ::executarDiagnostico,
            aoSalvarConfig = ::salvarConfiguracoes,
            aoAbrirAdmin = ::abrirAdmin
        )

        val containerAbas = FrameLayout(this).apply {
            addView(abaInicio.root)
            addView(abaBibliotecas.root)
            addView(abaSessoes.root)
            addView(abaConfiguracoes.root)
        }

        scrollConteudo = ScrollView(this).apply {
            isFillViewport = true
            addView(containerAbas)
        }

        barraNavegacao = BottomNavigationView(this).apply {
            inflateMenu(R.menu.bottom_nav)
            labelVisibilityMode = NavigationBarView.LABEL_VISIBILITY_LABELED
            setBackgroundColor(Color.parseColor(SUPERFICIE))
            val estados = arrayOf(
                intArrayOf(android.R.attr.state_checked),
                intArrayOf(-android.R.attr.state_checked)
            )
            val cores = intArrayOf(Color.parseColor(LARANJA), Color.parseColor(TEXTO_SUAVE))
            itemIconTintList = ColorStateList(estados, cores)
            itemTextColor = ColorStateList(estados, cores)
            itemActiveIndicatorColor = ColorStateList.valueOf(Color.parseColor("#2A1A10"))
            setOnItemSelectedListener { item ->
                selecionarAba(item.itemId)
                true
            }
        }

        val cabecalhoContainer = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            addView(cabecalho)
        }

        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(Color.parseColor(FUNDO))
            addView(cabecalhoContainer, LinearLayout.LayoutParams(-1, -2))
            addView(scrollConteudo, LinearLayout.LayoutParams(-1, 0, 1f))
            addView(barraNavegacao, LinearLayout.LayoutParams(-1, -2))
        }

        ViewCompat.setOnApplyWindowInsetsListener(root) { _, windowInsets ->
            val insets = windowInsets.getInsets(
                WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.ime()
            )
            cabecalhoContainer.setPadding(
                dp(18) + insets.left,
                dp(14) + insets.top,
                dp(18) + insets.right,
                dp(10)
            )
            containerAbas.setPadding(
                dp(18) + insets.left,
                dp(4),
                dp(18) + insets.right,
                dp(18)
            )
            barraNavegacao.setPadding(insets.left, 0, insets.right, insets.bottom)
            WindowInsetsCompat.CONSUMED
        }

        setContentView(root)
        barraNavegacao.selectedItemId = abaAtual
        selecionarAba(abaAtual)
        animarEntrada(listOf(cabecalho, scrollConteudo))
        requestNotificationPermissionIfNeeded()

        if (temAcessoAosArquivos() && RustyfinService.estado == RustyfinService.Estado.PARADO) {
            val startIntent = Intent(this, RustyfinService::class.java).apply {
                action = RustyfinService.ACTION_START
            }
            ContextCompat.startForegroundService(this, startIntent)
        }
    }

    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        outState.putInt(CHAVE_ABA, abaAtual)
    }

    override fun onDestroy() {
        executorPainel.shutdownNow()
        super.onDestroy()
    }

    private fun selecionarAba(id: Int) {
        abaAtual = id
        abaInicio.root.visibility = if (id == R.id.nav_home) View.VISIBLE else View.GONE
        abaBibliotecas.root.visibility = if (id == R.id.nav_libraries) View.VISIBLE else View.GONE
        abaSessoes.root.visibility = if (id == R.id.nav_sessions) View.VISIBLE else View.GONE
        abaConfiguracoes.root.visibility = if (id == R.id.nav_settings) View.VISIBLE else View.GONE
        scrollConteudo.scrollTo(0, 0)
        refreshUi()
        carregarDadosAbaAtiva()
    }

    // ---- Ações de controle

    private fun alternarServidor() {
        val intent = Intent(this, RustyfinService::class.java)
        when (RustyfinService.estado) {
            RustyfinService.Estado.ATIVO, RustyfinService.Estado.INICIANDO -> {
                intent.action = RustyfinService.ACTION_STOP
                startService(intent)
            }
            RustyfinService.Estado.PARADO -> {
                intent.action = RustyfinService.ACTION_START
                ContextCompat.startForegroundService(this, intent)
            }
            RustyfinService.Estado.PARANDO -> Unit
        }
    }

    private fun abrirAdmin() {
        val url = if (RustyfinService.isRunning) {
            "${RustyfinService.currentUrl}/admin"
        } else {
            "${PainelLocal.LOCAL}/admin"
        }
        mostrarSenhaDoPainel(Uri.parse(url))
    }

    /** O navegador pede usuário e senha: mostra a senha deste aparelho antes de abrir o painel. */
    private fun mostrarSenhaDoPainel(url: Uri) {
        val senha = SegredoPainel.obter(this)
        MaterialAlertDialogBuilder(this)
            .setTitle(R.string.panel_password_title)
            .setMessage(getString(R.string.panel_password_message, senha))
            .setNegativeButton(android.R.string.cancel, null)
            .setNeutralButton(R.string.panel_password_copy) { _, _ ->
                val clipe = ClipData.newPlainText("Rustyfin", senha)
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                    clipe.description.extras = PersistableBundle().apply {
                        putBoolean(ClipDescription.EXTRA_IS_SENSITIVE, true)
                    }
                }
                getSystemService(ClipboardManager::class.java).setPrimaryClip(clipe)
                startActivity(Intent(Intent.ACTION_VIEW, url))
            }
            .setPositiveButton(R.string.open_admin) { _, _ -> startActivity(Intent(Intent.ACTION_VIEW, url)) }
            .show()
    }

    private fun abrirJellyfinWeb() {
        val url = "${RustyfinService.currentUrl}/web/"
        startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url)))
    }

    private fun aplicarCompatibilidadeEReiniciar(mensagemParado: String) {
        if (RustyfinService.estado != RustyfinService.Estado.PARADO) {
            toast(getString(R.string.compat_saved_restart))
            val intent = Intent(this, RustyfinService::class.java).apply {
                action = RustyfinService.ACTION_RESTART
            }
            ContextCompat.startForegroundService(this, intent)
        } else {
            toast(mensagemParado)
        }
        refreshUi()
    }

    private fun executarDiagnostico() {
        abaConfiguracoes.mostrarDiagnosticoExecutando()
        val ipLan = RustyfinService.currentIp
        val temWeb = RustyfinService.temJellyfinWeb(this)
        Thread {
            val resultados = DiagnosticoRede.executar(ipLan, RustyfinService.PORTA, temWeb)
            runOnUiThread { abaConfiguracoes.mostrarResultadosDiagnostico(resultados) }
        }.start()
    }

    private fun aplicarPasta(alvo: Biblioteca, path: String, substituir: Boolean) {
        executorPainel.execute {
            try {
                PainelLocal.salvar(alvo, path, substituir)
                runOnUiThread {
                    toast(getString(R.string.library_path_set, alvo.nome, path))
                    ultimasBibliotecas = null
                    carregarDadosAbaAtiva()
                }
            } catch (e: PainelLocal.Falha) {
                runOnUiThread {
                    if (e.codigo == 409) {
                        toast(getString(R.string.library_conflict, alvo.nome))
                    } else {
                        toast(getString(R.string.library_update_failed, alvo.nome))
                    }
                    ultimasBibliotecas = null
                    carregarDadosAbaAtiva()
                }
            } catch (_: Exception) {
                runOnUiThread { toast(getString(R.string.library_update_failed, alvo.nome)) }
            }
        }
    }

    private fun removerPasta(alvo: Biblioteca, caminho: String) {
        executorPainel.execute {
            try {
                PainelLocal.removerPasta(alvo.nome, caminho)
                runOnUiThread {
                    toast(getString(R.string.folder_removed))
                    ultimasBibliotecas = null
                    carregarDadosAbaAtiva()
                }
            } catch (_: Exception) {
                runOnUiThread { toast(getString(R.string.library_update_failed, alvo.nome)) }
            }
        }
    }

    private fun criarBiblioteca(nome: String, tipo: String) {
        executorPainel.execute {
            try {
                PainelLocal.criarBiblioteca(nome, tipo)
                runOnUiThread {
                    toast(getString(R.string.library_created, nome))
                    ultimasBibliotecas = null
                    carregarDadosAbaAtiva()
                }
            } catch (_: Exception) {
                runOnUiThread { toast(getString(R.string.library_create_failed)) }
            }
        }
    }

    private fun varrerAgora() {
        executorPainel.execute {
            try {
                PainelLocal.varrerAgora()
                runOnUiThread {
                    toast(getString(R.string.scan_started))
                    carregarDadosAbaAtiva()
                }
            } catch (_: Exception) {
                runOnUiThread { toast(getString(R.string.library_update_failed, getString(R.string.libraries_title))) }
            }
        }
    }

    private fun revogarSessao(id: Long) {
        executorPainel.execute {
            try {
                PainelLocal.revogarSessao(id)
                runOnUiThread {
                    toast(getString(R.string.session_revoked))
                    ultimasSessoes = null
                    carregarDadosAbaAtiva()
                }
            } catch (_: Exception) {
            }
        }
    }

    private fun revogarTodasSessoes() {
        executorPainel.execute {
            try {
                PainelLocal.revogarTodasSessoes()
                runOnUiThread {
                    toast(getString(R.string.sessions_all_revoked))
                    ultimasSessoes = null
                    carregarDadosAbaAtiva()
                }
            } catch (_: Exception) {
            }
        }
    }

    private fun selecionarModoEnergia(modo: ModoEnergia) {
        RustyfinService.salvarModo(this, modo)
        if (RustyfinService.estado != RustyfinService.Estado.PARADO) {
            val intent = Intent(this, RustyfinService::class.java).apply {
                action = RustyfinService.ACTION_APLICAR_MODO
                putExtra(RustyfinService.EXTRA_MODO, modo.id)
            }
            startService(intent)
        }
        val nome = getString(
            when (modo) {
                ModoEnergia.ECONOMICO -> R.string.mode_eco
                ModoEnergia.EQUILIBRADO -> R.string.mode_balanced
                ModoEnergia.DESEMPENHO -> R.string.mode_performance
            }
        )
        toast(getString(R.string.mode_applied, nome))
        refreshUi()
    }

    private fun salvarConfiguracoes(payload: JSONObject) {
        executorPainel.execute {
            try {
                PainelLocal.salvarConfiguracoes(payload)
                runOnUiThread {
                    toast(getString(R.string.settings_saved))
                    ultimaConfig = null
                    carregarDadosAbaAtiva()
                }
            } catch (_: Exception) {
                runOnUiThread { toast(getString(R.string.settings_save_failed)) }
            }
        }
    }

    // ---- Carga de dados por aba

    private fun carregarDadosAbaAtiva() {
        when (RustyfinService.estado) {
            RustyfinService.Estado.PARADO, RustyfinService.Estado.PARANDO -> {
                limparCache()
                val msg = getString(R.string.server_stopped_paren)
                abaBibliotecas.mostrarAviso(msg)
                abaSessoes.mostrarAviso(msg)
                refreshUi()
                return
            }
            RustyfinService.Estado.INICIANDO -> {
                limparCache()
                val msg = getString(R.string.server_starting_paren)
                abaBibliotecas.mostrarAviso(msg)
                abaSessoes.mostrarAviso(msg)
                refreshUi()
                return
            }
            RustyfinService.Estado.ATIVO -> Unit
        }

        if (!buscando.compareAndSet(false, true)) return
        val aba = abaAtual
        executorPainel.execute {
            try {
                val status = runCatching { PainelLocal.status() }.getOrNull()
                if (status != null) ultimoStatus = status

                when (aba) {
                    R.id.nav_libraries -> {
                        val libs = PainelLocal.bibliotecas().ifEmpty { bibliotecasPadrao() }
                        if (libs != ultimasBibliotecas) {
                            ultimasBibliotecas = libs
                            runOnUiThread { abaBibliotecas.mostrarBibliotecas(libs) }
                        }
                    }
                    R.id.nav_sessions -> {
                        val sessoes = PainelLocal.sessoes()
                        if (sessoes != ultimasSessoes) {
                            ultimasSessoes = sessoes
                            runOnUiThread { abaSessoes.mostrarSessoes(sessoes) }
                        }
                    }
                    R.id.nav_settings -> {
                        ultimaConfig = runCatching { PainelLocal.configuracoes() }.getOrNull()
                        ultimosUsuarios = runCatching { PainelLocal.usuarios() }.getOrNull()
                    }
                }
                runOnUiThread { refreshUi() }
            } catch (_: Exception) {
            } finally {
                buscando.set(false)
            }
        }
    }

    private fun limparCache() {
        ultimoStatus = null
        ultimasBibliotecas = null
        ultimasSessoes = null
        ultimaConfig = null
        ultimosUsuarios = null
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
                    limparCache()
                    carregarDadosAbaAtiva()
                }
                ultimoEstado = agora
            }
        }
        refreshUi()
        handler.removeCallbacks(atualizarDados)
        handler.post(atualizarDados)
    }

    override fun onPause() {
        RustyfinService.onStateChanged = null
        handler.removeCallbacks(atualizarDados)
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
            mostrarEstadoCabecalho(estado, animar = estadoNaTela != null)
            estadoNaTela = estado
        }

        val ativo = estado == RustyfinService.Estado.ATIVO
        val status = ultimoStatus

        abaInicio.atualizarEstado(estado, temAcessoAosArquivos(), status)
        abaBibliotecas.atualizarControles(ativo, status?.scanAtivo == true)
        abaSessoes.atualizarResumo(status)
        abaConfiguracoes.atualizar(ativo, ultimaConfig, ultimosUsuarios, status)

        val log = RustyfinService.getLogs().ifEmpty { getString(R.string.waiting_startup) }
        if (log != ultimoLog) {
            ultimoLog = log
            val noFim = logScroll.scrollY + logScroll.height >= logText.height - dp(48)
            logText.text = log
            if (noFim) logScroll.post { logScroll.fullScroll(View.FOCUS_DOWN) }
        }
    }

    /** Selo de status no cabeçalho e pulso do ponto, refletindo os 4 estados do serviço. */
    private fun mostrarEstadoCabecalho(estado: RustyfinService.Estado, animar: Boolean) {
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
