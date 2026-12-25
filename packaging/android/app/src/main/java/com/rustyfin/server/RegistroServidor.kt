package com.rustyfin.server

import android.os.Handler
import android.os.Looper
import java.io.File
import java.io.IOException
import java.util.ArrayDeque
import java.util.concurrent.atomic.AtomicBoolean

/** A leitura do painel nunca disputa o bloqueio de gravação em disco. */
internal object RegistroServidor {
    private const val LIMITE = 512 * 1024
    private val linhas = ArrayDeque<String>()
    private val principal = Handler(Looper.getMainLooper())
    private val pendente = AtomicBoolean()

    fun ler() = synchronized(linhas) { linhas.joinToString("\n") }

    @Synchronized
    fun gravar(pasta: File, mensagem: String) {
        val linha = mensagem.take(4096)
        synchronized(linhas) {
            if (linhas.size >= 120) linhas.removeFirst()
            linhas.addLast(linha)
        }
        if (pendente.compareAndSet(false, true)) {
            principal.postDelayed({
                pendente.set(false)
                RustyfinService.onStateChanged?.invoke()
            }, 350)
        }
        try {
            val atual = File(pasta, "rustyfin.log")
            val bytes = (linha + "\n").toByteArray()
            if (atual.length() + bytes.size > LIMITE) {
                val anterior = File(pasta, "rustyfin.log.1")
                if (!atual.renameTo(anterior)) atual.writeBytes(byteArrayOf())
            }
            atual.appendBytes(bytes)
        } catch (_: IOException) {
            // Com disco cheio o diagnóstico continua disponível na memória.
        }
    }
}
