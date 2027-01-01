//! Provider de metadados TMDB (opcional: só roda com `TMDB_API_KEY`).
//!
//! Usa `reqwest` com `rustls` e `webpki-roots` (sem depender de `curl` ou OpenSSL no sistema).

use crate::{config::AppConfig, db::DbPool};
use serde_json::Value;
use std::{
    collections::HashMap,
    sync::OnceLock,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tracing::{info, warn};

const RETRY_AFTER_SECS: i64 = 7 * 24 * 3600;
const REQUEST_TIMEOUT_SECS: u32 = 20;

/// Dados extras do TMDB guardados como JSON (`items.extra` / `series.extra`).
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Extra {
    /// Versão do formato: itens gravados com versão menor são buscados de novo.
    #[serde(default)]
    pub v: u8,
    #[serde(default)]
    pub studios: Vec<String>,
    #[serde(default)]
    pub people: Vec<Person>,
    #[serde(default)]
    pub official_rating: Option<String>,
    #[serde(default)]
    pub tagline: Option<String>,
    #[serde(default)]
    pub trailers: Vec<Trailer>,
    /// Coleção do TMDB a que o filme pertence (`belongs_to_collection`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colecao: Option<ColecaoTmdb>,
}

/// Coleção de filmes do TMDB, como vem em `belongs_to_collection`.
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ColecaoTmdb {
    pub id: i64,
    pub nome: String,
}

#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Person {
    pub name: String,
    pub role: Option<String>,
    /// "Actor", "Director" ou "Writer"
    pub kind: String,
    /// Foto no TMDB (`/hash.jpg`).
    #[serde(default)]
    pub image: Option<String>,
}

/// 3: coleção do filme (`colecao`). Filmes gravados com versão menor são buscados de novo; séries, só abaixo de 2.
pub const EXTRA_VERSION: u8 = 3;

#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Trailer {
    pub name: String,
    pub url: String,
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Info {
    pub id: i64,
    pub title: Option<String>,
    pub overview: Option<String>,
    pub rating: Option<f64>,
    pub genres: Vec<String>,
    pub year: Option<i32>,
    pub poster: Option<String>,
    pub backdrop: Option<String>,
    pub extra: Extra,
}

/// Países cuja classificação indicativa vale: o do idioma configurado (`pt-BR` → `BR`), depois `US`.
fn certification_regions() -> Vec<String> {
    let lang = crate::settings::tmdb_language();
    let mut regions = Vec::new();
    if let Some((_, region)) = lang.split_once('-') {
        regions.push(region.to_uppercase());
    }
    regions.push("US".to_string());
    regions
}

/// Elenco (até 20), diretores/roteiristas (até 6), estúdios, classificação e trailer do `YouTube`.
fn parse_extra(v: &Value, regions: &[String]) -> Extra {
    let studios: Vec<String> = ["production_companies", "networks"]
        .iter()
        .filter_map(|k| v.get(*k).and_then(|a| a.as_array()))
        .flatten()
        .filter_map(|c| non_empty(c.get("name")))
        .fold(Vec::new(), |mut acc, n| {
            if !acc.contains(&n) {
                acc.push(n);
            }
            acc
        });

    let mut people = Vec::new();
    if let Some(cast) = v.pointer("/credits/cast").and_then(|c| c.as_array()) {
        for p in cast.iter().take(20) {
            if let Some(name) = non_empty(p.get("name")) {
                people.push(Person {
                    name,
                    role: non_empty(p.get("character")),
                    kind: "Actor".into(),
                    image: non_empty(p.get("profile_path")),
                });
            }
        }
    }
    if let Some(crew) = v.pointer("/credits/crew").and_then(|c| c.as_array()) {
        let mut crew_count = 0;
        for p in crew {
            let job = non_empty(p.get("job")).unwrap_or_default();
            let kind = match job.as_str() {
                "Director" => "Director",
                "Writer" | "Screenplay" | "Story" => "Writer",
                _ => continue,
            };
            let Some(name) = non_empty(p.get("name")) else { continue };
            if people.iter().any(|x| x.name == name && x.kind == kind) {
                continue;
            }
            people.push(Person { name, role: Some(job), kind: kind.into(), image: non_empty(p.get("profile_path")) });
            crew_count += 1;
            if crew_count >= 6 {
                break;
            }
        }
    }

    // Filme: release_dates.results[].release_dates[].certification; série: content_ratings.results[].rating
    let mut official_rating = None;
    'outer: for region in regions {
        if let Some(list) = v.pointer("/release_dates/results").and_then(|r| r.as_array()) {
            for entry in list.iter().filter(|e| e.get("iso_3166_1").and_then(|c| c.as_str()) == Some(region)) {
                if let Some(c) = entry
                    .get("release_dates")
                    .and_then(|d| d.as_array())
                    .and_then(|d| d.iter().find_map(|x| non_empty(x.get("certification"))))
                {
                    official_rating = Some(c);
                    break 'outer;
                }
            }
        }
        if let Some(list) = v.pointer("/content_ratings/results").and_then(|r| r.as_array())
            && let Some(c) = list
                .iter()
                .filter(|e| e.get("iso_3166_1").and_then(|c| c.as_str()) == Some(region))
                .find_map(|e| non_empty(e.get("rating")))
            {
                official_rating = Some(c);
                break 'outer;
            }
    }

    let trailers = v
        .pointer("/videos/results")
        .and_then(|r| r.as_array())
        .map(|list| {
            list.iter()
                .filter(|x| {
                    x.get("site").and_then(|s| s.as_str()) == Some("YouTube")
                        && x.get("type").and_then(|s| s.as_str()) == Some("Trailer")
                })
                .filter_map(|x| {
                    let key = non_empty(x.get("key"))?;
                    // O código do vídeo entra na URL: só caracteres seguros.
                    key.chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
                        .then(|| Trailer {
                            name: non_empty(x.get("name")).unwrap_or_else(|| "Trailer".into()),
                            url: format!("https://www.youtube.com/watch?v={key}"),
                        })
                })
                .take(2)
                .collect()
        })
        .unwrap_or_default();

    let colecao = v.get("belongs_to_collection").and_then(|c| {
        Some(ColecaoTmdb { id: c.get("id")?.as_i64()?, nome: non_empty(c.get("name"))? })
    });

    Extra {
        v: EXTRA_VERSION,
        studios,
        people,
        official_rating,
        tagline: non_empty(v.get("tagline")),
        trailers,
        colecao,
    }
}

#[derive(Debug)]
enum FetchError {
    /// Sem rede / curl ausente: aborta a rodada (tenta de novo no próximo scan).
    Transport(String),
    /// 401/403: chave inválida, aborta a rodada.
    Unauthorized,
    /// Outros status HTTP (404 etc.): tratado como "não encontrado".
    Http(u16),
}

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Tokens v4 ("API Read Access Token") são JWTs longos; chaves v3 têm 32 caracteres.
fn is_bearer_token(key: &str) -> bool {
    key.len() > 40
}

fn build_url(config: &AppConfig, key: &str, path: &str, params: &[(&str, &str)]) -> String {
    let mut url = format!("{}{}", config.tmdb_base_url.trim_end_matches('/'), path);
    let mut sep = '?';
    for (k, v) in params {
        url.push(sep);
        url.push_str(&format!("{}={}", k, percent_encode(v)));
        sep = '&';
    }
    if !is_bearer_token(key) {
        url.push(sep);
        url.push_str(&format!("api_key={}", percent_encode(key)));
    }
    url
}

fn http_client() -> Result<&'static reqwest::Client, FetchError> {
    static CLIENT: OnceLock<Result<reqwest::Client, String>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            reqwest::Client::builder()
                .timeout(Duration::from_secs(u64::from(REQUEST_TIMEOUT_SECS)))
                .build()
                .map_err(|e| e.to_string())
        })
        .as_ref()
        .map_err(|e| FetchError::Transport(tf!(
            "cliente HTTP indisponível: {e}",
            "HTTP client unavailable: {e}",
        )))
}

async fn executar_requisicao(req: reqwest::RequestBuilder) -> Result<Vec<u8>, FetchError> {
    let resp = req
        .send()
        .await
        .map_err(|e| FetchError::Transport(e.to_string()))?;
    let status = resp.status().as_u16();
    match status {
        200..=299 => resp
            .bytes()
            .await
            .map(|b| b.to_vec())
            .map_err(|e| FetchError::Transport(e.to_string())),
        401 | 403 => Err(FetchError::Unauthorized),
        s => Err(FetchError::Http(s)),
    }
}

/// Por que uma chamada HTTP a outro provedor (`AniList`) falhou.
#[derive(Debug, PartialEq, Eq)]
pub enum ErroHttp {
    /// Sem rede ou falha de transporte.
    SemRede(String),
    /// 429: o provedor pediu para esperar.
    Limite,
    /// Qualquer outro status (inclui 401 e 403).
    Status(u16),
}

impl From<FetchError> for ErroHttp {
    fn from(e: FetchError) -> Self {
        match e {
            FetchError::Transport(m) => ErroHttp::SemRede(m),
            FetchError::Unauthorized => ErroHttp::Status(401),
            FetchError::Http(429) => ErroHttp::Limite,
            FetchError::Http(s) => ErroHttp::Status(s),
        }
    }
}

/// POST de um corpo JSON (as consultas GraphQL do `AniList`) e a resposta em JSON.
pub async fn post_json(url: &str, corpo: &Value) -> Result<Value, ErroHttp> {
    let client = http_client()?;
    let req = client
        .post(url)
        .header("Accept", "application/json")
        .json(corpo);
    let body = executar_requisicao(req).await?;
    serde_json::from_slice(&body).map_err(|e| ErroHttp::SemRede(tf!(
        "JSON inválido: {e}",
        "invalid JSON: {e}",
    )))
}

/// Baixa `url` para `destino` (por um arquivo temporário, para nunca deixar um arquivo pela metade).
pub async fn baixar_arquivo(url: &str, destino: &std::path::Path) -> bool {
    let Ok(client) = http_client() else {
        return false;
    };
    let Ok(body) = executar_requisicao(client.get(url)).await else {
        return false;
    };
    let tmp = destino.with_extension("part");
    if tokio::fs::write(&tmp, &body).await.is_ok() && tokio::fs::rename(&tmp, destino).await.is_ok() {
        true
    } else {
        let _ = tokio::fs::remove_file(&tmp).await;
        false
    }
}

async fn get_json(
    config: &AppConfig,
    key: &str,
    path: &str,
    params: &[(&str, &str)],
) -> Result<Value, FetchError> {
    let url = build_url(config, key, path, params);
    let mut req = http_client()?.get(&url);
    if is_bearer_token(key) {
        req = req.bearer_auth(key);
    }
    let body = executar_requisicao(req).await?;
    serde_json::from_slice(&body).map_err(|e| FetchError::Transport(tf!(
        "JSON inválido: {e}",
        "invalid JSON: {e}",
    )))
}

// ---------- parsing (puro, testável) ----------

fn year_from(date: Option<&str>) -> Option<i32> {
    date?.get(..4)?.parse().ok()
}

fn non_empty(v: Option<&Value>) -> Option<String> {
    v.and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
}

/// Detalhes de filme (`/movie/{id}`) ou série (`/tv/{id}`).
pub fn parse_details(v: &Value) -> Option<Info> {
    let id = v.get("id")?.as_i64()?;
    let genres = v
        .get("genres")
        .and_then(|g| g.as_array())
        .map(|a| a.iter().filter_map(|g| non_empty(g.get("name"))).collect())
        .unwrap_or_default();
    Some(Info {
        id,
        title: non_empty(v.get("title")).or_else(|| non_empty(v.get("name"))),
        overview: non_empty(v.get("overview")),
        rating: v.get("vote_average").and_then(serde_json::Value::as_f64).filter(|r| *r > 0.0),
        genres,
        year: year_from(
            non_empty(v.get("release_date"))
                .or_else(|| non_empty(v.get("first_air_date")))
                .as_deref(),
        ),
        poster: non_empty(v.get("poster_path")),
        backdrop: non_empty(v.get("backdrop_path")),
        extra: parse_extra(v, &certification_regions()),
    })
}

/// Primeiro resultado de `/search/*`.
pub fn first_result_id(v: &Value) -> Option<i64> {
    v.get("results")?.as_array()?.first()?.get("id")?.as_i64()
}

/// Caminhos de imagem do TMDB são `/hash.jpg`; rejeita qualquer outra coisa.
fn safe_image_path(p: &str) -> Option<&str> {
    let name = p.strip_prefix('/')?;
    (!name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')))
    .then_some(name)
}

pub async fn download_image(config: &AppConfig, rel: &str, size: &str) -> Option<String> {
    let name = safe_image_path(rel)?;
    let dir = config.cache_dir.join("tmdb");
    tokio::fs::create_dir_all(&dir).await.ok()?;
    let dest = dir.join(format!("{size}_{name}"));
    if tokio::fs::metadata(&dest).await.is_ok() {
        return Some(dest.to_string_lossy().to_string());
    }
    let url = format!("{}/{}{}", config.tmdb_image_base.trim_end_matches('/'), size, rel);
    // Imagens do CDN não exigem chave.
    baixar_arquivo(&url, &dest)
        .await
        .then(|| dest.to_string_lossy().to_string())
}

// ---------- fluxo principal ----------

type PendingRow = (String, String, String, Option<i32>, Option<String>, Option<i32>, Option<i32>, Option<String>);

/// Busca metadados para itens ainda não resolvidos. Sem `TMDB_API_KEY` não faz nada.
const TMDB_CONCURRENCY: usize = 6;

pub async fn enrich_pending(pool: &DbPool, config: &AppConfig) {
    config.recursos.esperar_ocioso().await;
    let Some(key) = crate::settings::tmdb_api_key() else {
        return;
    };

    // Independe dos itens pendentes: também preenche séries já enriquecidas antes desta função existir.
    enrich_seasons(pool, config, &key).await;
    // Itens e séries enriquecidos antes de existir elenco/estúdios/classificação (ou coleção, nos filmes).
    enrich_extras(pool, config, &key).await;
    enrich_colecoes(pool, config, &key).await;

    let rows: Result<Vec<PendingRow>, _> = sqlx::query_as(
        "SELECT id, media_type, name, production_year, series_name, season_number, episode_number, series_id
         FROM items WHERE tmdb_id IS NULL AND tmdb_checked_at < ? ORDER BY name",
    )
    .bind(now_secs() - RETRY_AFTER_SECS)
    .fetch_all(pool)
    .await;
    let rows = match rows {
        Ok(r) => r,
        Err(e) => {
            warn!("{}", tf!(
                "TMDB: falha ao listar itens pendentes: {}",
                "TMDB: failed to list pending items: {}",
                e,
            ));
            return;
        }
    };
    if rows.is_empty() {
        return;
    }
    info!("{}", tf!(
        "TMDB: buscando metadados de {} itens...",
        "TMDB: fetching metadata for {} items...",
        rows.len(),
    ));

    // Lotes independentes rodam em paralelo (limitado). Episódios de uma mesma série e
    // filmes com o mesmo título/ano compartilham os resultados de busca neste ciclo.
    let mut batches: Vec<Vec<PendingRow>> = Vec::new();
    let mut by_series: HashMap<String, usize> = HashMap::new();
    let mut by_movie: HashMap<(String, Option<i32>), usize> = HashMap::new();
    for row in rows {
        if row.1 == "Episode" {
            let key = row.4.clone().unwrap_or_default().to_lowercase();
            if let Some(&i) = by_series.get(&key) { batches[i].push(row) } else {
                by_series.insert(key, batches.len());
                batches.push(vec![row]);
            }
        } else {
            let movie = (row.2.to_lowercase(), row.3);
            if let Some(&i) = by_movie.get(&movie) { batches[i].push(row) } else {
                by_movie.insert(movie, batches.len());
                batches.push(vec![row]);
            }
        }
    }

    let config = std::sync::Arc::new(config.clone());
    let key = std::sync::Arc::new(key);
    let mut tasks = tokio::task::JoinSet::new();
    let mut found = 0;
    let mut abortar = false;
    for batch in batches {
        if tasks.len() >= TMDB_CONCURRENCY
            && let Some(Ok((n, abort))) = tasks.join_next().await {
            found += n;
            if abort {
                abortar = true;
                break;
            }
        }
        config.recursos.esperar_ocioso().await;
        let (pool, config, key) = (pool.clone(), config.clone(), key.clone());
        tasks.spawn(async move {
            process_batch(&pool, &config, &key, batch).await
        });
    }
    if abortar {
        tasks.abort_all();
    }
    while let Some(res) = tasks.join_next().await {
        if let Ok((n, abort)) = res {
            found += n;
            if abort {
                tasks.abort_all();
            }
        }
    }
    info!("{}", tf!("TMDB: {} itens enriquecidos.", "TMDB: {} items enriched.", found));
    // Coleções dos filmes recém-identificados.
    enrich_colecoes(pool, &config, &key).await;
}

/// Processa um lote sequencialmente. Devolve (enriquecidos, `abortar_ciclo`).
async fn process_batch(
    pool: &DbPool,
    config: &AppConfig,
    key: &str,
    rows: Vec<PendingRow>,
) -> (usize, bool) {
    let mut series_cache: HashMap<String, Option<Info>> = HashMap::new();
    let mut movie_cache: HashMap<(String, Option<i32>), Option<Info>> = HashMap::new();
    let mut found = 0;
    let mut stored_series: std::collections::HashSet<String> = std::collections::HashSet::new();

    for (id, kind, name, year, series, season, episode, series_id) in rows {
        config.recursos.esperar_ocioso().await;
        let mut show_info: Option<Info> = None;
        let result = if kind == "Episode" {
            match (series, season, episode) {
                (Some(s), Some(se), Some(ep)) => {
                    match lookup_episode(config, key, &mut series_cache, &s, se, ep).await {
                        Ok(Some((episode_info, show))) => {
                            show_info = Some(show);
                            Ok(Some(episode_info))
                        }
                        Ok(None) => Ok(None),
                        Err(e) => Err(e),
                    }
                }
                _ => Ok(None),
            }
        } else {
            let movie = (name.to_lowercase(), year);
            if let Some(info) = movie_cache.get(&movie) {
                Ok(info.clone())
            } else {
                let result = lookup_movie(config, key, &name, year).await;
                if let Ok(info) = &result {
                    movie_cache.insert(movie, info.clone());
                }
                result
            }
        };

        match result {
            Ok(Some(info)) => {
                if let (Some(show), Some(sid)) = (show_info.as_ref(), series_id.as_ref())
                    && stored_series.insert(sid.clone())
                        && let Err(e) = store_series(pool, config, sid, show).await {
                            warn!("{}", tf!(
                                "TMDB: falha ao salvar série {}: {}",
                                "TMDB: failed to save show {}: {}",
                                sid,
                                e,
                            ));
                        }
                if let Err(e) = store(pool, config, &id, &info).await {
                    warn!("{}", tf!(
                        "TMDB: falha ao salvar {}: {}",
                        "TMDB: failed to save {}: {}",
                        name,
                        e,
                    ));
                } else {
                    found += 1;
                }
            }
            Ok(None) => {
                // Sem correspondência: não repetir por 7 dias.
                let _ = sqlx::query("UPDATE items SET tmdb_checked_at = ? WHERE id = ?")
                    .bind(now_secs())
                    .bind(&id)
                    .execute(pool)
                    .await;
            }
            Err(FetchError::Unauthorized) => {
                warn!("{}", t!(
                    "TMDB: chave de API recusada (401/403). Verifique TMDB_API_KEY.",
                    "TMDB: API key rejected (401/403). Check TMDB_API_KEY."
                ));
                return (found, true);
            }
            Err(FetchError::Transport(e)) => {
                warn!("{}", tf!(
                    "TMDB: sem conexão, tentando no próximo scan ({})",
                    "TMDB: no connection, retrying on the next scan ({})",
                    e,
                ));
                return (found, true);
            }
            Err(FetchError::Http(429)) => {
                warn!("{}", t!("TMDB: limite de requisições atingido; tentando no próximo scan.", "TMDB: rate limit reached; retrying on the next scan."));
                return (found, true);
            }
            Err(FetchError::Http(s)) => {
                warn!("{}", tf!("TMDB: HTTP {} para '{}'", "TMDB: HTTP {} for '{}'", s, name));
            }
        }
    }
    (found, false)
}

/// Guarda a foto de cada pessoa (ID = o exposto em `People[].Id`) para `/Items/{id}/Images/Primary`.
async fn store_people(pool: &DbPool, extra: &Extra) {
    for p in extra.people.iter().filter(|p| p.image.is_some()) {
        let _ = sqlx::query("INSERT OR REPLACE INTO people (id, name, image) VALUES (?, ?, ?)")
            .bind(crate::api::facets::stable_id("person", &p.name))
            .bind(&p.name)
            .bind(&p.image)
            .execute(pool)
            .await;
    }
}

/// Preenche `extra` de filmes e séries já identificados no TMDB (sem refazer a busca por nome).
async fn enrich_extras(pool: &DbPool, config: &AppConfig, key: &str) {
    let lang_owned = crate::settings::tmdb_language();
    let lang = lang_owned.as_str();
    let regions = certification_regions();

    let movies: Vec<(String, i64)> = sqlx::query_as(
        "SELECT id, tmdb_id FROM items WHERE media_type = 'Movie' AND tmdb_id IS NOT NULL
           AND (extra IS NULL OR IFNULL(json_extract(extra, '$.v'), 0) < 3)",
    )
    .fetch_all(pool)
    .await
    .unwrap_or_default();
    let shows: Vec<(String, i64)> =
        sqlx::query_as(
            "SELECT id, tmdb_id FROM series WHERE tmdb_id IS NOT NULL
             AND (extra IS NULL OR IFNULL(json_extract(extra, '$.v'), 0) < 2)",
        )
            .fetch_all(pool)
            .await
            .unwrap_or_default();
    if movies.is_empty() && shows.is_empty() {
        return;
    }
    info!("{}", tf!(
        "TMDB: buscando elenco e classificação de {} filmes e {} séries...",
        "TMDB: fetching cast and rating for {} movies and {} shows...",
        movies.len(),
        shows.len()
    ));

    for (table, rows, path, append) in [
        ("items", movies, "movie", "credits,release_dates,videos"),
        ("series", shows, "tv", "credits,content_ratings,videos"),
    ] {
        for (id, tmdb_id) in rows {
            config.recursos.esperar_ocioso().await;
            let v = match get_json(
                config,
                key,
                &format!("/{path}/{tmdb_id}"),
                &[("language", lang), ("append_to_response", append)],
            )
            .await
            {
                Ok(v) => v,
                // 404 do TMDB: grava vazio para não repetir; sem rede ou chave recusada: tenta no próximo ciclo.
                Err(FetchError::Http(_)) => serde_json::json!({}),
                Err(_) => return,
            };
            let parsed = parse_extra(&v, &regions);
            store_people(pool, &parsed).await;
            if table == "items" {
                crate::colecoes::ligar(pool, &id, parsed.colecao.as_ref()).await;
            }
            let extra = serde_json::to_string(&parsed).unwrap_or_else(|_| "{}".into());
            let sql = if table == "items" {
                "UPDATE items SET extra = ? WHERE id = ?"
            } else {
                "UPDATE series SET extra = ? WHERE id = ?"
            };
            let _ = sqlx::query(sql).bind(extra).bind(&id).execute(pool).await;
        }
    }
}

/// Poster de cada temporada (`/tv/{id}/season/{n}`). Sem poster próprio, grava `NULL` para não repetir.
async fn enrich_seasons(pool: &DbPool, config: &AppConfig, key: &str) {
    type Row = (String, i32, i64);
    let rows: Vec<Row> = match sqlx::query_as(
        "SELECT DISTINCT i.season_id, i.season_number, s.tmdb_id
         FROM items i
         JOIN series s ON s.id = i.series_id
         LEFT JOIN season_art a ON a.season_id = i.season_id
         WHERE i.media_type = 'Episode' AND i.season_id IS NOT NULL AND i.season_number IS NOT NULL
           AND s.tmdb_id IS NOT NULL AND a.season_id IS NULL",
    )
    .fetch_all(pool)
    .await
    {
        Ok(r) => r,
        Err(e) => {
            warn!("{}", tf!(
                "TMDB: falha ao listar temporadas: {}",
                "TMDB: failed to list seasons: {}",
                e,
            ));
            return;
        }
    };
    if rows.is_empty() {
        return;
    }

    let lang_owned = crate::settings::tmdb_language();
    let lang = lang_owned.as_str();
    for (season_id, season, tmdb_id) in rows {
        config.recursos.esperar_ocioso().await;
        let path = format!("/tv/{tmdb_id}/season/{season}");
        let poster = match get_json(config, key, &path, &[("language", lang)]).await {
            Ok(v) => non_empty(v.get("poster_path")),
            Err(FetchError::Http(_)) => None,
            // Sem rede ou chave recusada: tenta de novo no próximo scan.
            Err(_) => return,
        };
        let file = match poster.as_deref() {
            Some(p) => download_image(config, p, "w500").await,
            None => None,
        };
        let _ = sqlx::query("INSERT OR REPLACE INTO season_art (season_id, poster) VALUES (?, ?)")
            .bind(&season_id)
            .bind(file)
            .execute(pool)
            .await;
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// Sinopse e arte das coleções com pelo menos dois filmes no acervo (`/collection/{id}`), uma vez por coleção.
async fn enrich_colecoes(pool: &DbPool, config: &AppConfig, key: &str) {
    let pendentes: Vec<(String, i64)> = sqlx::query_as(
        "SELECT c.id, c.tmdb_id FROM colecoes c WHERE c.detalhes_em = 0
           AND (SELECT COUNT(*) FROM items i WHERE i.colecao_id = c.id AND i.media_type = 'Movie') >= 2",
    )
    .fetch_all(pool)
    .await
    .unwrap_or_default();
    if pendentes.is_empty() {
        return;
    }
    info!("{}", tf!(
        "TMDB: buscando detalhes de {} coleções...",
        "TMDB: fetching details for {} collections...",
        pendentes.len(),
    ));
    let lang = crate::settings::tmdb_language();
    for (id, tmdb_id) in pendentes {
        config.recursos.esperar_ocioso().await;
        let v = match get_json(config, key, &format!("/collection/{tmdb_id}"), &[("language", lang.as_str())]).await {
            Ok(v) => v,
            // 404: fica só com o nome que veio no filme.
            Err(FetchError::Http(_)) => serde_json::json!({}),
            Err(_) => return,
        };
        let poster = match non_empty(v.get("poster_path")) {
            Some(p) => download_image(config, &p, "w500").await,
            None => None,
        };
        let backdrop = match non_empty(v.get("backdrop_path")) {
            Some(b) => download_image(config, &b, "w1280").await,
            None => None,
        };
        let _ = sqlx::query(
            "UPDATE colecoes SET nome = COALESCE(?, nome), sinopse = ?, poster = ?, backdrop = ?, detalhes_em = ?
             WHERE id = ?",
        )
        .bind(non_empty(v.get("name")))
        .bind(non_empty(v.get("overview")))
        .bind(poster)
        .bind(backdrop)
        .bind(now_secs())
        .bind(&id)
        .execute(pool)
        .await;
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// Lowercase letters and digits, single-spaced.
fn plain_title(title: &str) -> String {
    let spaced: String = title.chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
    spaced.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

/// 1.0 for the same title, 0.0 for nothing in common. Different numbers never match, so a sequel isn't taken for a typo.
fn title_similarity(a: &str, b: &str) -> f64 {
    let (a, b) = (plain_title(a), plain_title(b));
    let digits = |s: &str| s.chars().filter(char::is_ascii_digit).collect::<String>();
    if digits(&a) != digits(&b) {
        return 0.0;
    }
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let substitute = diagonal + usize::from(ca != cb);
            diagonal = row[j + 1];
            row[j + 1] = substitute.min(diagonal + 1).min(row[j] + 1);
        }
    }
    1.0 - row[b.len()] as f64 / a.len().max(b.len()).max(1) as f64
}

/// Seleciona o melhor ID distinto entre todas as respostas e rejeita candidatos ambíguos.
fn closest_result(results: &[Value], title: &str, year: Option<i32>) -> Option<(i64, f64)> {
    const MIN_WITH_YEAR: f64 = 0.8;
    const MIN_WITHOUT_YEAR: f64 = 0.85;
    const MIN_MARGIN: f64 = 0.04;

    let mut candidates: HashMap<i64, f64> = HashMap::new();
    for value in results {
        let released = year_from(value.get("release_date").or_else(|| value.get("first_air_date")).and_then(Value::as_str));
        if year.is_some_and(|y| released.is_none_or(|r| r.abs_diff(y) > 1)) {
            continue;
        }
        let Some(id) = value.get("id").and_then(Value::as_i64) else { continue };
        let score = ["title", "original_title", "name", "original_name"]
            .iter()
            .filter_map(|k| value.get(k)?.as_str())
            .map(|candidate| title_similarity(title, candidate))
            .fold(0.0, f64::max);
        candidates.entry(id).and_modify(|best| *best = best.max(score)).or_insert(score);
    }
    let mut ranked: Vec<_> = candidates.into_iter().collect();
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let best = *ranked.first()?;
    let minimum = if year.is_some() { MIN_WITH_YEAR } else { MIN_WITHOUT_YEAR };
    if best.1 < minimum || ranked.get(1).is_some_and(|second| best.1 - second.1 < MIN_MARGIN) {
        return None;
    }
    Some(best)
}

fn fallback_words(plain: &str) -> Vec<&str> {
    let mut seen = std::collections::HashSet::new();
    let mut words: Vec<_> = plain.split_whitespace()
        .filter(|word| word.chars().count() > 3 && seen.insert(*word))
        .collect();
    words.sort_by_key(|word| std::cmp::Reverse(word.chars().count()));
    words.truncate(3);
    words
}

/// Fallback conservador: até três buscas por palavra e duas páginas do ano conhecido.
async fn closest_title(
    config: &AppConfig,
    key: &str,
    kind: &str,
    title: &str,
    year: Option<i32>,
) -> Result<Option<i64>, FetchError> {
    const POPULAR_PAGES: usize = 2;
    let plain = plain_title(title);
    if plain.chars().count() < 6 {
        return Ok(None);
    }
    let lang = crate::settings::tmdb_language();
    let year_s = year.map(|y| y.to_string()).unwrap_or_default();
    let search = format!("/search/{kind}");
    let mut requests: Vec<(&str, Vec<(&str, String)>)> = fallback_words(&plain)
        .into_iter()
        .map(|word| (search.as_str(), vec![("query", word.to_string()), ("year", year_s.clone())]))
        .collect();
    if kind == "movie" && year.is_some() {
        requests.extend((1..=POPULAR_PAGES).map(|page| {
            ("/discover/movie", vec![("primary_release_year", year_s.clone()), ("page", page.to_string())])
        }));
    }

    let mut candidates = Vec::new();
    for (path, params) in requests {
        let mut params: Vec<(&str, &str)> = params.iter().map(|(k, v)| (*k, v.as_str())).filter(|(_, v)| !v.is_empty()).collect();
        params.push(("language", &lang));
        let mut response = get_json(config, key, path, &params).await?;
        if let Some(results) = response.get_mut("results").and_then(Value::as_array_mut) {
            candidates.append(results);
        }
    }
    if let Some((id, score)) = closest_result(&candidates, title, year) {
        info!("{}", tf!(
            "TMDB: '{}' identificado por semelhança (id {}, {}%)",
            "TMDB: '{}' matched by similarity (id {}, {}%)",
            title,
            id,
            (score * 100.0).round(),
        ));
        return Ok(Some(id));
    }
    Ok(None)
}

async fn lookup_movie(
    config: &AppConfig,
    key: &str,
    title: &str,
    year: Option<i32>,
) -> Result<Option<Info>, FetchError> {
    let lang_owned = crate::settings::tmdb_language();
    let lang = lang_owned.as_str();
    let year_s = year.map(|y| y.to_string());

    let mut id = None;
    if let Some(ref y) = year_s {
        let v = get_json(config, key, "/search/movie", &[("query", title), ("year", y), ("language", lang)]).await?;
        id = first_result_id(&v);
    }
    if id.is_none() {
        let v = get_json(config, key, "/search/movie", &[("query", title), ("language", lang)]).await?;
        id = first_result_id(&v);
    }
    if id.is_none() {
        id = closest_title(config, key, "movie", title, year).await?;
    }
    let Some(id) = id else { return Ok(None) };

    let details = get_json(
        config,
        key,
        &format!("/movie/{id}"),
        &[("language", lang), ("append_to_response", "credits,release_dates,videos")],
    )
    .await?;
    Ok(parse_details(&details))
}

async fn lookup_episode(
    config: &AppConfig,
    key: &str,
    cache: &mut HashMap<String, Option<Info>>,
    series: &str,
    season: i32,
    episode: i32,
) -> Result<Option<(Info, Info)>, FetchError> {
    let lang_owned = crate::settings::tmdb_language();
    let lang = lang_owned.as_str();

    if !cache.contains_key(series) {
        let v = get_json(config, key, "/search/tv", &[("query", series), ("language", lang)]).await?;
        let id = match first_result_id(&v) {
            Some(id) => Some(id),
            None => closest_title(config, key, "tv", series, None).await?,
        };
        let info = match id {
            Some(id) => {
                let d = get_json(
                    config,
                    key,
                    &format!("/tv/{id}"),
                    &[("language", lang), ("append_to_response", "credits,content_ratings,videos")],
                )
                .await?;
                parse_details(&d)
            }
            None => None,
        };
        cache.insert(series.to_string(), info);
    }
    let Some(show) = cache.get(series).cloned().flatten() else {
        return Ok(None);
    };

    // Detalhes do episódio são "melhor esforço": sem eles ficam os dados da série.
    let ep_path = format!("/tv/{}/season/{season}/episode/{episode}", show.id);
    // Sem dados do episódio, mantém o nome parseado do arquivo (nunca o título/sinopse da série).
    let mut info = Info { title: None, overview: None, rating: None, ..show.clone() };
    match get_json(config, key, &ep_path, &[("language", lang)]).await {
        Ok(ep) => {
            if let Some(name) = non_empty(ep.get("name")) {
                info.title = Some(name);
            }
            info.overview = non_empty(ep.get("overview"));
            info.rating = ep
                .get("vote_average")
                .and_then(serde_json::Value::as_f64)
                .filter(|r| *r > 0.0);
            if let Some(still) = non_empty(ep.get("still_path")) {
                info.poster = Some(still);
            }
        }
        Err(FetchError::Http(_)) => {}
        Err(e) => return Err(e),
    }
    Ok(Some((info, show)))
}

async fn store_series(pool: &DbPool, config: &AppConfig, id: &str, show: &Info) -> Result<(), sqlx::Error> {
    let poster = match show.poster.as_deref() {
        Some(p) => download_image(config, p, "w500").await,
        None => None,
    };
    let backdrop = match show.backdrop.as_deref() {
        Some(b) => download_image(config, b, "w1280").await,
        None => None,
    };
    let genres = serde_json::to_string(&show.genres).unwrap_or_else(|_| "[]".to_string());
    sqlx::query(
        "INSERT INTO series (id, tmdb_id, tmdb_title, overview, rating, genres, year, poster, backdrop, extra)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT(id) DO UPDATE SET tmdb_id = excluded.tmdb_id, tmdb_title = excluded.tmdb_title,
            overview = excluded.overview, rating = excluded.rating, genres = excluded.genres,
            year = excluded.year, poster = excluded.poster, backdrop = excluded.backdrop,
            extra = excluded.extra",
    )
    .bind(id)
    .bind(show.id)
    .bind(&show.title)
    .bind(&show.overview)
    .bind(show.rating)
    .bind(genres)
    .bind(show.year)
    .bind(poster)
    .bind(backdrop)
    .bind(serde_json::to_string(&show.extra).ok())
    .execute(pool)
    .await?;
    store_people(pool, &show.extra).await;
    Ok(())
}

async fn store(pool: &DbPool, config: &AppConfig, id: &str, info: &Info) -> Result<(), sqlx::Error> {
    let poster = match info.poster.as_deref() {
        Some(p) => download_image(config, p, "w500").await,
        None => None,
    };
    let backdrop = match info.backdrop.as_deref() {
        Some(b) => download_image(config, b, "w1280").await,
        None => None,
    };
    let genres = serde_json::to_string(&info.genres).unwrap_or_else(|_| "[]".to_string());

    sqlx::query(
        r"
        UPDATE items SET
            tmdb_id = ?, tmdb_title = ?, overview = ?, rating = ?, genres = ?,
            production_year = COALESCE(production_year, ?),
            tmdb_poster = ?, tmdb_backdrop = ?, tmdb_checked_at = ?, extra = ?
        WHERE id = ?
        ",
    )
    .bind(info.id)
    .bind(&info.title)
    .bind(&info.overview)
    .bind(info.rating)
    .bind(genres)
    .bind(info.year)
    .bind(poster)
    .bind(backdrop)
    .bind(now_secs())
    .bind(serde_json::to_string(&info.extra).ok())
    .bind(id)
    .execute(pool)
    .await?;
    store_people(pool, &info.extra).await;
    crate::colecoes::ligar(pool, id, info.extra.colecao.as_ref()).await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_cast_studios_rating_and_trailer() {
        let v = json!({
            "id": 1, "title": "Filme", "tagline": "Slogan",
            "production_companies": [{"name": "Lucasfilm"}, {"name": "Disney"}],
            "credits": {
                "cast": [{"name": "Ator Um", "character": "Herói", "profile_path": "/ator1.jpg"}, {"name": "Atriz Dois", "character": ""}],
                "crew": [{"name": "Diretora", "job": "Director"}, {"name": "Cinegrafista", "job": "Camera"},
                         {"name": "Roteirista", "job": "Screenplay"}, {"name": "Diretora", "job": "Director"}]
            },
            "release_dates": {"results": [
                {"iso_3166_1": "US", "release_dates": [{"certification": "PG-13"}]},
                {"iso_3166_1": "BR", "release_dates": [{"certification": ""}, {"certification": "14"}]}
            ]},
            "videos": {"results": [
                {"site": "Vimeo", "type": "Trailer", "key": "x"},
                {"site": "YouTube", "type": "Teaser", "key": "t"},
                {"site": "YouTube", "type": "Trailer", "key": "abc_123-X", "name": "Trailer oficial"},
                {"site": "YouTube", "type": "Trailer", "key": "bad key;rm"}
            ]}
        });
        let e = parse_extra(&v, &["BR".to_string(), "US".to_string()]);
        assert_eq!(e.studios, vec!["Lucasfilm", "Disney"]);
        assert_eq!(e.people.len(), 4); // 2 atores + diretora + roteirista (sem câmera, sem repetir)
        assert_eq!(
            e.people[0],
            Person { name: "Ator Um".into(), role: Some("Herói".into()), kind: "Actor".into(), image: Some("/ator1.jpg".into()) }
        );
        assert_eq!(e.people[1].role, None);
        assert!(e.people.iter().any(|p| p.kind == "Director" && p.name == "Diretora"));
        assert!(e.people.iter().any(|p| p.kind == "Writer" && p.name == "Roteirista"));
        assert_eq!(e.official_rating.as_deref(), Some("14")); // região do idioma vence a US
        let us = parse_extra(&v, &["JP".to_string(), "US".to_string()]);
        assert_eq!(us.official_rating.as_deref(), Some("PG-13"));
        assert_eq!(e.tagline.as_deref(), Some("Slogan"));
        assert_eq!(e.trailers.len(), 1);
        assert_eq!(e.trailers[0].url, "https://www.youtube.com/watch?v=abc_123-X");

        // série: content_ratings
        let tv = json!({"id": 2, "name": "Série", "content_ratings": {"results": [
            {"iso_3166_1": "BR", "rating": "12"}]}});
        assert_eq!(parse_extra(&tv, &["BR".to_string()]).official_rating.as_deref(), Some("12"));
        assert_eq!(parse_extra(&json!({}), &["BR".to_string()]), Extra { v: EXTRA_VERSION, ..Default::default() });
    }

    #[test]
    fn encodes_query() {
        assert_eq!(percent_encode("Amélie & Co"), "Am%C3%A9lie%20%26%20Co");
    }

    #[test]
    fn parses_movie_details() {
        let v = json!({
            "id": 603, "title": "Matrix", "overview": " Neo. ", "vote_average": 8.2,
            "release_date": "1999-03-31", "poster_path": "/abc.jpg", "backdrop_path": null,
            "genres": [{"id": 28, "name": "Ação"}, {"id": 878, "name": "Ficção"}]
        });
        let i = parse_details(&v).unwrap();
        assert_eq!(i.id, 603);
        assert_eq!(i.title.as_deref(), Some("Matrix"));
        assert_eq!(i.overview.as_deref(), Some("Neo."));
        assert_eq!(i.year, Some(1999));
        assert_eq!(i.genres, vec!["Ação", "Ficção"]);
        assert_eq!(i.backdrop, None);
    }

    #[test]
    fn colecao_do_filme_vem_de_belongs_to_collection() {
        let regioes = ["BR".to_string()];
        let v = json!({ "belongs_to_collection": { "id": 131_635, "name": "Jogos Vorazes: Coleção", "poster_path": "/p.jpg" } });
        let colecao = parse_extra(&v, &regioes).colecao.unwrap();
        assert_eq!((colecao.id, colecao.nome.as_str()), (131_635, "Jogos Vorazes: Coleção"));
        // Sem coleção (ou com `null`, como o TMDB manda), o campo nem vai para o JSON guardado.
        let sem = parse_extra(&json!({ "belongs_to_collection": null }), &regioes);
        assert!(sem.colecao.is_none());
        assert!(!serde_json::to_string(&sem).unwrap().contains("colecao"));
    }

    #[test]
    fn parses_tv_details_and_zero_rating() {
        let v = json!({"id": 1, "name": "Dark", "first_air_date": "2017-12-01", "vote_average": 0.0});
        let i = parse_details(&v).unwrap();
        assert_eq!(i.title.as_deref(), Some("Dark"));
        assert_eq!(i.year, Some(2017));
        assert_eq!(i.rating, None);
    }

    #[test]
    fn first_result() {
        assert_eq!(first_result_id(&json!({"results": [{"id": 5}, {"id": 6}]})), Some(5));
        assert_eq!(first_result_id(&json!({"results": []})), None);
    }

    #[test]
    fn image_path_is_validated() {
        assert_eq!(safe_image_path("/abc-1_2.jpg"), Some("abc-1_2.jpg"));
        assert_eq!(safe_image_path("/../etc/passwd"), None);
        assert_eq!(safe_image_path("abc.jpg"), None);
        assert_eq!(safe_image_path("/a/b.jpg"), None);
    }

    #[test]
    fn token_kind() {
        assert!(!is_bearer_token("0123456789abcdef0123456789abcdef"));
        assert!(is_bearer_token(&"x".repeat(200)));
    }

    #[test]
    fn misspelt_titles_match_the_closest_result() {
        let results = [
            serde_json::json!({"id": 1, "title": "The Hunger Games", "release_date": "2012-03-23"}),
            serde_json::json!({"id": 2, "title": "The Hunger Games: Sunrise on the Reaping", "release_date": "2026-11-20"}),
            serde_json::json!({"id": 3, "title": "The Super Mario Galaxy Movie", "release_date": "2026-04-01"}),
        ];
        let id = |title, year| closest_result(&results, title, year).map(|(id, _)| id);
        assert_eq!(id("The Hunge Game Sunris on the Reapin", Some(2026)), Some(2));
        assert_eq!(id("The Hunge Game Sunris on the Reapin", Some(2012)), None);
        assert_eq!(id("The Hungr Games", None), Some(1));
        assert_eq!(id("Holiday video", Some(2026)), None);
    }

    #[test]
    fn fuzzy_ranking_uses_all_candidates_and_rejects_ambiguity() {
        let results = [
            serde_json::json!({"id": 1, "title": "Space Adventure", "release_date": "2020-01-01"}),
            serde_json::json!({"id": 2, "title": "Space Adventures", "release_date": "2020-01-01"}),
            serde_json::json!({"id": 2, "title": "Space Adventures", "release_date": "2020-01-01"}),
        ];
        assert_eq!(closest_result(&results, "Space Adventures", Some(2020)).map(|(id, _)| id), Some(2));
        let ambiguous = [
            serde_json::json!({"id": 1, "title": "Space Adventure A", "release_date": "2020-01-01"}),
            serde_json::json!({"id": 2, "title": "Space Adventure B", "release_date": "2020-01-01"}),
        ];
        assert!(closest_result(&ambiguous, "Space Adventure C", Some(2020)).is_none());
        assert_eq!(fallback_words("longest medium longest small another").len(), 3);
        assert_eq!(fallback_words("longest medium longest"), vec!["longest", "medium"]);
    }

    #[test]
    fn similarity_rejects_sequels_and_ignores_punctuation() {
        assert!(title_similarity("Spider-Man", "spider man") > 0.99);
        assert!(title_similarity("Toy Story 2", "Toy Story 3") < 0.01);
        assert!(title_similarity("Ocean's Eleven", "Oceans Twelve") < 0.8);
        assert!(title_similarity("", "") <= 1.0);
    }
}
