package com.rustyfin.server

import android.util.Base64
import org.json.JSONArray
import org.json.JSONObject
import java.io.IOException
import java.io.File
import java.net.HttpURLConnection
import java.net.Proxy
import java.net.URL
import java.net.URLEncoder

internal data class Biblioteca(
    val nome: String, val tipo: String, val pastas: List<String>, val id: String = ""
)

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
    val tmdbIdioma: String,
    val scanCompleto: Boolean? = null,
    val scanRaizesIndisponiveis: Int = 0
)

internal data class DiagnosticoServidor(
    val ram: Long?,
    val cpu: Double?,
    val discoLivre: Long?,
    val cache: Long?,
    val reproduzindo: Int,
    val sessoesHls: Int,
    val falhas: Long
)

internal data class SessaoCliente(
    val id: Long,
    val userName: String,
    val client: String,
    val device: String,
    val lastUsed: Long,
    val reproducao: ReproducaoCliente? = null
)

internal data class ReproducaoCliente(
    val titulo: String,
    val modo: String,
    val protocolo: String,
    val origemModo: String,
    val posicao: Long?,
    val duracao: Long?,
    val pausado: Boolean?,
    val video: String,
    val audio: String,
    val bitrate: Long?,
    val plano: String,
    val motivos: List<String>
) {
    companion object {
        fun ler(p: JSONObject): ReproducaoCliente {
            fun texto(obj: JSONObject?, chave: String): String =
                if (obj == null || obj.isNull(chave)) "" else obj.optString(chave)
            fun numero(chave: String): Long? =
                if (p.isNull(chave)) null else p.optLong(chave).takeIf { it >= 0 }
            val plano = p.optJSONObject("plano")
            val motivos = plano?.optJSONArray("motivos")
            return ReproducaoCliente(
                titulo = texto(p, "titulo"),
                modo = texto(p, "modo"),
                protocolo = texto(p, "protocolo"),
                origemModo = texto(p, "origemModo"),
                posicao = numero("positionTicks"),
                duracao = numero("durationTicks"),
                pausado = if (p.isNull("isPaused")) null else p.optBoolean("isPaused"),
                video = texto(p, "videoCodec"),
                audio = texto(p, "audioCodec"),
                bitrate = numero("sourceBitrate"),
                plano = texto(plano, "modo"),
                motivos = List(motivos?.length() ?: 0) { motivos?.optString(it).orEmpty() }
            )
        }
    }
}

internal data class UsuarioResumo(
    val id: String,
    val nome: String,
    val isAdmin: Boolean,
    val hasPassword: Boolean,
    val isDisabled: Boolean,
    val allLibraries: Boolean,
    val libraries: List<String>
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

    fun pedir(
        rota: String, metodo: String = "GET", dados: JSONObject? = null, timeoutLeitura: Int = 5000
    ): String {
        val conexao = conectar(rota, metodo, timeoutLeitura)
        try {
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

    private fun conectar(rota: String, metodo: String, timeoutLeitura: Int): HttpURLConnection =
        (URL(LOCAL + rota).openConnection(Proxy.NO_PROXY) as HttpURLConnection).apply {
            requestMethod = metodo
            connectTimeout = 2500
            readTimeout = timeoutLeitura
            instanceFollowRedirects = false
            senha?.let {
                val credencial = Base64.encodeToString("app:$it".toByteArray(), Base64.NO_WRAP)
                setRequestProperty("Authorization", "Basic $credencial")
            }
        }

    /** Copia apenas imagens autenticadas e limitadas em tamanho, sem alocá-las inteiras no heap. */
    fun baixarImagem(rota: String, destino: File, limite: Long) {
        require(limite > 0)
        val conexao = conectar(rota, "GET", 5000)
        try {
            conexao.useCaches = false
            conexao.setRequestProperty("Accept", "image/*")
            val codigo = conexao.responseCode
            if (codigo !in 200..299) throw Falha(codigo)
            if (conexao.contentType?.startsWith("image/", ignoreCase = true) != true ||
                (conexao.getHeaderField("Content-Length")?.toLongOrNull() ?: -1L) > limite) throw IOException()
            conexao.inputStream.use { entrada ->
                destino.outputStream().use { saida ->
                    val buffer = ByteArray(16 * 1024)
                    var total = 0L
                    while (true) {
                        if (Thread.currentThread().isInterrupted) throw IOException()
                        val n = entrada.read(buffer)
                        if (n < 0) break
                        total += n
                        if (total > limite) throw IOException()
                        saida.write(buffer, 0, n)
                    }
                }
            }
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
            tmdbIdioma = tmdb.optString("language", ""),
            scanCompleto = if (scan.isNull("lastComplete")) null else scan.optBoolean("lastComplete"),
            scanRaizesIndisponiveis = scan.optInt("unavailableRoots", 0)
        )
    }

    fun diagnostico(): DiagnosticoServidor {
        val j = JSONObject(pedir(API + "diagnostico"))
        val r = j.optJSONObject("resources") ?: JSONObject()
        val sessoes = j.optJSONObject("sessions") ?: JSONObject()
        fun bytes(chave: String): Long? =
            if (r.isNull(chave)) null else r.optLong(chave, -1L).takeIf { it >= 0 }
        val cpu = if (r.isNull("cpuPercent")) null else
            r.optDouble("cpuPercent").takeIf { it.isFinite() && it >= 0 }
        return DiagnosticoServidor(
            ram = bytes("rssBytes"),
            cpu = cpu,
            discoLivre = bytes("diskFreeBytes"),
            cache = bytes("regenerableCacheBytes"),
            reproduzindo = sessoes.optInt("playing"),
            sessoesHls = sessoes.optInt("hls"),
            falhas = j.optLong("failureCount")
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
            Biblioteca(
                item.getString("Name"), tipo, List(locais.length()) { locais.getString(it) },
                item.optString("Id")
            )
        }
    }

    fun criarBiblioteca(nome: String, tipo: String) {
        val n = URLEncoder.encode(nome.trim(), "UTF-8")
        val t = URLEncoder.encode(tipo, "UTF-8")
        pedir(API + "folders?name=$n&collectionType=$t", "POST", JSONObject())
    }

    private fun codificar(valor: String): String = URLEncoder.encode(valor, "UTF-8")

    private fun conferirBiblioteca(alvo: Biblioteca) {
        if (!PoliticaAdministracao.bibliotecaAtual(alvo, bibliotecas())) throw Falha(409)
    }

    fun renomearBiblioteca(alvo: Biblioteca, novoNome: String) {
        conferirBiblioteca(alvo)
        pedir(API + "folders/name?name=${codificar(alvo.nome)}&newName=${codificar(novoNome.trim())}", "POST")
    }

    fun excluirBiblioteca(alvo: Biblioteca) {
        conferirBiblioteca(alvo)
        pedir(API + "folders?name=${codificar(alvo.nome)}", "DELETE")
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
                lastUsed = s.optLong("lastUsed", 0L),
                reproducao = s.optJSONObject("playback")?.let { ReproducaoCliente.ler(it) }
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
                isDisabled = u.optBoolean("isDisabled", false),
                allLibraries = u.getBoolean("allLibraries"),
                libraries = u.getJSONArray("libraries").let { libs ->
                    List(libs.length()) { libs.getString(it) }
                }
            )
        }
    }

    fun criarUsuario(nome: String, senha: String, admin: Boolean) {
        pedir(API + "users", "POST", JSONObject()
            .put("name", nome.trim()).put("password", senha).put("isAdmin", admin))
    }

    fun renomearUsuario(id: String, nome: String) {
        pedir(API + "users/${codificar(id)}/rename", "POST", JSONObject().put("name", nome.trim()))
    }

    fun alterarSenhaUsuario(id: String, senha: String) {
        pedir(API + "users/${codificar(id)}/password", "POST", JSONObject().put("password", senha))
    }

    fun excluirUsuario(id: String) {
        pedir(API + "users/${codificar(id)}", "DELETE")
    }

    fun salvarPolitica(
        anterior: UsuarioResumo, bibliotecasAnteriores: List<Biblioteca>,
        admin: Boolean, desativado: Boolean, todas: Boolean, permitidas: List<String>
    ) {
        val atual = usuarios().firstOrNull { it.id == anterior.id } ?: throw Falha(404)
        val libsAtuais = bibliotecas()
        if (!PoliticaAdministracao.politicaAtual(anterior, atual) ||
            !PoliticaAdministracao.mesmasBibliotecas(bibliotecasAnteriores, libsAtuais)
        ) throw Falha(409)
        pedir(API + "users/${codificar(anterior.id)}/policy", "POST", JSONObject()
            .put("isAdmin", admin).put("isDisabled", desativado)
            .put("allLibraries", todas).put("libraries", JSONArray(permitidas)))
    }

    fun autorizarQuickConnect(codigo: String, id: String) {
        require(PoliticaAdministracao.codigoValido(codigo))
        pedir(API + "quickconnect/authorize", "POST",
            JSONObject().put("code", codigo).put("userId", id))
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
