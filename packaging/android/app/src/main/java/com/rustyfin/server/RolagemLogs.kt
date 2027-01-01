package com.rustyfin.server

import android.content.Context
import android.view.MotionEvent
import android.widget.ScrollView

/** Isola os gestos da área de logs e a rolagem automática, sem mover o foco da tela. */
internal class RolagemLogs(context: Context) : ScrollView(context) {
    private val estado = EstadoRolagemLogs()
    val gestoAtivo: Boolean get() = estado.gestoAtivo

    init {
        // Um arrasto iniciado no log não deve transferir distância ou fling ao ScrollView pai.
        isNestedScrollingEnabled = false
    }

    override fun dispatchTouchEvent(event: MotionEvent): Boolean {
        val inicio = event.actionMasked == MotionEvent.ACTION_DOWN
        val fim = event.actionMasked == MotionEvent.ACTION_UP ||
            event.actionMasked == MotionEvent.ACTION_CANCEL
        if (inicio) {
            estado.iniciarGesto()
            // Antes de o TextView selecionável receber o DOWN: vale mesmo nas bordas do log.
            parent?.requestDisallowInterceptTouchEvent(true)
        }
        var consumido = false
        try {
            consumido = super.dispatchTouchEvent(event)
            return consumido
        } finally {
            if (fim || (inicio && !consumido)) {
                estado.encerrarGesto()
                parent?.requestDisallowInterceptTouchEvent(false)
            }
        }
    }

    fun pertoDoFim(tolerancia: Int): Boolean =
        estado.pertoDoFim(scrollY, alturaVisivel(), getChildAt(0)?.height ?: 0, tolerancia)

    fun solicitarFim() {
        estado.solicitarFim()
        requestLayout()
    }

    private fun alturaVisivel(): Int = (height - paddingTop - paddingBottom).coerceAtLeast(0)

    override fun onLayout(changed: Boolean, l: Int, t: Int, r: Int, b: Int) {
        super.onLayout(changed, l, t, r, b)
        if (estado.consumirPedidoDeFim()) {
            val fim = ((getChildAt(0)?.height ?: 0) - alturaVisivel()).coerceAtLeast(0)
            // fullScroll pede foco e pode fazer o ancestral rolar também. Só move esta área.
            scrollTo(0, fim)
        }
    }
}

/** Acompanhamento do fim separado dos eventos Android para testes unitários. */
internal class EstadoRolagemLogs {
    var gestoAtivo: Boolean = false
        private set
    private var seguirFim = false

    fun iniciarGesto() {
        gestoAtivo = true
        seguirFim = false
    }

    fun encerrarGesto() {
        gestoAtivo = false
    }

    fun pertoDoFim(posicao: Int, alturaVisivel: Int, alturaConteudo: Int, tolerancia: Int): Boolean =
        !gestoAtivo && alturaConteudo.toLong() - alturaVisivel - posicao <= tolerancia

    fun solicitarFim() {
        if (!gestoAtivo) seguirFim = true
    }

    fun consumirPedidoDeFim(): Boolean {
        val seguir = seguirFim && !gestoAtivo
        seguirFim = false
        return seguir
    }
}
