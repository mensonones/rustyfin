package com.rustyfin.server

import android.graphics.Color
import android.graphics.Typeface
import android.text.TextUtils
import android.view.Gravity
import android.widget.LinearLayout
import android.widget.ProgressBar
import android.widget.TextView
import java.text.DateFormat
import java.util.Date
import java.util.Locale

/** Aba Sessões: dispositivos conectados, último uso, transcodificações e revogação de sessões. */
internal class AbaSessoes(
    private val tela: TelaServidor,
    private val aoRevogarSessao: (Long) -> Unit,
    private val aoRevogarTodas: () -> Unit,
) {
    val root: LinearLayout = tela.pagina()

    private lateinit var revokeAllButton: TextView
    private lateinit var transcodeSummary: TextView
    private lateinit var sessionsList: LinearLayout

    init {
        val cartao = with(tela) {
            val c = cartao()
            val topo = LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                setPadding(0, 0, 0, dp(8))
            }
            topo.addView(
                tituloDeCartao(getString(R.string.sessions_title)),
                LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f)
            )
            revokeAllButton = botao(
                getString(R.string.revoke_all_sessions),
                TelaServidor.Estilo.CONTORNO,
                compacto = true
            ) {
                confirmar(
                    titulo = R.string.confirm_revoke_all_title,
                    mensagem = getString(R.string.confirm_revoke_all_message),
                    acao = R.string.revoke_all_sessions
                ) {
                    aoRevogarTodas()
                }
            }
            topo.addView(revokeAllButton, LinearLayout.LayoutParams(-2, dp(38)))
            c.addView(topo)

            transcodeSummary = rotuloPequeno("").apply {
                textSize = 12f
                setPadding(0, 0, 0, dp(12))
            }
            c.addView(transcodeSummary)

            sessionsList = LinearLayout(this).apply {
                orientation = LinearLayout.VERTICAL
            }
            c.addView(sessionsList)
            c
        }

        with(tela) { root.bloco(cartao) }
        mostrarAviso(tela.getString(R.string.loading))
    }

    fun atualizarResumo(status: StatusServidor?) = with(tela) {
        if (status != null) {
            val encoder = status.encoder.ifBlank { "—" }
            transcodeSummary.text = getString(R.string.transcode_summary, encoder, status.maxTranscodes)
        } else {
            transcodeSummary.text = ""
        }
    }

    fun mostrarAviso(mensagem: String) = with(tela) {
        revokeAllButton.habilitar(false)
        sessionsList.removeAllViews()
        sessionsList.addView(TextView(this).apply {
            text = mensagem
            textSize = 12f
            setTextColor(Color.parseColor(TelaServidor.TEXTO_SUAVE))
            setPadding(dp(2), dp(4), 0, dp(4))
        })
    }

    private fun modo(codigo: String): String = tela.getString(when (codigo) {
        "direct_play" -> R.string.playback_direct
        "remux" -> R.string.playback_remux
        "transcode" -> R.string.playback_transcode
        "preparado" -> R.string.playback_prepared
        else -> R.string.playback_unknown
    })

    private fun motivo(codigo: String): String = tela.getString(when (codigo) {
        "sem_perfil" -> R.string.playback_reason_profile
        "sem_dados_de_video" -> R.string.playback_reason_video_data
        "ffmpeg_indisponivel" -> R.string.playback_reason_ffmpeg
        "conversao_desabilitada" -> R.string.playback_reason_conversion
        "direct_play_desabilitado" -> R.string.playback_reason_direct
        "container_incompativel" -> R.string.playback_reason_container
        "video_incompativel" -> R.string.playback_reason_video
        "audio_incompativel" -> R.string.playback_reason_audio
        "limite_de_bitrate" -> R.string.playback_reason_bitrate
        "combinacao_incompativel" -> R.string.playback_reason_combination
        "legenda_de_imagem" -> R.string.playback_reason_subtitle
        "legenda_de_imagem_sem_conversao" -> R.string.playback_reason_subtitle_unavailable
        else -> R.string.playback_reason_unknown
    })

    private fun tempo(ticks: Long): String {
        val segundos = ticks / 10_000_000L
        return String.format(Locale.ROOT, "%02d:%02d:%02d",
            segundos / 3600, segundos / 60 % 60, segundos % 60)
    }

    private fun mostrarReproducao(info: LinearLayout, r: ReproducaoCliente): Unit = with(tela) {
        fun linha(valor: String, destaque: Boolean = false) {
            info.addView(TextView(this).apply {
                text = valor
                textSize = if (destaque) 14f else 12f
                setTextColor(Color.parseColor(if (destaque) TelaServidor.TEXTO else TelaServidor.TEXTO_SUAVE))
                if (destaque) setTypeface(Typeface.DEFAULT, Typeface.BOLD)
                setPadding(0, dp(4), 0, 0)
            })
        }
        linha(r.titulo, true)
        val estado = getString(when (r.pausado) {
            true -> R.string.playback_paused
            false -> R.string.playback_playing
            null -> R.string.playback_state_unknown
        })
        linha(listOf(modo(r.modo), r.protocolo, estado).filter { it.isNotBlank() }.joinToString(" • "), true)
        when (r.origemModo) {
            "servidor" -> linha(getString(R.string.playback_observed))
            "cliente" -> linha(getString(R.string.playback_reported))
        }
        r.posicao?.let { pos ->
            val duracao = r.duracao?.takeIf { it > 0 }
            val posicao = tempo(pos) + (duracao?.let { " / " + tempo(it) } ?: "")
            linha(posicao)
            if (duracao != null) {
                info.addView(ProgressBar(this, null, android.R.attr.progressBarStyleHorizontal).apply {
                    max = 100
                    progress = (pos.toDouble() / duracao * 100).toInt().coerceIn(0, 100)
                    contentDescription = posicao
                }, LinearLayout.LayoutParams(-1, dp(8)))
            }
        }
        if (r.video.isNotBlank()) linha(getString(R.string.playback_source_video, r.video))
        if (r.audio.isNotBlank()) linha(getString(R.string.playback_source_audio, r.audio))
        r.bitrate?.takeIf { it > 0 }?.let {
            linha(getString(R.string.playback_source_bitrate, it / 1_000_000.0))
        }
        if (r.plano.isNotBlank()) {
            linha(getString(R.string.playback_plan, modo(r.plano)))
            r.motivos.forEach { linha(motivo(it)) }
        }
    }

    fun mostrarSessoes(sessoes: List<SessaoCliente>) = with(tela) {
        revokeAllButton.habilitar(sessoes.isNotEmpty())
        sessionsList.removeAllViews()
        if (sessoes.isEmpty()) {
            mostrarAviso(getString(R.string.sessions_empty))
            return@with
        }
        val formatoData = DateFormat.getDateTimeInstance(DateFormat.SHORT, DateFormat.SHORT)
        sessoes.forEachIndexed { i, s ->
            val row = LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                background = superficie(
                    Color.parseColor(TelaServidor.SUPERFICIE_2),
                    dp(16).toFloat(),
                    Color.parseColor(TelaServidor.BORDA)
                )
                setPadding(dp(14), dp(10), dp(10), dp(10))
            }

            val info = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
            val titulo = listOf(s.device, s.client).filter { it.isNotBlank() }.joinToString(" • ")
                .ifBlank { s.userName }
            info.addView(TextView(this).apply {
                text = titulo
                textSize = 14f
                setTypeface(Typeface.create("sans-serif-medium", Typeface.BOLD))
                setTextColor(Color.parseColor(TelaServidor.TEXTO))
                maxLines = 1
                ellipsize = TextUtils.TruncateAt.END
            })
            val data = if (s.lastUsed > 0L) {
                formatoData.format(Date(s.lastUsed * 1000L))
            } else "—"
            info.addView(TextView(this).apply {
                text = "${s.userName} • ${getString(R.string.last_used_label, data)}"
                textSize = 11f
                setTextColor(Color.parseColor(TelaServidor.TEXTO_SUAVE))
                setPadding(0, dp(3), 0, 0)
                maxLines = 2
            })

            s.reproducao?.let { mostrarReproducao(info, it) }

            val revogar = botao(
                getString(R.string.revoke_session),
                TelaServidor.Estilo.CONTORNO,
                compacto = true
            ) {
                aoRevogarSessao(s.id)
            }

            row.addView(info, LinearLayout.LayoutParams(0, -2, 1f).apply { marginEnd = dp(8) })
            row.addView(revogar, LinearLayout.LayoutParams(-2, dp(38)))
            sessionsList.addView(
                row,
                LinearLayout.LayoutParams(-1, -2).apply {
                    if (i < sessoes.size - 1) bottomMargin = dp(8)
                }
            )
        }
    }
}
