package com.rustyfin.server

/** Perfil opcional de miniaturas de avanço; não altera o padrão desligado do APK. */
internal object PoliticaTrickplay {
    fun variaveis(ativo: Boolean): Map<String, String> = mapOf(
        "RUSTYFIN_TRICKPLAY" to (if (ativo) "1" else "0"),
        "RUSTYFIN_TRICKPLAY_WIDTH" to "160",
        "RUSTYFIN_TRICKPLAY_INTERVAL_SECS" to "30",
        "RUSTYFIN_TRICKPLAY_MAX_BYTES" to (64L * 1024 * 1024).toString()
    )
}
