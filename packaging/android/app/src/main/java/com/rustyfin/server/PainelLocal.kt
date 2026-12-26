package com.rustyfin.server

import android.util.Base64
import org.json.JSONArray
import org.json.JSONObject
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL
import java.net.URLEncoder

internal data class Biblioteca(val nome: String, val tipo: String, val pastas: List<String>)

internal data class StatusServidor(
    val versao: String,
    val nomeServidor: String,
    val porta: Int,
    val discovery: Boolean,
    val usuarios: Int,
    val filmes: Int,
    val series: Int,
    val episodios: Int,
    val bibliotecas: Int,
    val scanAtivo: Boolean,
    val scanUltimoTotal: Int,
    val ffmpegDisponivel: Boolean,
    val encoder: String,
    val maxTranscodes: Int,
    val tmdbConfigurado: Boolean,
    val tmdbIdioma: String
)

internal data class SessaoCliente(
    val id: Long,
    val userName: String,
    val client: String,
    val device: String,
    val lastUsed: Long
)

internal data class UsuarioResumo(
    val id: String,
    val nome: String,
    val isAdmin: Boolean,
    val hasPassword: Boolean,
    val isDisabled: Boolean
)

internal data class ConfigServidor(
    val serverName: String,
    val scanIntervalSecs: Long,
    val maxTranscodes: Int,
    val tmdbConfigured: Boolean,
    val tmdbLanguage: String,
    val opensubtitlesConfigured: Boolean
)

/** Somente no executor da tela. Não usa o endereço da LAN para administrar o aparelho. */
internal object PainelLocal {
    const val LOCAL = "http://127.0.0.1:8097"
    private const val API = "/admin/api/"

    /** Senha do painel ([SegredoPainel]); o serviço a define antes de subir o servidor. */
    @Volatile var senha: String? = null

    class Falha(val codigo: Int) : IOException()

    fun pedir(rota: String, metodo: String = "GET", dados: JSONObject? = null): String {
        val conexao = URL(LOCAL + rota).openConnection() as HttpURLConnection
        try {
            conexao.requestMethod = metodo
            conexao.connectTimeout = 2500
            conexao.readTimeout = 5000
            conexao.instanceFollowRedirects = false
            senha?.let {
                val credencial = Base64.encodeToString("app:$it".toByteArray(), Base64.NO_WRAP)
                conexao.setRequestProperty("Authorization", "Basic $credencial")
            }
            if (dados != null) {
                conexao.doOutput = true
                conexao.setRequestProperty("Content-Type", "application/json")
                conexao.outputStream.bufferedWriter().use { it.write(dados.toString()) }
            }
            val codigo = conexao.responseCode
            if (codigo !in 200..299) throw Falha(codigo)
            return conexao.inputStream.bufferedReader().use { it.readText() }
        } finally {
            conexao.disconnect()
        }
    }

    fun status(): StatusServidor {
        val j = JSONObject(pedir(API + "status"))
        val itens = j.optJSONObject("items") ?: JSONObject()
        val scan = j.optJSONObject("scan") ?: JSONObject()
        val ff = j.optJSONObject("ffmpeg") ?: JSONObject()
        val tmdb = j.optJSONObject("tmdb") ?: JSONObject()
        return StatusServidor(
            versao = j.optString("version", ""),
            nomeServidor = j.optString("serverName", "Rustyfin"),
            porta = j.optInt("port", RustyfinService.PORTA),
            discovery = j.optBoolean("discovery", false),
            usuarios = j.optInt("users", 0),
            filmes = itens.optInt("movies", 0),
            series = itens.optInt("series", 0),
            episodios = itens.optInt("episodes", 0),
            bibliotecas = j.optInt("libraries", 0),
            scanAtivo = scan.optBoolean("running", false),
            scanUltimoTotal = scan.optInt("lastFiles", 0),
            ffmpegDisponivel = ff.optBoolean("available", false),
            encoder = ff.optString("encoder", "-"),
            maxTranscodes = ff.optInt("maxTranscodes", 1),
            tmdbConfigurado = tmdb.optBoolean("configured", false),
            tmdbIdioma = tmdb.optString("language", "")
        )
    }

    fun varrerAgora() {
        pedir(API + "scan", "POST")
    }

    fun bibliotecas(): List<Biblioteca> {
        val lista = JSONArray(pedir(API + "folders"))
        return List(lista.length()) { indice ->
            val item = lista.getJSONObject(indice)
            val locais = item.optJSONArray("Locations") ?: JSONArray()
            val tipo = item.optString("RustyfinType").ifEmpty {
                item.optString("CollectionType", "movies")
            }
            Biblioteca(item.getString("Name"), tipo, List(locais.length()) { locais.getString(it) })
        }
    }

    fun criarBiblioteca(nome: String, tipo: String) {
        val n = URLEncoder.encode(nome.trim(), "UTF-8")
        val t = URLEncoder.encode(tipo, "UTF-8")
        pedir(API + "folders?name=$n&collectionType=$t", "POST", JSONObject())
    }

    fun removerPasta(nomeBiblioteca: String, caminho: String) {
        val n = URLEncoder.encode(nomeBiblioteca, "UTF-8")
        val p = URLEncoder.encode(caminho, "UTF-8")
        pedir(API + "folders/paths?name=$n&path=$p", "DELETE")
    }

    fun salvar(alvo: Biblioteca, caminho: String, substituir: Boolean) {
        val atual = bibliotecas().firstOrNull { it.nome == alvo.nome }
        val nome = URLEncoder.encode(alvo.nome, "UTF-8")
        when {
            atual == null && alvo.pastas.isEmpty() && !substituir -> {
                val tipo = URLEncoder.encode(alvo.tipo, "UTF-8")
                val pasta = JSONObject().put("Path", caminho)
                val opcoes = JSONObject().put("PathInfos", JSONArray().put(pasta))
                pedir(
                    API + "folders?name=$nome&collectionType=$tipo",
                    "POST",
                    JSONObject().put("LibraryOptions", opcoes)
                )
            }
            atual == null -> throw Falha(404)
            substituir -> {
                // Uma edição concorrente no painel invalida a confirmação dada no celular.
                if (atual.pastas.toSet() != alvo.pastas.toSet()) throw Falha(409)
                pedir(
                    API + "folders/paths",
                    "PUT",
                    JSONObject().put("name", alvo.nome).put("path", caminho)
                )
            }
            caminho !in atual.pastas -> pedir(
                API + "folders/paths",
                "POST",
                JSONObject().put("Name", alvo.nome).put("Path", caminho)
            )
        }
    }

    fun sessoes(): List<SessaoCliente> {
        val lista = JSONArray(pedir(API + "sessions"))
        return List(lista.length()) { i ->
            val s = lista.getJSONObject(i)
            SessaoCliente(
                id = s.optLong("id", 0L),
                userName = s.optString("userName", "-"),
                client = s.optString("client", ""),
                device = s.optString("device", ""),
                lastUsed = s.optLong("lastUsed", 0L)
            )
        }
    }

    fun revogarSessao(id: Long) {
        pedir(API + "sessions/$id", "DELETE")
    }

    fun revogarTodasSessoes() {
        pedir(API + "sessions", "DELETE")
    }

    fun usuarios(): List<UsuarioResumo> {
        val lista = JSONArray(pedir(API + "users"))
        return List(lista.length()) { i ->
            val u = lista.getJSONObject(i)
            UsuarioResumo(
                id = u.optString("id", ""),
                nome = u.optString("name", ""),
                isAdmin = u.optBoolean("isAdmin", false),
                hasPassword = u.optBoolean("hasPassword", false),
                isDisabled = u.optBoolean("isDisabled", false)
            )
        }
    }

    fun configuracoes(): ConfigServidor {
        val j = JSONObject(pedir(API + "settings"))
        return ConfigServidor(
            serverName = j.optString("serverName", "Rustyfin"),
            scanIntervalSecs = j.optLong("scanIntervalSecs", 300L),
            maxTranscodes = j.optInt("maxTranscodes", 1),
            tmdbConfigured = j.optBoolean("tmdbConfigured", false),
            tmdbLanguage = j.optString("tmdbLanguage", "en-US"),
            opensubtitlesConfigured = j.optBoolean("opensubtitlesConfigured", false)
        )
    }

    fun salvarConfiguracoes(payload: JSONObject) {
        pedir(API + "settings", "PUT", payload)
    }
}
