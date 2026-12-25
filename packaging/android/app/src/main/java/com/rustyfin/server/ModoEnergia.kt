package com.rustyfin.server

/** Perfis de energia e desempenho do servidor no Android. */
enum class ModoEnergia(
    val id: String,
    val scanIntervalSecs: Long,
    val maxTranscodes: Int,
    val locksSempreAtivos: Boolean,
    val janelaInatividadeSegs: Long,
) {
    /** Reduz atividades em segundo plano, prioriza Direct Play e libera locks quando ocioso. */
    ECONOMICO(
        id = "economico",
        scanIntervalSecs = 0L,
        maxTranscodes = 1,
        locksSempreAtivos = false,
        janelaInatividadeSegs = 180L,
    ),

    /** Equilibra consumo e responsividade: varredura a cada 15 min e locks sob demanda. */
    EQUILIBRADO(
        id = "equilibrado",
        scanIntervalSecs = 900L,
        maxTranscodes = 1,
        locksSempreAtivos = false,
        janelaInatividadeSegs = 300L,
    ),

    /** Destinado ao aparelho no carregador: até 2 transcodificações e locks mantidos. */
    DESEMPENHO(
        id = "desempenho",
        scanIntervalSecs = 300L,
        maxTranscodes = 2,
        locksSempreAtivos = true,
        janelaInatividadeSegs = 600L,
    );

    companion object {
        fun deId(id: String?): ModoEnergia =
            entries.firstOrNull { it.id == id } ?: EQUILIBRADO
    }
}
