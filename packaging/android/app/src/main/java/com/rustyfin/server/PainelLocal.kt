package com.rustyfin.server

import org.json.JSONArray
import org.json.JSONObject
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL
import java.net.URLEncoder

internal data class Biblioteca(val nome: String, val tipo: String, val pastas: List<String>)

/** Somente no executor da tela. Não usa o endereço da LAN para administrar o aparelho. */
internal object PainelLocal {
    const val LOCAL = "http://127.0.0.1:8097"
    private const val API = "/admin/api/"

    class Falha(val codigo: Int) : IOException()

    fun pedir(rota: String, metodo: String = "GET", dados: JSONObject? = null): String {
        val conexao = URL(LOCAL + rota).openConnection() as HttpURLConnection
        try {
            conexao.requestMethod = metodo
            conexao.connectTimeout = 2500
            conexao.readTimeout = 5000
            conexao.instanceFollowRedirects = false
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

    fun salvar(alvo: Biblioteca, caminho: String, substituir: Boolean) {
        val atual = bibliotecas().firstOrNull { it.nome == alvo.nome }
        val nome = URLEncoder.encode(alvo.nome, "UTF-8")
        when {
            atual == null && alvo.pastas.isEmpty() && !substituir -> {
                val tipo = URLEncoder.encode(alvo.tipo, "UTF-8")
                val pasta = JSONObject().put("Path", caminho)
                val opcoes = JSONObject().put("PathInfos", JSONArray().put(pasta))
                pedir(API + "folders?name=$nome&collectionType=$tipo", "POST",
                    JSONObject().put("LibraryOptions", opcoes))
            }
            atual == null -> throw Falha(404)
            substituir -> {
                // Uma edição concorrente no painel invalida a confirmação dada no celular.
                if (atual.pastas.toSet() != alvo.pastas.toSet()) throw Falha(409)
                pedir(API + "folders/paths", "PUT",
                    JSONObject().put("name", alvo.nome).put("path", caminho))
            }
            caminho !in atual.pastas -> pedir(API + "folders/paths", "POST",
                JSONObject().put("Name", alvo.nome).put("Path", caminho))
        }
    }
}
