package com.rustyfin.server

import android.Manifest
import android.annotation.SuppressLint
import android.animation.ObjectAnimator
import android.animation.ValueAnimator
import android.content.ActivityNotFoundException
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
import android.os.PowerManager
import android.provider.DocumentsContract
import android.provider.Settings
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
import java.util.concurrent.Future
import java.util.concurrent.atomic.AtomicBoolean

class MainActivity : TelaServidor() {

    private lateinit var abaInicio: AbaInicio
    private lateinit var abaBibliotecas: AbaBibliotecas
    private lateinit var abaSessoes: AbaSessoes
    private lateinit var abaAcervo: AbaAcervo
    private lateinit var abaConfiguracoes: AbaConfiguracoes
    private lateinit var scrollConteudo: ScrollView
    private lateinit var barraNavegacao: BottomNavigationView

    private var abaAtual: Int = R.id.nav_home
    private var telaVisivel = false

    /** Pedido pendente ao abrir o seletor de pastas do Android. */
    private data class PedidoPasta(val biblioteca: Biblioteca, val substituir: Boolean)

    private var pedidoPendente: PedidoPasta? = null

    /** Executor único para chamadas ao painel local (`127.0.0.1:8097`). */
    private val executorPainel = Executors.newSingleThreadExecutor()

    // A consulta paginada pode demorar num catálogo extenso: não bloqueia o controle do servidor.
    private val executorAcervo = Executors.newSingleThreadExecutor()
    private var consultaAcervo: Future<*>? = null

    private val handler = Handler(Looper.getMainLooper())
    private val buscando = AtomicBoolean(false)
    private val administrando = AtomicBoolean(false)

    @Volatile private var ultimoStatus: StatusServidor? = null
    @Volatile private var ultimoDiagnostico: DiagnosticoServidor? = null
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
    private var notificacaoPendente = false

    private companion object {
        const val INTERVALO_MS = 5_000L
        const val CHAVE_ABA = "aba_atual"
        const val CHAVE_BATERIA_PEDIDA = "isencao_bateria_pedida"
        const val PEDIDO_NOTIFICACAO = 100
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
            aoRenomearBiblioteca = { lib, nome ->
                alterarAdministracao(R.string.admin_library_saved, R.string.admin_not_found) {
                    PainelLocal.renomearBiblioteca(lib, nome)
                }
            },
            aoExcluirBiblioteca = { lib ->
                alterarAdministracao(R.string.admin_library_deleted, R.string.admin_not_found) {
                    PainelLocal.excluirBiblioteca(lib)
                }
            },
            aoVarrerAgora = ::varrerAgora
        )
        abaAcervo = AbaAcervo(this, ::buscarAcervo, ::cancelarAcervo)
        abaSessoes = AbaSessoes(
            tela = this,
            aoRevogarSessao = ::revogarSessao,
            aoRevogarTodas = ::revogarTodasSessoes
        )
        abaConfiguracoes = AbaConfiguracoes(
            tela = this,
            aoSelecionarModo = ::selecionarModoEnergia,
            aoPedirIsencaoBateria = { pedirIsencaoDeBateria(apenasPrimeiraVez = false) },
            aoSelecionarEncoder = { encoder ->
                if (encoder != RustyfinService.lerVideoEncoder(this)) {
                    RustyfinService.salvarVideoEncoder(this, encoder)
                    aplicarCompatibilidadeEReiniciar(getString(R.string.hw_accel_saved))
                }
            },
            aoSelecionarTrickplay = { ativo ->
                if (RustyfinService.estado == RustyfinService.Estado.PARADO) {
                    RustyfinService.salvarTrickplayEconomico(this, ativo)
                    refreshUi()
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
            cartaoMetadados = CartaoMetadados(this, ::carregarMetadados, ::salvarMetadados),
            cartaoUsuarios = CartaoUsuarios(this, ::alterarAdministracao, ::carregarPolitica)
        )

        val containerAbas = FrameLayout(this).apply {
            addView(abaInicio.root)
            addView(abaBibliotecas.root)
            addView(abaSessoes.root)
            addView(abaAcervo.root)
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

        if (temAcessoAosArquivos() && RustyfinService.estado == RustyfinService.Estado.PARADO &&
            RustyfinService.deveIniciarAutomaticamente(this)
        ) {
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
        if (::abaAcervo.isInitialized) abaAcervo.encerrar()
        executorPainel.shutdownNow()
        cancelarAcervo()
        executorAcervo.shutdownNow()
        super.onDestroy()
    }

    private fun selecionarAba(id: Int) {
        abaAtual = id
        abaInicio.root.visibility = if (id == R.id.nav_home) View.VISIBLE else View.GONE
        abaBibliotecas.root.visibility = if (id == R.id.nav_libraries) View.VISIBLE else View.GONE
        abaSessoes.root.visibility = if (id == R.id.nav_sessions) View.VISIBLE else View.GONE
        abaAcervo.root.visibility = if (id == R.id.nav_catalog) View.VISIBLE else View.GONE
        abaConfiguracoes.root.visibility = if (id == R.id.nav_settings) View.VISIBLE else View.GONE
        scrollConteudo.scrollTo(0, 0)
        refreshUi()
        carregarDadosAbaAtiva()
    }

    // ---- Ações de controle

    private fun alternarServidor() {
        val intent = Intent(this, RustyfinService::class.java)
        when (RustyfinService.estado) {
            RustyfinService.Estado.ATIVO, RustyfinService.Estado.INICIANDO, RustyfinService.Estado.RECUPERANDO -> {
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

    /** Ações administrativas compartilham o executor do painel; nunca bloqueiam a UI. */
    private fun <T> executarAdmin(erro404: Int, acao: () -> T, sucesso: (T) -> Unit) {
        if (RustyfinService.estado != RustyfinService.Estado.ATIVO) {
            toast(getString(R.string.server_stopped_paren))
            return
        }
        if (!administrando.compareAndSet(false, true)) {
            toast(getString(R.string.admin_busy))
            return
        }
        executorPainel.execute {
            try {
                if (RustyfinService.estado != RustyfinService.Estado.ATIVO) throw PainelLocal.Falha(503)
                val resultado = acao()
                runOnUiThread {
                    if (!isFinishing && !isDestroyed) sucesso(resultado)
                }
            } catch (e: Exception) {
                runOnUiThread {
                    if (!isFinishing && !isDestroyed) {
                        val mensagem = when ((e as? PainelLocal.Falha)?.codigo) {
                            400 -> R.string.admin_invalid
                            401, 403 -> R.string.admin_denied
                            404 -> erro404
                            409 -> R.string.admin_conflict
                            else -> R.string.admin_failed
                        }
                        toast(getString(mensagem))
                        ultimosUsuarios = null
                        ultimasBibliotecas = null
                        ultimaConfig = null
                        carregarDadosAbaAtiva()
                    }
                }
            } finally {
                administrando.set(false)
            }
        }
    }

    private fun alterarAdministracao(sucesso: Int, erro404: Int, acao: () -> Unit) {
        executarAdmin(erro404, acao) {
            toast(getString(sucesso))
            ultimosUsuarios = null
            ultimasBibliotecas = null
            carregarDadosAbaAtiva()
        }
    }

    private fun carregarPolitica(
        usuario: UsuarioResumo, mostrar: (UsuarioResumo, List<Biblioteca>) -> Unit
    ) {
        executarAdmin(R.string.admin_not_found, {
            val atual = PainelLocal.usuarios().firstOrNull { it.id == usuario.id }
                ?: throw PainelLocal.Falha(404)
            atual to PainelLocal.bibliotecas()
        }) { (atual, libs) ->
            if (abaAtual == R.id.nav_settings && RustyfinService.estado == RustyfinService.Estado.ATIVO) {
                mostrar(atual, libs)
            }
        }
    }

    private fun carregarMetadados(mostrar: (ConfigMetadados) -> Unit) {
        executarAdmin(R.string.admin_not_found, { MetadadosLocal.configuracao() }) {
            if (abaAtual == R.id.nav_settings && RustyfinService.estado == RustyfinService.Estado.ATIVO) {
                mostrar(it)
            }
        }
    }

    private fun salvarMetadados(
        base: ConfigMetadados, tipo: IntegracaoMetadados, alteracoes: Map<String, String>
    ) {
        executarAdmin(R.string.admin_not_found, { MetadadosLocal.salvar(base, tipo, alteracoes) }) {
            toast(getString(R.string.metadata_saved))
            ultimaConfig = null
            carregarDadosAbaAtiva()
        }
    }

    private fun buscarAcervo(filtro: FiltroAcervo, mostrar: (Result<ResultadoAcervo>) -> Unit) {
        cancelarAcervo()
        consultaAcervo = executorAcervo.submit {
            val resultado = runCatching {
                if (RustyfinService.estado != RustyfinService.Estado.ATIVO) throw PainelLocal.Falha(503)
                AcervoLocal.buscar(filtro)
            }
            runOnUiThread {
                if (!isFinishing && !isDestroyed) mostrar(resultado)
            }
        }
    }

    private fun cancelarAcervo() {
        consultaAcervo?.cancel(true)
        consultaAcervo = null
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
            RustyfinService.Estado.INICIANDO, RustyfinService.Estado.RECUPERANDO -> {
                limparCache()
                val msg = getString(
                    if (RustyfinService.estado == RustyfinService.Estado.RECUPERANDO)
                        R.string.server_recovering_paren else R.string.server_starting_paren
                )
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
                    R.id.nav_home -> {
                        ultimoDiagnostico = runCatching { PainelLocal.diagnostico() }.getOrNull()
                    }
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
        ultimoDiagnostico = null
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
        telaVisivel = true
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
        if (!notificacaoPendente) pedirIsencaoDeBateria(apenasPrimeiraVez = true)
    }

    override fun onPause() {
        telaVisivel = false
        RustyfinService.onStateChanged = null
        abaAcervo.atualizarEstado(false, false)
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

        abaInicio.atualizarEstado(estado, temAcessoAosArquivos(), status, ultimoDiagnostico)
        abaBibliotecas.atualizarControles(ativo, status?.scanAtivo == true)
        abaSessoes.atualizarResumo(status)
        abaConfiguracoes.atualizar(ativo, ultimaConfig, ultimosUsuarios, status)
        abaAcervo.atualizarEstado(ativo, telaVisivel && abaAtual == R.id.nav_catalog)

        val log = RustyfinService.getLogs().ifEmpty { getString(R.string.waiting_startup) }
        // Não substitui o texto durante um arrasto ou enquanto o usuário seleciona linhas.
        if (log != ultimoLog && !logScroll.gestoAtivo && !logText.hasSelection()) {
            val noFim = logScroll.pertoDoFim(dp(48))
            ultimoLog = log
            logText.text = log
            if (noFim) logScroll.solicitarFim()
        }
    }

    /** Selo de status no cabeçalho e pulso do ponto, refletindo os estados do serviço. */
    private fun mostrarEstadoCabecalho(estado: RustyfinService.Estado, animar: Boolean) {
        val (corHex, fundoHex, rotuloRes, pulsar) = when (estado) {
            RustyfinService.Estado.ATIVO -> Quad(VERDE, "#0F2A1B", R.string.status_running, true)
            RustyfinService.Estado.INICIANDO -> Quad(AMBAR, "#2A1E0A", R.string.status_starting, true)
            RustyfinService.Estado.RECUPERANDO -> Quad(AMBAR, "#2A1E0A", R.string.status_recovering, true)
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
                notificacaoPendente = true
                ActivityCompat.requestPermissions(
                    this,
                    arrayOf(Manifest.permission.POST_NOTIFICATIONS),
                    PEDIDO_NOTIFICACAO
                )
                return
            }
        }
    }

    override fun onRequestPermissionsResult(codigo: Int, permissoes: Array<out String>, resultados: IntArray) {
        super.onRequestPermissionsResult(codigo, permissoes, resultados)
        if (codigo == PEDIDO_NOTIFICACAO) {
            notificacaoPendente = false
            pedirIsencaoDeBateria(apenasPrimeiraVez = true)
        }
    }

    /** A disponibilidade contínua do servidor LAN é a função central do app. A decisão é sempre do usuário. */
    @SuppressLint("BatteryLife")
    private fun pedirIsencaoDeBateria(apenasPrimeiraVez: Boolean) {
        if (notificacaoPendente) return
        if (apenasPrimeiraVez && !temAcessoAosArquivos()) return
        val prefs = getSharedPreferences(RustyfinService.PREFS_NAME, Context.MODE_PRIVATE)
        if (apenasPrimeiraVez && prefs.getBoolean(CHAVE_BATERIA_PEDIDA, false)) return
        if (getSystemService(PowerManager::class.java).isIgnoringBatteryOptimizations(packageName)) return

        val abriu = abrirConfiguracaoDeBateria(
            Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, Uri.parse("package:$packageName"))
        ) || abrirConfiguracaoDeBateria(Intent(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS))
        if (abriu) {
            // Evita repetir o pedido automaticamente quando recusado; a configuração permite tentar novamente.
            prefs.edit().putBoolean(CHAVE_BATERIA_PEDIDA, true).apply()
        } else {
            // Não repita a mensagem automaticamente a cada onResume em ROMs sem esta tela.
            if (apenasPrimeiraVez) prefs.edit().putBoolean(CHAVE_BATERIA_PEDIDA, true).apply()
            toast(getString(R.string.battery_settings_unavailable))
        }
    }

    private fun abrirConfiguracaoDeBateria(intent: Intent): Boolean = try {
        startActivity(intent)
        true
    } catch (_: ActivityNotFoundException) {
        false
    } catch (_: SecurityException) {
        false
    }
}
