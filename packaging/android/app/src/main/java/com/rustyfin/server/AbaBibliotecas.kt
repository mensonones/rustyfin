package com.rustyfin.server

import android.animation.LayoutTransition
import android.graphics.Color
import android.graphics.Typeface
import android.text.TextUtils
import android.view.Gravity
import android.widget.ArrayAdapter
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.Spinner
import android.widget.TextView
import com.google.android.material.dialog.MaterialAlertDialogBuilder

/** Aba Bibliotecas: listagem de bibliotecas, múltiplas pastas, substituição segura, criação e varredura. */
internal class AbaBibliotecas(
    private val tela: TelaServidor,
    private val aoEscolherPasta: (Biblioteca, Boolean) -> Unit,
    private val aoRemoverPasta: (Biblioteca, String) -> Unit,
    private val aoCriarBiblioteca: (String, String) -> Unit,
    private val aoVarrerAgora: () -> Unit,
) {
    val root: LinearLayout = tela.pagina()

    private lateinit var scanButton: TextView
    private lateinit var newLibButton: TextView
    private lateinit var libsList: LinearLayout

    init {
        val cartao = with(tela) {
            val c = cartao()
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
            c.addView(topo)

            scanButton = botao(getString(R.string.scan_now), TelaServidor.Estilo.TONAL, compacto = true) {
                aoVarrerAgora()
            }
            newLibButton = botao(getString(R.string.new_library), TelaServidor.Estilo.CONTORNO, compacto = true) {
                abrirDialogoNovaBiblioteca()
            }
            c.addView(linha(scanButton, newLibButton).apply {
                layoutParams = LinearLayout.LayoutParams(-1, -2).apply { bottomMargin = dp(12) }
            })

            libsList = LinearLayout(this).apply {
                orientation = LinearLayout.VERTICAL
                layoutTransition = LayoutTransition().apply {
                    enableTransitionType(LayoutTransition.CHANGING)
                }
            }
            c.addView(libsList)
            c
        }

        with(tela) { root.bloco(cartao) }
        mostrarAviso(tela.getString(R.string.loading))
    }

    fun atualizarControles(ativo: Boolean, scanAtivo: Boolean) = with(tela) {
        scanButton.habilitar(ativo && !scanAtivo)
        scanButton.text = getString(if (scanAtivo) R.string.scan_running else R.string.scan_now)
        newLibButton.habilitar(ativo)
    }

    fun mostrarAviso(mensagem: String) = with(tela) {
        libsList.removeAllViews()
        libsList.addView(TextView(this).apply {
            text = mensagem
            textSize = 12f
            setTextColor(Color.parseColor(TelaServidor.TEXTO_SUAVE))
            setPadding(dp(2), dp(4), 0, dp(4))
        })
    }

    fun mostrarBibliotecas(bibliotecas: List<Biblioteca>) = with(tela) {
        libsList.removeAllViews()
        val semPasta = getString(R.string.no_folder)
        bibliotecas.forEachIndexed { i, b ->
            val linha = libraryRow(b, semPasta)
            libsList.addView(
                linha,
                LinearLayout.LayoutParams(-1, -2).apply {
                    if (i < bibliotecas.size - 1) bottomMargin = dp(10)
                }
            )
        }
    }

    private fun rotuloDoTipo(tipo: String): String = when (tipo) {
        "movies" -> tela.getString(R.string.type_movies)
        "tvshows" -> tela.getString(R.string.type_tvshows)
        "anime" -> tela.getString(R.string.type_anime)
        else -> tipo
    }

    private fun libraryRow(b: Biblioteca, semPasta: String): LinearLayout = with(tela) {
        val row = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            background = superficie(
                Color.parseColor(TelaServidor.SUPERFICIE_2),
                dp(16).toFloat(),
                Color.parseColor(TelaServidor.BORDA)
            )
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
            setTextColor(Color.parseColor(TelaServidor.TEXTO))
            maxLines = 1
            ellipsize = TextUtils.TruncateAt.END
        })
        nomeLinha.addView(
            TextView(this).apply {
                text = rotuloDoTipo(b.tipo)
                textSize = 10f
                setTypeface(null, Typeface.BOLD)
                setTextColor(Color.parseColor(TelaServidor.LARANJA))
                background = superficie(Color.parseColor("#2A1A10"), dp(8).toFloat())
                setPadding(dp(7), dp(2), dp(7), dp(2))
            },
            LinearLayout.LayoutParams(-2, -2).apply { marginStart = dp(8) }
        )
        row.addView(nomeLinha)

        if (b.pastas.isEmpty()) {
            row.addView(TextView(this).apply {
                text = semPasta
                textSize = 11f
                typeface = Typeface.MONOSPACE
                setTextColor(Color.parseColor(TelaServidor.TEXTO_SUAVE))
                setPadding(0, dp(6), 0, dp(10))
            })
        } else {
            val containerPastas = LinearLayout(this).apply {
                orientation = LinearLayout.VERTICAL
                setPadding(0, dp(6), 0, dp(8))
            }
            b.pastas.forEach { pasta ->
                val itemPasta = LinearLayout(this).apply {
                    orientation = LinearLayout.HORIZONTAL
                    gravity = Gravity.CENTER_VERTICAL
                    setPadding(0, dp(2), 0, dp(2))
                }
                itemPasta.addView(
                    TextView(this).apply {
                        text = pasta
                        textSize = 11f
                        typeface = Typeface.MONOSPACE
                        setTextColor(Color.parseColor(TelaServidor.TEXTO_SUAVE))
                        maxLines = 2
                        ellipsize = TextUtils.TruncateAt.MIDDLE
                    },
                    LinearLayout.LayoutParams(0, -2, 1f).apply { marginEnd = dp(6) }
                )
                if (b.pastas.size > 1) {
                    itemPasta.addView(
                        botao(getString(R.string.remove_folder), TelaServidor.Estilo.CONTORNO, compacto = true) {
                            confirmar(
                                titulo = R.string.confirm_remove_folder_title,
                                mensagem = getString(R.string.confirm_remove_folder_message, pasta, b.nome),
                                acao = R.string.remove_folder
                            ) {
                                aoRemoverPasta(b, pasta)
                            }
                        },
                        LinearLayout.LayoutParams(-2, dp(36))
                    )
                }
                containerPastas.addView(itemPasta)
            }
            row.addView(containerPastas)
        }

        val acoes = if (b.pastas.isEmpty()) {
            linha(
                botao(getString(R.string.choose), TelaServidor.Estilo.TONAL, compacto = true) {
                    aoEscolherPasta(b, false)
                }
            )
        } else {
            linha(
                botao(getString(R.string.add_folder), TelaServidor.Estilo.TONAL, compacto = true) {
                    aoEscolherPasta(b, false)
                },
                botao(getString(R.string.replace_folder), TelaServidor.Estilo.CONTORNO, compacto = true) {
                    aoEscolherPasta(b, true)
                }
            )
        }
        row.addView(acoes)
        row
    }

    private fun abrirDialogoNovaBiblioteca() = with(tela) {
        val layout = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(20), dp(12), dp(20), dp(4))
        }
        val campoNome = EditText(this).apply {
            hint = getString(R.string.library_name_hint)
            setSingleLine(true)
        }
        val tipos = listOf("movies", "tvshows", "anime")
        val rotulos = listOf(
            getString(R.string.type_movies),
            getString(R.string.type_tvshows),
            getString(R.string.type_anime)
        )
        val seletorTipo = Spinner(this).apply {
            adapter = ArrayAdapter(this@with, android.R.layout.simple_spinner_dropdown_item, rotulos)
        }
        layout.addView(campoNome, LinearLayout.LayoutParams(-1, -2).apply { bottomMargin = dp(12) })
        layout.addView(seletorTipo, LinearLayout.LayoutParams(-1, -2))

        MaterialAlertDialogBuilder(this)
            .setTitle(R.string.new_library)
            .setView(layout)
            .setNegativeButton(android.R.string.cancel, null)
            .setPositiveButton(android.R.string.ok) { _, _ ->
                val nome = campoNome.text.toString().trim()
                if (nome.isNotEmpty()) {
                    aoCriarBiblioteca(nome, tipos[seletorTipo.selectedItemPosition])
                }
            }
            .show()
    }
}
