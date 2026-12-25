package com.rustyfin.server

import android.graphics.Color
import android.graphics.Typeface
import android.text.InputType
import android.view.Gravity
import android.view.View
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.TextView
import org.json.JSONObject

/** Aba Configurações: servidor/desempenho, metadados, usuários, diagnóstico de rede e logs. */
internal class AbaConfiguracoes(
    private val tela: TelaServidor,
    private val aoSelecionarModo: (ModoEnergia) -> Unit,
    private val aoSalvarConfig: (JSONObject) -> Unit,
    private val aoAbrirAdmin: () -> Unit,
) {
    val root: LinearLayout = tela.pagina()

    private lateinit var btnEco: TextView
    private lateinit var btnEquilibrado: TextView
    private lateinit var btnDesempenho: TextView
    private lateinit var modoDescricao: TextView
    private lateinit var locksStatus: TextView
    private lateinit var thermalStatus: TextView
    private lateinit var nomeServidorInput: EditText
    private lateinit var intervaloScanInput: EditText
    private lateinit var maxTranscodesInput: EditText
    private lateinit var salvarButton: TextView
    private lateinit var tmdbStatus: TextView
    private lateinit var opensubtitlesStatus: TextView
    private lateinit var usersList: LinearLayout
    private lateinit var diagnosticsText: TextView

    private var configCarregada = false

    init {
        val cartaoEnergia = montarCartaoEnergia()
        val cartaoServidor = montarCartaoServidor()
        val cartaoMetadados = montarCartaoMetadados()
        val cartaoUsuarios = montarCartaoUsuarios()
        val cartaoDiagnostico = montarCartaoDiagnostico()
        val cartaoLogs = tela.montarCartaoLogs()

        with(tela) {
            root.bloco(cartaoEnergia)
            root.bloco(cartaoServidor)
            root.bloco(cartaoMetadados)
            root.bloco(cartaoUsuarios)
            root.bloco(cartaoDiagnostico)
            root.bloco(cartaoLogs)
        }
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
        c.addView(locksStatus)
        c.addView(thermalStatus)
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

    private fun montarCartaoMetadados(): View = with(tela) {
        val c = cartao()
        c.addView(tituloDeCartao(getString(R.string.settings_metadata_title)).apply {
            setPadding(0, 0, 0, dp(8))
        })
        tmdbStatus = texto("—")
        opensubtitlesStatus = texto("—")
        c.addView(tmdbStatus)
        c.addView(opensubtitlesStatus)
        c.addView(
            botao(getString(R.string.manage_in_admin), TelaServidor.Estilo.TONAL, compacto = true) {
                aoAbrirAdmin()
            },
            LinearLayout.LayoutParams(-1, dp(44)).apply { topMargin = dp(8) }
        )
        c
    }

    private fun montarCartaoUsuarios(): View = with(tela) {
        val c = cartao()
        val topo = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(0, 0, 0, dp(10))
        }
        topo.addView(
            tituloDeCartao(getString(R.string.users_title)),
            LinearLayout.LayoutParams(0, -2, 1f)
        )
        topo.addView(
            botao(getString(R.string.manage_in_admin), TelaServidor.Estilo.CONTORNO, compacto = true) {
                aoAbrirAdmin()
            },
            LinearLayout.LayoutParams(-2, dp(36))
        )
        c.addView(topo)

        usersList = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        c.addView(usersList)
        c
    }

    private fun montarCartaoDiagnostico(): View = with(tela) {
        val c = cartao()
        c.addView(tituloDeCartao(getString(R.string.diagnostics_title)).apply {
            setPadding(0, 0, 0, dp(6))
        })
        diagnosticsText = texto("—")
        c.addView(diagnosticsText)
        c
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
        locksStatus.text = getString(
            if (RustyfinService.locksAtivos) R.string.locks_active else R.string.locks_idle
        )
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

            val tmdbTxt = getString(if (config.tmdbConfigured) R.string.configured else R.string.not_configured)
            tmdbStatus.text = getString(R.string.tmdb_status_label, tmdbTxt, config.tmdbLanguage.ifBlank { "—" })
            val osTxt = getString(if (config.opensubtitlesConfigured) R.string.configured else R.string.not_configured)
            opensubtitlesStatus.text = getString(R.string.opensubtitles_status_label, osTxt)
        } else {
            configCarregada = false
            tmdbStatus.text = getString(R.string.server_stopped_paren)
            opensubtitlesStatus.text = ""
        }

        usersList.removeAllViews()
        if (!ativo || usuarios == null) {
            usersList.addView(rotuloPequeno(getString(R.string.server_stopped_paren)))
        } else {
            usuarios.forEachIndexed { i, u ->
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
                row.addView(
                    TextView(this).apply {
                        text = u.nome
                        textSize = 13f
                        setTypeface(Typeface.create("sans-serif-medium", Typeface.BOLD))
                        setTextColor(Color.parseColor(TelaServidor.TEXTO))
                    },
                    LinearLayout.LayoutParams(0, -2, 1f)
                )
                if (u.isAdmin) {
                    row.addView(selo(getString(R.string.user_admin_badge), TelaServidor.LARANJA, "#2A1A10"))
                }
                if (u.hasPassword) {
                    row.addView(
                        selo(getString(R.string.user_password_badge), TelaServidor.VERDE, "#0F2A1B"),
                        LinearLayout.LayoutParams(-2, -2).apply { marginStart = dp(6) }
                    )
                }
                usersList.addView(
                    row,
                    LinearLayout.LayoutParams(-1, -2).apply {
                        if (i < usuarios.size - 1) bottomMargin = dp(6)
                    }
                )
            }
        }

        val discoveryTxt = getString(if (status?.discovery == true) R.string.enabled else R.string.disabled)
        val ffmpegTxt = getString(if (status?.ffmpegDisponivel == true) R.string.enabled else R.string.disabled)
        diagnosticsText.text = getString(
            R.string.diagnostics_summary,
            RustyfinService.currentUrl,
            discoveryTxt,
            ffmpegTxt
        )
    }

    private fun selo(rotulo: String, corTexto: String, corFundo: String): TextView = with(tela) {
        TextView(this).apply {
            text = rotulo
            textSize = 10f
            setTypeface(null, Typeface.BOLD)
            setTextColor(Color.parseColor(corTexto))
            background = superficie(Color.parseColor(corFundo), dp(8).toFloat())
            setPadding(dp(7), dp(2), dp(7), dp(2))
        }
    }
}
