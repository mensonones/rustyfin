package com.rustyfin.server

import android.content.Context
import java.io.File
import java.security.SecureRandom

/**
 * Senha do painel deste aparelho, criada no primeiro uso. Vai para o servidor como `RUSTYFIN_ADMIN_PASSWORD`, então
 * outro app do celular ou da Wi-Fi não administra o servidor só por alcançar a porta.
 *
 * Fica em `noBackupFilesDir`: privada do app e fora do backup do Android.
 */
internal object SegredoPainel {
    private const val ARQUIVO = "painel.key"
    private const val TAMANHO = 16
    // Sem caracteres que se confundem (0/o, 1/l/i): a pessoa pode precisar digitar a senha no navegador.
    private const val ALFABETO = "abcdefghjkmnpqrstuvwxyz23456789"

    @Synchronized
    fun obter(contexto: Context): String {
        val arquivo = File(contexto.noBackupFilesDir, ARQUIVO)
        val salvo = if (arquivo.isFile) arquivo.readText().trim() else ""
        if (salvo.length == TAMANHO) return salvo
        val sorteio = SecureRandom()
        val novo = String(CharArray(TAMANHO) { ALFABETO[sorteio.nextInt(ALFABETO.length)] })
        arquivo.writeText(novo)
        return novo
    }
}
