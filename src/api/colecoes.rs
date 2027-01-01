//! Coleções de filmes nos apps: itens `BoxSet` e a pasta "Coleções" (`CollectionFolder` do tipo `boxsets`).
//!
//! Como no Jellyfin, os filmes continuam na biblioteca de filmes; a coleção é um item a mais que os reúne. Só
//! contam os filmes das bibliotecas que o usuário pode ver.

use crate::{
    api::{
        images::image_tag,
        items::{db_err, escape_like, ItemQuery},
    },
    colecoes::{id_da_pasta, MIN_FILMES},
    config::AppConfig,
    db::DbPool,
    models::{BaseItemDto, QueryResult, UserItemDataDto},
    users::AuthUser,
};
use axum::{http::StatusCode, Json};
use sqlx::FromRow;
use std::collections::HashMap;

#[derive(FromRow)]
struct Linha {
    id: String,
    nome: String,
    sinopse: Option<String>,
    poster: Option<String>,
    backdrop: Option<String>,
    filmes: i64,
    nao_vistos: i64,
    ano: Option<i32>,
}

#[derive(Default)]
struct Filtro<'a> {
    biblioteca: Option<&'a str>,
    colecao: Option<&'a str>,
    busca: Option<&'a str>,
}

/// Coleções visíveis ao usuário, com paginação e ordenação (nome, data de inclusão ou aleatória).
async fn buscar(
    pool: &DbPool,
    usuario: &AuthUser,
    filtro: &Filtro<'_>,
    ordem: &[String],
    decrescente: bool,
    limite: Option<i64>,
    inicio: i64,
) -> Result<(Vec<Linha>, i64), sqlx::Error> {
    let mut condicoes = String::new();
    let mut valores: Vec<String> = Vec::new();
    if let Some((sql, binds)) = usuario.library_clause("i.library_id") {
        condicoes.push_str(&format!(" AND {sql}"));
        valores.extend(binds);
    }
    if let Some(biblioteca) = filtro.biblioteca {
        condicoes.push_str(" AND i.library_id = ?");
        valores.push(biblioteca.to_owned());
    }
    if let Some(colecao) = filtro.colecao {
        condicoes.push_str(" AND c.id = ?");
        valores.push(colecao.to_owned());
    }
    if let Some(busca) = filtro.busca {
        condicoes.push_str(" AND c.nome LIKE ? ESCAPE '\\'");
        valores.push(format!("%{}%", escape_like(busca)));
    }
    let base = format!(
        r"
        SELECT c.id, c.nome, c.sinopse, c.poster, c.backdrop, COUNT(*) AS filmes,
               SUM(CASE WHEN IFNULL(p.is_played, 0) = 0 THEN 1 ELSE 0 END) AS nao_vistos,
               MIN(i.production_year) AS ano, MAX(i.created_at) AS adicionado
        FROM colecoes c
        JOIN items i ON i.colecao_id = c.id AND i.media_type = 'Movie'
        LEFT JOIN playback_state p ON p.item_id = i.id AND p.user_id = ?
        WHERE 1 = 1{condicoes}
        GROUP BY c.id
        HAVING COUNT(*) >= {MIN_FILMES}
        "
    );

    let direcao = if decrescente { "DESC" } else { "ASC" };
    let mut ordem_sql: Vec<String> = Vec::new();
    for chave in ordem {
        match chave.to_lowercase().as_str() {
            "name" | "sortname" => ordem_sql.push(format!("nome COLLATE NOCASE {direcao}")),
            "datecreated" | "datelastcontentadded" => ordem_sql.push(format!("adicionado {direcao}")),
            "productionyear" | "premieredate" => ordem_sql.push(format!("ano {direcao}")),
            "random" => ordem_sql.push("RANDOM()".to_owned()),
            _ => {}
        }
    }
    ordem_sql.push("nome COLLATE NOCASE ASC".to_owned());

    let sql_total = format!("SELECT COUNT(*) FROM ({base})");
    // SQL composto de fragmentos internos; bibliotecas, busca e IDs são binds.
    let mut contagem = sqlx::query_as::<_, (i64,)>(sqlx::AssertSqlSafe(sql_total)).bind(&usuario.id);
    for valor in &valores {
        contagem = contagem.bind(valor);
    }
    let (total,) = contagem.fetch_one(pool).await?;

    let sql = format!("SELECT * FROM ({base}) ORDER BY {} LIMIT ? OFFSET ?", ordem_sql.join(", "));
    // A lista branca de ordenação é a única adição à consulta de contagem.
    let mut consulta = sqlx::query_as::<_, Linha>(sqlx::AssertSqlSafe(sql)).bind(&usuario.id);
    for valor in &valores {
        consulta = consulta.bind(valor);
    }
    let linhas = consulta.bind(limite.unwrap_or(-1)).bind(inicio).fetch_all(pool).await?;
    Ok((linhas, total))
}

fn para_dto(config: &AppConfig, linha: Linha) -> BaseItemDto {
    // Sem arte da coleção, a imagem cai para a do primeiro filme (ver `arte`).
    let mut image_tags = HashMap::new();
    image_tags.insert("Primary".to_owned(), image_tag(linha.poster.as_deref().or(Some(&linha.id)), 0));
    let backdrop_image_tags = vec![image_tag(linha.backdrop.as_deref().or(Some(&linha.id)), 1)];
    BaseItemDto {
        id: linha.id,
        name: linha.nome,
        server_id: config.server_id.clone(),
        r#type: "BoxSet".to_owned(),
        is_folder: true,
        overview: linha.sinopse,
        production_year: linha.ano,
        image_tags,
        backdrop_image_tags,
        user_data: Some(UserItemDataDto {
            unplayed_item_count: Some(i32::try_from(linha.nao_vistos).unwrap_or(i32::MAX)),
            played: linha.nao_vistos == 0,
            ..Default::default()
        }),
        child_count: Some(i32::try_from(linha.filmes).unwrap_or(i32::MAX)),
        recursive_item_count: Some(i32::try_from(linha.filmes).unwrap_or(i32::MAX)),
        ..Default::default()
    }
}

/// Coleções (`IncludeItemTypes=BoxSet`), de todas as bibliotecas ou só de uma.
pub async fn listar(
    config: &AppConfig,
    pool: &DbPool,
    usuario: &AuthUser,
    biblioteca: Option<&str>,
    q: &ItemQuery,
) -> Result<Json<QueryResult<BaseItemDto>>, StatusCode> {
    let filtro = Filtro { biblioteca, busca: q.search_term.as_deref(), ..Default::default() };
    let (linhas, total) = buscar(pool, usuario, &filtro, &q.sort_by, q.descending, q.limit, q.start_index)
        .await
        .map_err(db_err)?;
    Ok(Json(QueryResult {
        items: linhas.into_iter().map(|l| para_dto(config, l)).collect(),
        total_record_count: usize::try_from(total).unwrap_or(0),
        start_index: usize::try_from(q.start_index).unwrap_or(0),
    }))
}

/// `/Items/{id}` de uma coleção.
pub async fn obter(
    config: &AppConfig,
    pool: &DbPool,
    usuario: &AuthUser,
    id: &str,
) -> Result<Option<BaseItemDto>, sqlx::Error> {
    let filtro = Filtro { colecao: Some(id), ..Default::default() };
    let (mut linhas, _) = buscar(pool, usuario, &filtro, &[], false, Some(1), 0).await?;
    Ok(linhas.pop().map(|l| para_dto(config, l)))
}

/// O usuário vê alguma coleção? (Sem nenhuma, a pasta "Coleções" não aparece.)
pub async fn existe_alguma(pool: &DbPool, usuario: &AuthUser) -> Result<bool, sqlx::Error> {
    let (_, total) = buscar(pool, usuario, &Filtro::default(), &[], false, Some(1), 0).await?;
    Ok(total > 0)
}

/// A pasta "Coleções" que os apps mostram ao lado das bibliotecas.
#[must_use]
pub fn pasta(config: &AppConfig) -> BaseItemDto {
    BaseItemDto {
        id: id_da_pasta(),
        name: t!("Coleções", "Collections").to_owned(),
        server_id: config.server_id.clone(),
        r#type: "CollectionFolder".to_owned(),
        is_folder: true,
        collection_type: Some("boxsets".to_owned()),
        ..Default::default()
    }
}

/// Arte da coleção e o ID do primeiro filme (por ano) que o usuário pode ver, como reserva.
pub async fn arte(
    pool: &DbPool,
    usuario: &AuthUser,
    id: &str,
    fundo: bool,
) -> Result<Option<(Vec<String>, String)>, sqlx::Error> {
    let mut sql = String::from(
        "SELECT i.id, c.poster, c.backdrop FROM colecoes c
         JOIN items i ON i.colecao_id = c.id AND i.media_type = 'Movie'
         WHERE c.id = ?",
    );
    let mut valores = Vec::new();
    if let Some((filtro, binds)) = usuario.library_clause("i.library_id") {
        sql.push_str(" AND ");
        sql.push_str(&filtro);
        valores = binds;
    }
    sql.push_str(" ORDER BY i.production_year IS NULL, i.production_year, i.name, i.id LIMIT 1");
    // O filtro de bibliotecas contém apenas placeholders e coluna estática.
    let mut consulta = sqlx::query_as::<_, (String, Option<String>, Option<String>)>(sqlx::AssertSqlSafe(sql)).bind(id);
    for valor in valores {
        consulta = consulta.bind(valor);
    }
    Ok(consulta.fetch_optional(pool).await?.map(|(filme, poster, backdrop)| {
        let candidatos = if fundo { backdrop } else { poster };
        (candidatos.into_iter().collect(), filme)
    }))
}
