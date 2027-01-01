package com.rustyfin.server

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class EstadoRolagemLogsTest {
    @Test
    fun acompanhaSomentePertoDoFim() {
        val estado = EstadoRolagemLogs()
        assertTrue(estado.pertoDoFim(700, 300, 1000, 48))
        assertTrue(estado.pertoDoFim(660, 300, 1000, 48))
        assertFalse(estado.pertoDoFim(500, 300, 1000, 48))
        assertTrue(estado.pertoDoFim(0, 300, 50, 48))
    }

    @Test
    fun gestoCancelaPedidoPendenteEPausaAcompanhamento() {
        val estado = EstadoRolagemLogs()
        estado.solicitarFim()
        estado.iniciarGesto()
        assertTrue(estado.gestoAtivo)
        assertFalse(estado.pertoDoFim(700, 300, 1000, 48))
        assertFalse(estado.consumirPedidoDeFim())
        estado.solicitarFim()
        estado.encerrarGesto()
        assertFalse(estado.gestoAtivo)
        assertFalse(estado.consumirPedidoDeFim())
    }

    @Test
    fun depoisDoGestoPodeAcompanharNovamenteSemRepetirPedido() {
        val estado = EstadoRolagemLogs()
        estado.iniciarGesto()
        estado.encerrarGesto()
        assertTrue(estado.pertoDoFim(700, 300, 1000, 48))
        estado.solicitarFim()
        assertTrue(estado.consumirPedidoDeFim())
        assertFalse(estado.consumirPedidoDeFim())
    }
}
