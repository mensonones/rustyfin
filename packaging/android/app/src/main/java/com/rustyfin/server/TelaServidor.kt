package com.rustyfin.server

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.res.ColorStateList
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.Drawable
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.RippleDrawable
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
import androidx.appcompat.app.AppCompatActivity
import com.google.android.material.dialog.MaterialAlertDialogBuilder

abstract class TelaServidor : AppCompatActivity() {
    protected lateinit var statusPill: LinearLayout
    protected lateinit var statusDot: View
    protected lateinit var statusText: TextView
    protected lateinit var logText: TextView
    protected lateinit var logScroll: ScrollView

    protected companion object {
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


    protected fun pagina() = LinearLayout(this).apply {
        orientation = LinearLayout.VERTICAL
    }

    protected fun LinearLayout.bloco(view: View) {
        addView(view, LinearLayout.LayoutParams(-1, -2).apply { bottomMargin = dp(14) })
    }

    protected fun texto(conteudo: String = "") = rotuloPequeno(conteudo).apply {
        textSize = 14f
        setLineSpacing(0f, 1.12f)
        setPadding(0, dp(6), 0, dp(6))
    }

    protected fun linha(vararg vistas: View) = LinearLayout(this).apply {
        gravity = Gravity.CENTER_VERTICAL
        vistas.forEachIndexed { i, vista ->
            addView(vista, LinearLayout.LayoutParams(0, -2, 1f).apply {
                if (i > 0) marginStart = dp(8)
            })
        }
    }

    protected fun confirmar(titulo: Int, mensagem: String, acao: Int, executar: () -> Unit) {
        MaterialAlertDialogBuilder(this)
            .setTitle(titulo)
            .setMessage(mensagem)
            .setNegativeButton(android.R.string.cancel, null)
            .setPositiveButton(acao) { _, _ -> executar() }
            .show()
    }

    protected fun View.habilitar(ativo: Boolean) {
        isEnabled = ativo
        alpha = if (ativo) 1f else 0.45f
    }

    protected fun montarCabecalho(): View {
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

    protected fun montarCartaoLogs(): View {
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
            LinearLayout.LayoutParams.WRAP_CONTENT, dp(48)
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
            isNestedScrollingEnabled = true
            isVerticalScrollBarEnabled = true
            isSmoothScrollingEnabled = true
            addView(logText)
        }
        cartao.addView(logScroll, LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT, dp(235)
        ))
        return cartao
    }

    // ---- Componentes visuais

    protected enum class Estilo { PRIMARIO, TONAL, CONTORNO, AVISO }

    protected fun dp(v: Int): Int = (v * resources.displayMetrics.density).toInt()

    protected fun superficie(cor: Int, raio: Float, borda: Int? = null): GradientDrawable =
        GradientDrawable().apply {
            setColor(cor)
            cornerRadius = raio
            if (borda != null) setStroke(dp(1), borda)
        }

    /** Fundo com o efeito de toque (ripple) do sistema, recortado pelos cantos arredondados. */
    protected fun comToque(fundo: Drawable, raio: Float): RippleDrawable {
        val mascara = superficie(Color.WHITE, raio)
        return RippleDrawable(ColorStateList.valueOf(Color.argb(56, 255, 255, 255)), fundo, mascara)
    }

    protected fun cartao(destaque: Boolean = false): LinearLayout = LinearLayout(this).apply {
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

    protected fun tituloDeCartao(texto: String): TextView = TextView(this).apply {
        text = texto
        textSize = 15f
        setTypeface(Typeface.create("sans-serif-medium", Typeface.BOLD))
        setTextColor(Color.parseColor(TEXTO))
    }

    protected fun rotuloPequeno(texto: String): TextView = TextView(this).apply {
        text = texto
        textSize = 11f
        letterSpacing = 0.03f
        setTextColor(Color.parseColor(TEXTO_SUAVE))
    }

    /** Botão leve (sem o estilo do tema), com ripple, leve encolhida ao tocar e vibração curta. */
    protected fun botao(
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
        minHeight = dp(48)
        maxLines = 2
        ellipsize = TextUtils.TruncateAt.END
        val h = if (compacto) dp(8) else dp(12)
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

    protected fun aplicarEstilo(view: TextView, estilo: Estilo, corPrimaria: Int? = null) {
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
    protected fun animarEntrada(views: List<View>) {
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

    protected fun toast(texto: String) {
        Toast.makeText(this, texto, Toast.LENGTH_SHORT).show()
    }

    protected fun copiar(rotulo: String, texto: String) {
        val clipboard = getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
        clipboard.setPrimaryClip(ClipData.newPlainText(rotulo, texto))
    }

    /** Copia as últimas [LINHAS_PARA_COPIAR] linhas do log (para colar numa conversa ou num relato de erro). */
    protected fun copiarUltimasLinhas() {
        val linhas = RustyfinService.getLogs().lines().filter { it.isNotBlank() }.takeLast(LINHAS_PARA_COPIAR)
        if (linhas.isEmpty()) {
            toast(getString(R.string.logs_empty))
            return
        }
        copiar(getString(R.string.server_logs), linhas.joinToString("\n"))
        toast(getString(R.string.logs_copied, linhas.size))
    }

    protected fun versaoDoApp(): String = try {
        "v" + (packageManager.getPackageInfo(packageName, 0).versionName ?: "")
    } catch (_: Exception) {
        ""
    }


}
