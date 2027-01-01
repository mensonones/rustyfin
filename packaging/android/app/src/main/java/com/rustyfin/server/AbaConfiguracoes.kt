package com.rustyfin.server

import android.graphics.Color
import android.graphics.Typeface
import android.os.PowerManager
import android.text.InputType
import android.view.Gravity
import android.view.View
import android.widget.AdapterView
import android.widget.ArrayAdapter
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.Spinner
import android.widget.TextView
import org.json.JSONObject

/** Aba Configurações: energia, compatibilidade/Jellyfin Web, servidor, metadados, usuários e diagnóstico. */
internal class AbaConfiguracoes(
    private val tela: TelaServidor,
    private val aoSelecionarModo: (ModoEnergia) -> Unit,
    private val aoPedirIsencaoBateria: () -> Unit,
    private val aoSelecionarEncoder: (String) -> Unit,
    private val aoSelecionarTrickplay: (Boolean) -> Unit,
    private val aoEscolherPastaWeb: () -> Unit,
    private val aoLimparPastaWeb: () -> Unit,
    private val aoEscolherVersaoCompat: (String) -> Unit,
    private val aoTestarDiagnostico: () -> Unit,
    private val aoSalvarConfig: (JSONObject) -> Unit,
    private val cartaoMetadados: CartaoMetadados,
    private val cartaoUsuarios: CartaoUsuarios,
) {
    val root: LinearLayout = tela.pagina()

    private lateinit var btnEco: TextView
    private lateinit var btnEquilibrado: TextView
    private lateinit var btnDesempenho: TextView
    private lateinit var modoDescricao: TextView
    private lateinit var btnEncSw: TextView
    private lateinit var btnEncHw: TextView
    private lateinit var encoderDescricao: TextView
    private lateinit var btnTrickplay: TextView
    private lateinit var locksStatus: TextView
    private lateinit var thermalStatus: TextView
    private lateinit var bateriaStatus: TextView
    private lateinit var btnIsencaoBateria: TextView
    private lateinit var webDirText: TextView
    private lateinit var limparWebBtn: TextView
    private lateinit var versaoCompatSpinner: Spinner
    private lateinit var nomeServidorInput: EditText
    private lateinit var intervaloScanInput: EditText
    private lateinit var maxTranscodesInput: EditText
    private lateinit var salvarButton: TextView
    private lateinit var diagnosticsText: TextView
    private lateinit var diagRunButton: TextView
    private lateinit var diagCopyButton: TextView
    private lateinit var diagResultsList: LinearLayout

    private val versoesCompat = listOf("", "10.9.0", "10.10.0", "10.10.7", "10.11.0")
    private var sincronizandoSpinner = false
    private var ultimoRelatorioDiag = ""
    private var configCarregada = false

    init {
        val cartaoEnergia = montarCartaoEnergia()
        val cartaoCompat = montarCartaoCompatibilidade()
        val cartaoServidor = montarCartaoServidor()
        val cartaoDiagnostico = montarCartaoDiagnostico()
        val cartaoLogs = tela.montarCartaoLogs()

        with(tela) {
            root.bloco(cartaoEnergia)
            root.bloco(cartaoCompat)
            root.bloco(cartaoServidor)
            root.bloco(cartaoMetadados.root)
            root.bloco(cartaoUsuarios.root)
            root.bloco(cartaoDiagnostico)
            root.bloco(cartaoLogs)
        }
    }

    private fun montarCartaoCompatibilidade(): View = with(tela) {
        val c = cartao()
        c.addView(tituloDeCartao(getString(R.string.compat_title)).apply {
            setPadding(0, 0, 0, dp(10))
        })

        c.addView(rotuloPequeno(getString(R.string.jellyfin_web_label)))
        webDirText = TextView(this).apply {
            textSize = 11f
            typeface = Typeface.MONOSPACE
            setTextColor(Color.parseColor(TelaServidor.TEXTO_SUAVE))
            setPadding(0, dp(4), 0, dp(8))
        }
        c.addView(webDirText)

        val escolherWeb = botao(getString(R.string.choose_web_folder), TelaServidor.Estilo.TONAL, compacto = true) {
            aoEscolherPastaWeb()
        }
        limparWebBtn = botao(getString(R.string.clear_web_folder), TelaServidor.Estilo.CONTORNO, compacto = true) {
            aoLimparPastaWeb()
        }
        c.addView(linha(escolherWeb, limparWebBtn).apply {
            layoutParams = LinearLayout.LayoutParams(-1, -2).apply { bottomMargin = dp(12) }
        })

        c.addView(rotuloPequeno(getString(R.string.compat_version_label)))
        val rotulos = listOf(
            getString(R.string.compat_version_auto),
            "10.9.0",
            "10.10.0",
            "10.10.7",
            "10.11.0"
        )
        versaoCompatSpinner = Spinner(this).apply {
            adapter = ArrayAdapter(this@with, android.R.layout.simple_spinner_dropdown_item, rotulos)
            background = superficie(
                Color.parseColor(TelaServidor.SUPERFICIE_2),
                dp(12).toFloat(),
                Color.parseColor(TelaServidor.BORDA)
            )
            setPadding(dp(8), dp(4), dp(8), dp(4))
            onItemSelectedListener = object : AdapterView.OnItemSelectedListener {
                override fun onItemSelected(parent: AdapterView<*>?, view: View?, pos: Int, id: Long) {
                    if (sincronizandoSpinner) return
                    val escolhida = versoesCompat[pos]
                    if (escolhida != RustyfinService.lerVersaoJellyfin(this@with)) {
                        aoEscolherVersaoCompat(escolhida)
                    }
                }
                override fun onNothingSelected(parent: AdapterView<*>?) = Unit
            }
        }
        c.addView(versaoCompatSpinner, LinearLayout.LayoutParams(-1, dp(44)).apply {
            topMargin = dp(6)
        })
        c
    }

    private fun montarCartaoEnergia(): View = with(tela) {
        val c = cartao()
        c.addView(tituloDeCartao(getString(R.string.power_profile_title)).apply {
            setPadding(0, 0, 0, dp(10))
        })

        btnEco = botao(getString(R.string.mode_eco), TelaServidor.Estilo.TONAL, compacto = true) {
            aoSelecionarModo(ModoEnergia.ECONOMICO)
        }
        btnEquilibrado = botao(getString(R.string.mode_balanced), TelaServidor.Estilo.TONAL, compacto = true) {
            aoSelecionarModo(ModoEnergia.EQUILIBRADO)
        }
        btnDesempenho = botao(getString(R.string.mode_performance), TelaServidor.Estilo.TONAL, compacto = true) {
            aoSelecionarModo(ModoEnergia.DESEMPENHO)
        }
        c.addView(linha(btnEco, btnEquilibrado, btnDesempenho).apply {
            layoutParams = LinearLayout.LayoutParams(-1, -2).apply { bottomMargin = dp(8) }
        })

        modoDescricao = rotuloPequeno("").apply {
            textSize = 12f
            setPadding(0, 0, 0, dp(8))
        }
        locksStatus = rotuloPequeno("").apply { textSize = 12f }
        thermalStatus = rotuloPequeno("").apply {
            textSize = 12f
            setPadding(0, dp(3), 0, 0)
        }
        c.addView(modoDescricao)

        c.addView(rotuloPequeno(getString(R.string.hw_accel_label)).apply {
            setPadding(0, dp(4), 0, dp(6))
        })
        btnEncSw = botao(getString(R.string.encoder_software), TelaServidor.Estilo.TONAL, compacto = true) {
            aoSelecionarEncoder("libx264")
        }
        btnEncHw = botao(getString(R.string.encoder_mediacodec), TelaServidor.Estilo.TONAL, compacto = true) {
            aoSelecionarEncoder("auto")
        }
        c.addView(linha(btnEncSw, btnEncHw).apply {
            layoutParams = LinearLayout.LayoutParams(-1, -2).apply { bottomMargin = dp(6) }
        })
        encoderDescricao = rotuloPequeno(getString(R.string.hw_accel_hint)).apply {
            textSize = 11f
            setPadding(0, 0, 0, dp(8))
        }
        c.addView(encoderDescricao)

        c.addView(rotuloPequeno(getString(R.string.trickplay_mobile_hint)).apply {
            setPadding(0, dp(4), 0, dp(6))
        })
        btnTrickplay = botao(
            getString(R.string.trickplay_mobile_enable), TelaServidor.Estilo.CONTORNO, compacto = true
        ) { aoSelecionarTrickplay(!RustyfinService.lerTrickplayEconomico(this)) }
        c.addView(btnTrickplay, LinearLayout.LayoutParams(-1, -2).apply {
            bottomMargin = dp(12)
        })

        c.addView(locksStatus)
        c.addView(thermalStatus)

        bateriaStatus = rotuloPequeno("").apply {
            textSize = 12f
            setPadding(0, dp(12), 0, dp(4))
        }
        c.addView(bateriaStatus)
        c.addView(rotuloPequeno(getString(R.string.battery_exemption_hint)))
        btnIsencaoBateria = botao(
            getString(R.string.battery_exemption_request), TelaServidor.Estilo.CONTORNO, compacto = true
        ) { aoPedirIsencaoBateria() }
        c.addView(btnIsencaoBateria, LinearLayout.LayoutParams(-1, -2).apply {
            topMargin = dp(8)
        })
        c
    }

    private fun montarCartaoServidor(): View = with(tela) {
        val c = cartao()
        c.addView(tituloDeCartao(getString(R.string.settings_server_title)).apply {
            setPadding(0, 0, 0, dp(10))
        })

        nomeServidorInput = campoTexto(getString(R.string.server_name_label), InputType.TYPE_CLASS_TEXT)
        intervaloScanInput = campoTexto(getString(R.string.scan_interval_label), InputType.TYPE_CLASS_NUMBER)
        maxTranscodesInput = campoTexto(getString(R.string.max_transcodes_label), InputType.TYPE_CLASS_NUMBER)

        c.addView(rotuloPequeno(getString(R.string.server_name_label)))
        c.addView(nomeServidorInput, LinearLayout.LayoutParams(-1, -2).apply {
            topMargin = dp(4)
            bottomMargin = dp(10)
        })
        c.addView(rotuloPequeno(getString(R.string.scan_interval_label)))
        c.addView(intervaloScanInput, LinearLayout.LayoutParams(-1, -2).apply {
            topMargin = dp(4)
            bottomMargin = dp(10)
        })
        c.addView(rotuloPequeno(getString(R.string.max_transcodes_label)))
        c.addView(maxTranscodesInput, LinearLayout.LayoutParams(-1, -2).apply {
            topMargin = dp(4)
            bottomMargin = dp(12)
        })

        salvarButton = botao(getString(R.string.save_settings), TelaServidor.Estilo.PRIMARIO) {
            val payload = JSONObject()
            val nome = nomeServidorInput.text.toString().trim()
            if (nome.isNotEmpty()) payload.put("serverName", nome)
            intervaloScanInput.text.toString().trim().toLongOrNull()?.let {
                payload.put("scanIntervalSecs", it)
            }
            maxTranscodesInput.text.toString().trim().toIntOrNull()?.let {
                payload.put("maxTranscodes", it)
            }
            aoSalvarConfig(payload)
        }
        c.addView(salvarButton, LinearLayout.LayoutParams(-1, dp(48)))
        c
    }

    private fun montarCartaoDiagnostico(): View = with(tela) {
        val c = cartao()
        c.addView(tituloDeCartao(getString(R.string.diagnostics_title)).apply {
            setPadding(0, 0, 0, dp(6))
        })
        diagnosticsText = texto("—")
        c.addView(diagnosticsText)

        diagRunButton = botao(getString(R.string.run_diagnostics), TelaServidor.Estilo.TONAL, compacto = true) {
            aoTestarDiagnostico()
        }
        diagCopyButton = botao(getString(R.string.copy_diagnostics), TelaServidor.Estilo.CONTORNO, compacto = true) {
            if (ultimoRelatorioDiag.isNotBlank()) {
                copiar(getString(R.string.diagnostics_title), ultimoRelatorioDiag)
                toast(getString(R.string.diagnostics_copied))
            }
        }.apply { visibility = View.GONE }

        c.addView(linha(diagRunButton, diagCopyButton).apply {
            layoutParams = LinearLayout.LayoutParams(-1, -2).apply { topMargin = dp(8) }
        })

        diagResultsList = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(0, dp(10), 0, 0)
        }
        c.addView(diagResultsList)
        c
    }

    fun mostrarDiagnosticoExecutando() = with(tela) {
        diagRunButton.habilitar(false)
        diagRunButton.text = getString(R.string.diagnostics_running)
        diagResultsList.removeAllViews()
        diagResultsList.addView(rotuloPequeno(getString(R.string.diagnostics_running)))
    }

    fun mostrarResultadosDiagnostico(itens: List<ItemDiagnostico>) = with(tela) {
        diagRunButton.habilitar(RustyfinService.isRunning)
        diagRunButton.text = getString(R.string.run_diagnostics)
        diagResultsList.removeAllViews()
        ultimoRelatorioDiag = itens.joinToString("\n") {
            val marca = if (it.ok) "[OK]" else "[FALHA]"
            "$marca ${it.titulo}: ${it.detalhe}"
        }
        diagCopyButton.visibility = if (itens.isNotEmpty()) View.VISIBLE else View.GONE

        itens.forEachIndexed { i, item ->
            val row = LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                background = superficie(
                    Color.parseColor(TelaServidor.SUPERFICIE_2),
                    dp(12).toFloat(),
                    Color.parseColor(TelaServidor.BORDA)
                )
                setPadding(dp(12), dp(8), dp(12), dp(8))
            }
            val icone = TextView(this).apply {
                text = if (item.ok) "✓" else "✗"
                textSize = 14f
                setTypeface(null, Typeface.BOLD)
                setTextColor(Color.parseColor(if (item.ok) TelaServidor.VERDE else TelaServidor.VERMELHO))
                setPadding(0, 0, dp(10), 0)
            }
            val textos = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
            textos.addView(TextView(this).apply {
                text = item.titulo
                textSize = 12f
                setTypeface(Typeface.create("sans-serif-medium", Typeface.BOLD))
                setTextColor(Color.parseColor(TelaServidor.TEXTO))
            })
            textos.addView(TextView(this).apply {
                text = item.detalhe
                textSize = 11f
                typeface = Typeface.MONOSPACE
                setTextColor(Color.parseColor(TelaServidor.TEXTO_SUAVE))
            })
            row.addView(icone)
            row.addView(textos, LinearLayout.LayoutParams(0, -2, 1f))
            diagResultsList.addView(
                row,
                LinearLayout.LayoutParams(-1, -2).apply {
                    if (i < itens.size - 1) bottomMargin = dp(6)
                }
            )
        }
    }

    private fun campoTexto(dica: String, tipo: Int): EditText = with(tela) {
        EditText(this).apply {
            hint = dica
            inputType = tipo
            textSize = 14f
            setTextColor(Color.parseColor(TelaServidor.TEXTO))
            setHintTextColor(Color.parseColor(TelaServidor.TEXTO_SUAVE))
            background = superficie(
                Color.parseColor(TelaServidor.SUPERFICIE_2),
                dp(12).toFloat(),
                Color.parseColor(TelaServidor.BORDA)
            )
            setPadding(dp(12), dp(10), dp(12), dp(10))
            setSingleLine(true)
        }
    }

    fun atualizar(
        ativo: Boolean,
        config: ConfigServidor?,
        usuarios: List<UsuarioResumo>?,
        status: StatusServidor?
    ) = with(tela) {
        val modo = RustyfinService.modoEnergia
        aplicarEstilo(btnEco, if (modo == ModoEnergia.ECONOMICO) TelaServidor.Estilo.PRIMARIO else TelaServidor.Estilo.TONAL)
        aplicarEstilo(btnEquilibrado, if (modo == ModoEnergia.EQUILIBRADO) TelaServidor.Estilo.PRIMARIO else TelaServidor.Estilo.TONAL)
        aplicarEstilo(btnDesempenho, if (modo == ModoEnergia.DESEMPENHO) TelaServidor.Estilo.PRIMARIO else TelaServidor.Estilo.TONAL)

        modoDescricao.text = getString(
            when (modo) {
                ModoEnergia.ECONOMICO -> R.string.mode_eco_desc
                ModoEnergia.EQUILIBRADO -> R.string.mode_balanced_desc
                ModoEnergia.DESEMPENHO -> R.string.mode_performance_desc
            }
        )
        val encPreferido = RustyfinService.lerVideoEncoder(this)
        val usaHw = encPreferido == "auto" || encPreferido == "h264_mediacodec"
        aplicarEstilo(btnEncSw, if (!usaHw) TelaServidor.Estilo.PRIMARIO else TelaServidor.Estilo.TONAL)
        aplicarEstilo(btnEncHw, if (usaHw) TelaServidor.Estilo.PRIMARIO else TelaServidor.Estilo.TONAL)
        btnTrickplay.text = getString(
            if (RustyfinService.lerTrickplayEconomico(this)) R.string.trickplay_mobile_disable
            else R.string.trickplay_mobile_enable
        )
        btnTrickplay.habilitar(RustyfinService.estado == RustyfinService.Estado.PARADO)
        locksStatus.text = RustyfinService.textoLocks(this)
        val isento = getSystemService(PowerManager::class.java).isIgnoringBatteryOptimizations(packageName)
        bateriaStatus.text = getString(
            if (isento) R.string.battery_exemption_granted else R.string.battery_exemption_missing
        )
        btnIsencaoBateria.visibility = if (isento) View.GONE else View.VISIBLE
        thermalStatus.text = getString(
            if (RustyfinService.pausaTermicaAtiva || RustyfinService.superaquecido) {
                R.string.thermal_paused
            } else {
                R.string.thermal_normal
            }
        )
        thermalStatus.setTextColor(
            Color.parseColor(
                if (RustyfinService.pausaTermicaAtiva || RustyfinService.superaquecido) {
                    TelaServidor.AMBAR
                } else {
                    TelaServidor.TEXTO_SUAVE
                }
            )
        )

        val webDir = RustyfinService.lerWebDir(this)
        webDirText.text = webDir.ifBlank { getString(R.string.jellyfin_web_none) }
        limparWebBtn.habilitar(webDir.isNotBlank())

        val versaoAtual = RustyfinService.lerVersaoJellyfin(this)
        val idx = versoesCompat.indexOf(versaoAtual).coerceAtLeast(0)
        if (versaoCompatSpinner.selectedItemPosition != idx) {
            sincronizandoSpinner = true
            versaoCompatSpinner.setSelection(idx, false)
            sincronizandoSpinner = false
        }

        diagRunButton.habilitar(ativo)
        salvarButton.habilitar(ativo)
        nomeServidorInput.isEnabled = ativo
        intervaloScanInput.isEnabled = ativo
        maxTranscodesInput.isEnabled = ativo

        if (config != null && ativo) {
            if (!configCarregada || !nomeServidorInput.hasFocus()) {
                if (nomeServidorInput.text.toString() != config.serverName) {
                    nomeServidorInput.setText(config.serverName)
                }
            }
            if (!configCarregada || !intervaloScanInput.hasFocus()) {
                val v = config.scanIntervalSecs.toString()
                if (intervaloScanInput.text.toString() != v) intervaloScanInput.setText(v)
            }
            if (!configCarregada || !maxTranscodesInput.hasFocus()) {
                val v = config.maxTranscodes.toString()
                if (maxTranscodesInput.text.toString() != v) maxTranscodesInput.setText(v)
            }
            configCarregada = true

        } else {
            configCarregada = false
        }

        cartaoMetadados.atualizar(ativo, config)
        cartaoUsuarios.atualizar(ativo, usuarios)

        val discoveryTxt = getString(if (status?.discovery == true) R.string.enabled else R.string.disabled)
        val ffmpegTxt = getString(if (status?.ffmpegDisponivel == true) R.string.enabled else R.string.disabled)
        diagnosticsText.text = getString(
            R.string.diagnostics_summary,
            RustyfinService.currentUrl,
            discoveryTxt,
            ffmpegTxt
        )
    }

}
