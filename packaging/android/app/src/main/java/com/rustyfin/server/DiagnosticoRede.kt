package com.rustyfin.server

import org.json.JSONObject
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.HttpURLConnection
import java.net.InetAddress
import java.net.URL

internal data class ItemDiagnostico(
    val titulo: String,
    val ok: Boolean,
    val detalhe: String
)

/** Executa testes reais de conectividade (local, LAN, UDP 7359) e compatibilidade com clientes Jellyfin. */
internal object DiagnosticoRede {

    fun executar(ipLan: String, porta: Int, webConfigurado: Boolean): List<ItemDiagnostico> {
        val resultados = mutableListOf<ItemDiagnostico>()

        // 1. API Local
        val local = ping("http://127.0.0.1:$porta/System/Ping")
        resultados.add(
            ItemDiagnostico(
                titulo = "API Local",
                ok = local.first,
                detalhe = local.second
            )
        )

        // 2. Acesso na rede local (LAN)
        if (ipLan == "127.0.0.1" || ipLan.isBlank()) {
            resultados.add(
                ItemDiagnostico(
                    titulo = "Rede local (LAN)",
                    ok = false,
                    detalhe = "Sem IP de Wi-Fi/Ethernet"
                )
            )
        } else {
            val lan = ping("http://$ipLan:$porta/System/Ping")
            resultados.add(
                ItemDiagnostico(
                    titulo = "Rede local ($ipLan)",
                    ok = lan.first,
                    detalhe = lan.second
                )
            )
        }

        // 3. Descoberta automática UDP (porta 7359)
        val udp = testarDescobertaUdp()
        resultados.add(
            ItemDiagnostico(
                titulo = "Descoberta UDP (7359)",
                ok = udp.first,
                detalhe = udp.second
            )
        )

        // 4. Compatibilidade com clientes Jellyfin (Moonfin, Swiftfin, Findroid, JMP)
        val compat = testarCompatibilidadeClientes(porta)
        resultados.add(
            ItemDiagnostico(
                titulo = "Clientes Jellyfin",
                ok = compat.first,
                detalhe = compat.second
            )
        )

        // 5. Encoder de vídeo ativo (MediaCodec hardware vs libx264 software)
        val enc = try {
            val st = PainelLocal.status()
            if (!st.ffmpegDisponivel) {
                false to "FFmpeg indisponível"
            } else {
                val tipo = if (st.encoder == "h264_mediacodec") "hardware" else "software"
                true to "${st.encoder} ($tipo)"
            }
        } catch (e: Exception) {
            false to (e.message ?: "indisponível")
        }
        resultados.add(
            ItemDiagnostico(
                titulo = "Encoder de vídeo",
                ok = enc.first,
                detalhe = enc.second
            )
        )

        // 6. Jellyfin Web (quando configurado)
        if (webConfigurado) {
            val web = ping("http://127.0.0.1:$porta/web/index.html")
            resultados.add(
                ItemDiagnostico(
                    titulo = "Jellyfin Web (/web/)",
                    ok = web.first,
                    detalhe = web.second
                )
            )
        }

        return resultados
    }

    private fun ping(url: String): Pair<Boolean, String> {
        val inicio = System.currentTimeMillis()
        return try {
            val conn = (URL(url).openConnection() as HttpURLConnection).apply {
                requestMethod = "GET"
                connectTimeout = 1500
                readTimeout = 1500
                instanceFollowRedirects = false
            }
            try {
                val code = conn.responseCode
                val ms = System.currentTimeMillis() - inicio
                if (code in 200..299) {
                    true to "HTTP $code (${ms} ms)"
                } else {
                    false to "HTTP $code"
                }
            } finally {
                conn.disconnect()
            }
        } catch (e: Exception) {
            false to (e.message ?: "sem resposta")
        }
    }

    private fun testarDescobertaUdp(): Pair<Boolean, String> {
        return try {
            DatagramSocket().use { socket ->
                socket.soTimeout = 1500
                val msg = "who is JellyfinServer?".toByteArray(Charsets.UTF_8)
                val alvo = InetAddress.getByName("127.0.0.1")
                socket.send(DatagramPacket(msg, msg.size, alvo, 7359))
                val buf = ByteArray(1024)
                val resposta = DatagramPacket(buf, buf.size)
                socket.receive(resposta)
                val texto = String(resposta.data, 0, resposta.length, Charsets.UTF_8)
                val json = JSONObject(texto)
                val addr = json.optString("Address", "")
                val nome = json.optString("Name", "")
                if (addr.isNotBlank()) {
                    true to "$nome ($addr)"
                } else {
                    true to "OK"
                }
            }
        } catch (e: Exception) {
            false to (e.message ?: "sem resposta UDP")
        }
    }

    private fun testarCompatibilidadeClientes(porta: Int): Pair<Boolean, String> {
        val base = "http://127.0.0.1:$porta"
        var versaoAnunciada = "?"
        val infoOk = try {
            val texto = lerTexto("$base/System/Info/Public")
            val json = JSONObject(texto)
            versaoAnunciada = json.optString("Version", "?")
            versaoAnunciada.isNotBlank()
        } catch (_: Exception) {
            false
        }

        val rotas = listOf(
            "/Users/Public",
            "/Branding/Configuration",
            "/QuickConnect/Enabled"
        )
        var okCount = if (infoOk) 1 else 0
        for (rota in rotas) {
            if (ping("$base$rota").first) okCount++
        }
        val total = rotas.size + 1
        val tudoOk = okCount == total
        return tudoOk to "API v$versaoAnunciada ($okCount/$total rotas OK)"
    }

    private fun lerTexto(url: String): String {
        val conn = (URL(url).openConnection() as HttpURLConnection).apply {
            requestMethod = "GET"
            connectTimeout = 1500
            readTimeout = 1500
        }
        try {
            if (conn.responseCode !in 200..299) throw RuntimeException("HTTP ${conn.responseCode}")
            return conn.inputStream.bufferedReader().use { it.readText() }
        } finally {
            conn.disconnect()
        }
    }
}
