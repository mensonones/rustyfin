package com.rustyfin.server

import org.junit.Assert.assertEquals
import org.junit.Test

class PoliticaTrickplayTest {
    @Test
    fun perfilDesligadoNaoAtivaGeracao() {
        assertEquals("0", PoliticaTrickplay.variaveis(false)["RUSTYFIN_TRICKPLAY"])
    }

    @Test
    fun perfilEconomicoUsaMiniaturasMenoresIntervaloMaiorECota() {
        val env = PoliticaTrickplay.variaveis(true)
        assertEquals("1", env["RUSTYFIN_TRICKPLAY"])
        assertEquals("160", env["RUSTYFIN_TRICKPLAY_WIDTH"])
        assertEquals("30", env["RUSTYFIN_TRICKPLAY_INTERVAL_SECS"])
        assertEquals("67108864", env["RUSTYFIN_TRICKPLAY_MAX_BYTES"])
    }
}
