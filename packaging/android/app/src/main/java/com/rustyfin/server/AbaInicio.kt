package com.rustyfin.server

import android.content.Intent
import android.graphics.Color
import android.graphics.Typeface
import android.net.Uri
import android.os.Build
import android.provider.Settings
import android.text.TextUtils
import android.view.Gravity
import android.view.HapticFeedbackConstants
import android.view.View
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.TextView

/** Aba Início: status/controle do servidor, endereço, compartilhamento, QR Code e resumo do acervo. */
internal class AbaInicio(
    private val tela: TelaServidor,
    private val aoAlternarServidor: () -> Unit,
    private val aoAbrirAdmin: () -> Unit,
    private val aoAbrirWeb: () -> Unit,
) {
    val root: LinearLayout = tela.pagina()

    private lateinit var urlText: TextView
    private lateinit var toggleButton: TextView
    private lateinit var adminButton: TextView
    private lateinit var shareButton: TextView
    private lateinit var webButton: TextView
    private lateinit var permButton: TextView
    private lateinit var qrImage: ImageView
    private lateinit var qrCard: LinearLayout
    private lateinit var statMovies: TextView
    private lateinit var statShows: TextView
    private lateinit var statEpisodes: TextView
    private lateinit var statUsers: TextView
    private lateinit var deviceStatusText: TextView
    private lateinit var diagnosticoText: TextView
    private lateinit var scanAviso: TextView
    private lateinit var thermalBanner: TextView

    private var ultimaUrlQr: String? = null

    init {
        val cartaoServidor = montarCartaoServidor()
        permButton = tela.botao(tela.getString(R.string.allow_file_access), TelaServidor.Estilo.AVISO) {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                val intent = Intent(
                    Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION,
                    Uri.parse("package:${tela.packageName}")
                )
                tela.startActivity(intent)
            }
        }
        qrCard = montarCartaoQr()
        val cartaoResumo = montarCartaoResumo()

        with(tela) {
            root.bloco(cartaoServidor)
            root.addView(permButton, LinearLayout.LayoutParams(-1, dp(48)).apply {
                bottomMargin = dp(14)
            })
            root.bloco(qrCard)
            root.bloco(cartaoResumo)
        }
    }

    private fun montarCartaoServidor(): View = with(tela) {
        val cartao = cartao(destaque = true)
        cartao.addView(rotuloPequeno(getString(R.string.address_label)))
        urlText = TextView(this).apply {
            textSize = 19f
            typeface = Typeface.MONOSPACE
            setTextColor(Color.parseColor(TelaServidor.TEXTO))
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

        toggleButton = botao(getString(R.string.start_server), TelaServidor.Estilo.PRIMARIO) {
            aoAlternarServidor()
        }
        adminButton = botao(getString(R.string.open_admin), TelaServidor.Estilo.TONAL) {
            aoAbrirAdmin()
        }
        shareButton = botao(getString(R.string.share_address), TelaServidor.Estilo.CONTORNO) {
            val url = RustyfinService.currentUrl
            val intent = Intent(Intent.ACTION_SEND).apply {
                type = "text/plain"
                putExtra(Intent.EXTRA_SUBJECT, getString(R.string.app_name))
                putExtra(Intent.EXTRA_TEXT, url)
            }
            startActivity(Intent.createChooser(intent, getString(R.string.share_address)))
        }

        cartao.addView(
            toggleButton,
            LinearLayout.LayoutParams(-1, dp(48)).apply { bottomMargin = dp(10) }
        )
        cartao.addView(linha(adminButton, shareButton))
        webButton = botao(getString(R.string.open_jellyfin_web), TelaServidor.Estilo.TONAL) {
            aoAbrirWeb()
        }.apply { visibility = View.GONE }
        cartao.addView(
            webButton,
            LinearLayout.LayoutParams(-1, dp(44)).apply { topMargin = dp(10) }
        )
        cartao
    }

    private fun montarCartaoQr(): LinearLayout = with(tela) {
        val cartao = cartao()
        cartao.gravity = Gravity.CENTER_HORIZONTAL
        cartao.addView(tituloDeCartao("QR Code"))
        cartao.addView(rotuloPequeno(getString(R.string.qr_hint)).apply {
            setPadding(0, dp(2), 0, dp(12))
        })

        val moldura = LinearLayout(this).apply {
            background = superficie(Color.WHITE, dp(16).toFloat())
            setPadding(dp(12), dp(12), dp(12), dp(12))
            gravity = Gravity.CENTER
        }
        qrImage = ImageView(this).apply {
            scaleType = ImageView.ScaleType.FIT_CENTER
        }
        moldura.addView(qrImage, LinearLayout.LayoutParams(dp(168), dp(168)))
        cartao.addView(moldura, LinearLayout.LayoutParams(-2, -2))
        cartao
    }

    private fun montarCartaoResumo(): View = with(tela) {
        val cartao = cartao()
        cartao.addView(tituloDeCartao(getString(R.string.overview_title)).apply {
            setPadding(0, 0, 0, dp(12))
        })

        val (cFilmes, vFilmes) = caixaMetrica(getString(R.string.stat_movies))
        val (cSeries, vSeries) = caixaMetrica(getString(R.string.stat_shows))
        val (cEpisodios, vEpisodios) = caixaMetrica(getString(R.string.stat_episodes))
        val (cUsuarios, vUsuarios) = caixaMetrica(getString(R.string.stat_users))
        statMovies = vFilmes
        statShows = vSeries
        statEpisodes = vEpisodios
        statUsers = vUsuarios

        cartao.addView(linha(cFilmes, cSeries).apply {
            layoutParams = LinearLayout.LayoutParams(-1, -2).apply { bottomMargin = dp(8) }
        })
        cartao.addView(linha(cEpisodios, cUsuarios).apply {
            layoutParams = LinearLayout.LayoutParams(-1, -2).apply { bottomMargin = dp(12) }
        })

        deviceStatusText = rotuloPequeno("").apply {
            textSize = 12f
        }
        cartao.addView(deviceStatusText)
        diagnosticoText = rotuloPequeno("").apply {
            setPadding(0, dp(10), 0, 0)
            textSize = 12f
        }
        cartao.addView(diagnosticoText)
        scanAviso = rotuloPequeno("").apply {
            setTextColor(Color.parseColor(TelaServidor.AMBAR))
            setPadding(0, dp(10), 0, 0)
            visibility = View.GONE
        }
        cartao.addView(scanAviso)

        thermalBanner = TextView(this).apply {
            text = getString(R.string.thermal_warning)
            textSize = 12f
            setTypeface(null, Typeface.BOLD)
            setTextColor(Color.parseColor(TelaServidor.AMBAR))
            background = superficie(
                Color.parseColor("#2A1E0A"),
                dp(12).toFloat(),
                Color.parseColor(TelaServidor.AMBAR)
            )
            setPadding(dp(12), dp(8), dp(12), dp(8))
            visibility = View.GONE
        }
        cartao.addView(thermalBanner, LinearLayout.LayoutParams(-1, -2).apply {
            topMargin = dp(10)
        })
        cartao
    }

    private fun caixaMetrica(rotulo: String): Pair<LinearLayout, TextView> = with(tela) {
        val valor = TextView(this).apply {
            text = "—"
            textSize = 20f
            setTypeface(Typeface.create("sans-serif-medium", Typeface.BOLD))
            setTextColor(Color.parseColor(TelaServidor.TEXTO))
        }
        val box = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            background = superficie(
                Color.parseColor(TelaServidor.SUPERFICIE_2),
                dp(14).toFloat(),
                Color.parseColor(TelaServidor.BORDA)
            )
            setPadding(dp(14), dp(10), dp(14), dp(10))
            addView(valor)
            addView(rotuloPequeno(rotulo))
        }
        box to valor
    }

    fun atualizarEstado(
        estado: RustyfinService.Estado,
        temPermissaoArquivos: Boolean,
        status: StatusServidor?,
        diagnostico: DiagnosticoServidor?
    ) = with(tela) {
        val ip = if (estado == RustyfinService.Estado.PARADO) {
            RustyfinService.detectLanIp()
        } else {
            RustyfinService.currentIp
        }
        val urlAtual = RustyfinService.currentUrl
        urlText.text = when (estado) {
            RustyfinService.Estado.ATIVO, RustyfinService.Estado.INICIANDO, RustyfinService.Estado.RECUPERANDO -> urlAtual
            RustyfinService.Estado.PARADO, RustyfinService.Estado.PARANDO ->
                getString(R.string.url_stopped, ip)
        }
        permButton.visibility = if (temPermissaoArquivos) View.GONE else View.VISIBLE

        when (estado) {
            RustyfinService.Estado.PARADO -> {
                toggleButton.text = getString(R.string.start_server)
                aplicarEstilo(toggleButton, TelaServidor.Estilo.PRIMARIO)
                toggleButton.habilitar(true)
            }
            RustyfinService.Estado.INICIANDO, RustyfinService.Estado.ATIVO, RustyfinService.Estado.RECUPERANDO -> {
                toggleButton.text = getString(R.string.stop_server)
                aplicarEstilo(
                    toggleButton,
                    TelaServidor.Estilo.PRIMARIO,
                    corPrimaria = Color.parseColor("#B91C1C")
                )
                toggleButton.habilitar(true)
            }
            RustyfinService.Estado.PARANDO -> {
                toggleButton.text = getString(R.string.stopping_server)
                aplicarEstilo(toggleButton, TelaServidor.Estilo.TONAL)
                toggleButton.habilitar(false)
            }
        }

        val ativo = estado == RustyfinService.Estado.ATIVO
        adminButton.habilitar(ativo)
        shareButton.habilitar(ativo || estado == RustyfinService.Estado.INICIANDO)
        val temWeb = RustyfinService.temJellyfinWeb(this)
        webButton.visibility = if (temWeb) View.VISIBLE else View.GONE
        webButton.habilitar(ativo && temWeb)

        qrCard.visibility = if (ativo) View.VISIBLE else View.GONE
        if (ativo && ultimaUrlQr != urlAtual) {
            ultimaUrlQr = urlAtual
            qrImage.setImageBitmap(QrCode.gerar(urlAtual, dp(168)))
        }

        if (status != null && ativo) {
            statMovies.text = status.filmes.toString()
            statShows.text = status.series.toString()
            statEpisodes.text = status.episodios.toString()
            statUsers.text = status.usuarios.toString()
        } else {
            statMovies.text = "—"
            statShows.text = "—"
            statEpisodes.text = "—"
            statUsers.text = "—"
        }

        val bateria = if (RustyfinService.nivelBateria >= 0) {
            if (RustyfinService.carregando) {
                "${RustyfinService.nivelBateria}% (${getString(R.string.battery_charging)})"
            } else {
                "${RustyfinService.nivelBateria}%"
            }
        } else "—"
        val temp = RustyfinService.temperatura?.let { String.format("%.1f°C", it) } ?: "—"
        val encoder = status?.encoder?.ifBlank { "—" } ?: "—"
        val modoNome = getString(
            when (RustyfinService.modoEnergia) {
                ModoEnergia.ECONOMICO -> R.string.mode_eco
                ModoEnergia.EQUILIBRADO -> R.string.mode_balanced
                ModoEnergia.DESEMPENHO -> R.string.mode_performance
            }
        )
        val locksInfo = RustyfinService.textoLocks(this)
        deviceStatusText.text =
            getString(R.string.device_status_format, bateria, temp, encoder) +
                "\n" + getString(R.string.mode_applied, modoNome) + " • " + locksInfo
        fun bytes(n: Long?): String = n?.let {
            android.text.format.Formatter.formatFileSize(this, it)
        } ?: "—"
        diagnosticoText.visibility = if (ativo) View.VISIBLE else View.GONE
        diagnosticoText.text = diagnostico?.let { d ->
            val cpu = d.cpu?.let { String.format(java.util.Locale.getDefault(), "%.1f%%", it) } ?: "—"
            getString(R.string.diagnostics_resource_format, bytes(d.ram), cpu, bytes(d.discoLivre), bytes(d.cache)) +
                "\n" + getString(R.string.diagnostics_session_format, d.reproduzindo, d.sessoesHls, d.falhas)
        } ?: getString(R.string.diagnostics_unavailable)
        scanAviso.visibility = if (ativo && status?.scanCompleto == false) View.VISIBLE else View.GONE
        val indisponiveis = status?.scanRaizesIndisponiveis ?: 0
        scanAviso.text = getString(R.string.scan_incomplete_warning) +
            if (indisponiveis > 0) " " + getString(R.string.scan_unavailable_roots, indisponiveis) else ""
        thermalBanner.text = getString(
            if (RustyfinService.pausaTermicaAtiva) R.string.thermal_paused else R.string.thermal_warning
        )
        thermalBanner.visibility =
            if (RustyfinService.superaquecido || RustyfinService.pausaTermicaAtiva) View.VISIBLE else View.GONE
    }
}
