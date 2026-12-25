//! Busca e download manual de legendas, pedidos pelos apps
//! (`/Items/{id}/RemoteSearch/Subtitles`), em qualquer idioma.
//!
//! Cada legenda escolhida vira uma faixa externa a mais no título. O arquivo fica em
//! `<cache>/legendas/manuais/`: nada é escrito nem substituído nas pastas de mídia.

use super::{
    Credenciais, Erro, MAX_LEGENDA, Pendente, alvo_de, cliente, enviar, esquecer_sessao, para_utf8,
    pausar_ate_amanha, pedir_json, sessao,
};
use crate::db::DbPool;
use serde::Serialize;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use tracing::info;

const MAX_RESULTADOS: usize = 50;

/// (ISO 639-1, ISO 639-2 usado pelo Jellyfin, outra forma do ISO 639-2, nome exibido)
const IDIOMAS: &[(&str, &str, &str, &str)] = &[
    ("ar", "ara", "", "العربية"),
    ("cs", "ces", "cze", "Čeština"),
    ("da", "dan", "", "Dansk"),
    ("de", "deu", "ger", "Deutsch"),
    ("el", "ell", "gre", "Ελληνικά"),
    ("en", "eng", "", "English"),
    ("es", "spa", "", "Español"),
    ("fi", "fin", "", "Suomi"),
    ("fr", "fra", "fre", "Français"),
    ("he", "heb", "", "עברית"),
    ("hi", "hin", "", "हिन्दी"),
    ("hu", "hun", "", "Magyar"),
    ("id", "ind", "", "Bahasa Indonesia"),
    ("it", "ita", "", "Italiano"),
    ("ja", "jpn", "", "日本語"),
    ("ko", "kor", "", "한국어"),
    ("nl", "nld", "dut", "Nederlands"),
    ("no", "nor", "", "Norsk"),
    ("pl", "pol", "", "Polski"),
    ("ro", "ron", "rum", "Română"),
    ("ru", "rus", "", "Русский"),
    ("sv", "swe", "", "Svenska"),
    ("th", "tha", "", "ไทย"),
    ("tr", "tur", "", "Türkçe"),
    ("uk", "ukr", "", "Українська"),
    ("vi", "vie", "", "Tiếng Việt"),
    ("zh", "zho", "chi", "中文"),
];

/// Idioma pedido pelo app → valor de `languages` da API (em ordem alfabética).
fn codigos_da_busca(idioma: &str) -> Option<String> {
    let idioma = idioma.trim().to_ascii_lowercase().replace('_', "-");
    Some(match idioma.as_str() {
        "por" | "pt" | "portuguese" => "pt-br,pt-pt".into(),
        "pob" | "pb" | "pt-br" => "pt-br".into(),
        "pt-pt" => "pt-pt".into(),
        "zh" | "zho" | "chi" => "zh-cn,zh-tw".into(),
        outro => {
            let conhecido = IDIOMAS
                .iter()
                .find(|(dois, tres, alt, _)| outro == *dois || outro == *tres || outro == *alt);
            match conhecido {
                Some((dois, ..)) => (*dois).to_string(),
                None if outro.len() == 2 && codigo_valido(outro) => outro.to_string(),
                None => return None,
            }
        }
    })
}

/// Código de idioma da API (`en`, `pt-br`): só letras, para poder entrar no nome do arquivo.
fn codigo_valido(codigo: &str) -> bool {
    let (base, regiao) = codigo.split_once('-').unwrap_or((codigo, ""));
    (2..=3).contains(&base.len())
        && matches!(regiao.len(), 0 | 2)
        && base
            .chars()
            .chain(regiao.chars())
            .all(|c| c.is_ascii_lowercase())
}

/// Código da API → (idioma da faixa para os apps, nome exibido).
#[must_use]
pub fn idioma_e_titulo(codigo: &str) -> (String, String) {
    match codigo {
        "pt-br" => (
            "por".into(),
            t!("Português (Brasil)", "Portuguese (Brazil)").into(),
        ),
        "pt-pt" => (
            "por".into(),
            t!("Português (Portugal)", "Portuguese (Portugal)").into(),
        ),
        _ => {
            let base = codigo.split('-').next().unwrap_or(codigo);
            IDIOMAS.iter().find(|(dois, ..)| *dois == base).map_or_else(
                || (codigo.to_string(), codigo.to_uppercase()),
                |(_, tres, _, nome)| ((*tres).to_string(), (*nome).to_string()),
            )
        }
    }
}

/// `RemoteSubtitleInfo` do Jellyfin.
#[derive(Debug, Serialize, Default)]
#[serde(rename_all = "PascalCase")]
pub struct Resultado {
    /// `<idioma>_<file_id>`, devolvido pelo app para baixar.
    pub id: String,
    pub provider_name: &'static str,
    pub name: String,
    pub format: &'static str,
    #[serde(rename = "ThreeLetterISOLanguageName")]
    pub idioma: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub community_rating: Option<f64>,
    pub download_count: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frame_rate: Option<f64>,
    pub is_hash_match: bool,
    pub ai_translated: bool,
    pub machine_translated: bool,
    pub forced: bool,
    pub hearing_impaired: bool,
    #[serde(skip)]
    codigo: String,
}

/// Por que a busca ou o download não saíram.
#[derive(Debug)]
pub enum Falha {
    /// Sem chave do `OpenSubtitles`.
    Desligado,
    /// O título não existe ou não é filme nem episódio.
    Item,
    Idioma,
    /// O identificador pedido não veio de uma busca.
    Id,
    Cota,
    Limite,
    Recusado,
    /// O `OpenSubtitles` não respondeu ou devolveu algo que não é uma legenda.
    Provedor(String),
    Interno(String),
}

impl From<Erro> for Falha {
    fn from(e: Erro) -> Self {
        match e {
            Erro::Cota => Self::Cota,
            Erro::Limite => Self::Limite,
            Erro::Recusado(_) => {
                esquecer_sessao();
                Self::Recusado
            }
            Erro::SemRede(m) => Self::Provedor(m),
            Erro::Status(s) => Self::Provedor(format!("HTTP {s}")),
        }
    }
}

impl From<sqlx::Error> for Falha {
    fn from(e: sqlx::Error) -> Self {
        Self::Interno(e.to_string())
    }
}

async fn item(pool: &DbPool, id: &str) -> Result<Pendente, Falha> {
    sqlx::query_as(
        "SELECT i.id, i.path, i.media_type, i.tmdb_id AS tmdb_filme, s.tmdb_id AS tmdb_serie,
                i.season_number, i.episode_number, i.streams_json
         FROM items i LEFT JOIN series s ON s.id = i.series_id
         WHERE i.id = ? AND i.media_type IN ('Movie', 'Episode')",
    )
    .bind(id)
    .fetch_optional(pool)
    .await?
    .ok_or(Falha::Item)
}

fn ler(v: &Value) -> Vec<Resultado> {
    let sim = |a: &Value, campo: &str| a.get(campo).and_then(Value::as_bool).unwrap_or(false);
    let texto = |a: &Value, ponteiro: &str| {
        a.pointer(ponteiro)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(ToOwned::to_owned)
    };
    let positivo =
        |a: &Value, campo: &str| a.get(campo).and_then(Value::as_f64).filter(|n| *n > 0.0);
    v.get("data")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|d| {
            let a = d.get("attributes")?;
            let codigo = a
                .get("language")
                .and_then(Value::as_str)?
                .to_ascii_lowercase();
            if !codigo_valido(&codigo) {
                return None;
            }
            let arquivo = a.pointer("/files/0/file_id").and_then(Value::as_i64)?;
            Some(Resultado {
                id: format!("{codigo}_{arquivo}"),
                provider_name: "OpenSubtitles",
                name: texto(a, "/release")
                    .or_else(|| texto(a, "/files/0/file_name"))
                    .unwrap_or_else(|| format!("#{arquivo}")),
                format: "srt",
                idioma: idioma_e_titulo(&codigo).0,
                author: texto(a, "/uploader/name"),
                comment: texto(a, "/comments"),
                community_rating: positivo(a, "ratings"),
                download_count: a.get("download_count").and_then(Value::as_i64).unwrap_or(0),
                frame_rate: positivo(a, "fps"),
                is_hash_match: sim(a, "moviehash_match"),
                ai_translated: sim(a, "ai_translated"),
                machine_translated: sim(a, "machine_translated"),
                forced: sim(a, "foreign_parts_only"),
                hearing_impaired: sim(a, "hearing_impaired"),
                codigo,
            })
        })
        .collect()
}

async fn consultar(
    c: &Credenciais,
    mut parametros: Vec<(&'static str, String)>,
) -> Result<Vec<Resultado>, Falha> {
    // A API pede os parâmetros em ordem alfabética e a vírgula sem escape.
    parametros.sort_by_key(|(k, _)| *k);
    let consulta = serde_urlencoded::to_string(&parametros)
        .map_err(|e| Falha::Interno(e.to_string()))?
        .replace("%2C", ",");
    let pedido = cliente()?
        .get(format!("{}/subtitles?{consulta}", c.url))
        .header("Api-Key", &c.chave)
        .header("Accept", "application/json");
    Ok(ler(&pedir_json(pedido).await?))
}

/// Procura legendas para o título: primeiro pelo ID do TMDB e hash do arquivo, como o download
/// automático; sem resultado, pelo nome (comum em animes).
///
/// # Errors
/// Veja [`Falha`].
pub async fn buscar(
    pool: &DbPool,
    item_id: &str,
    idioma: &str,
    so_exatas: bool,
) -> Result<Vec<Resultado>, Falha> {
    let c = Credenciais::atuais().ok_or(Falha::Desligado)?;
    buscar_com(pool, &c, item_id, idioma, so_exatas).await
}

async fn buscar_com(
    pool: &DbPool,
    c: &Credenciais,
    item_id: &str,
    idioma: &str,
    so_exatas: bool,
) -> Result<Vec<Resultado>, Falha> {
    let idiomas = codigos_da_busca(idioma).ok_or(Falha::Idioma)?;
    let p = item(pool, item_id).await?;
    let mut achadas = Vec::new();
    if let Some((mut parametros, _)) = alvo_de(&p).await.parametros() {
        for (chave, valor) in &mut parametros {
            if *chave == "languages" {
                valor.clone_from(&idiomas);
            }
        }
        achadas = consultar(c, parametros).await?;
    }
    if achadas.is_empty() && !so_exatas {
        let (nome,): (String,) =
            sqlx::query_as("SELECT COALESCE(series_name, name) FROM items WHERE id = ?")
                .bind(item_id)
                .fetch_one(pool)
                .await?;
        let mut parametros = vec![("languages", idiomas), ("query", nome.to_lowercase())];
        if p.media_type == "Episode" {
            if let (Some(t), Some(e)) = (p.season_number, p.episode_number) {
                parametros.extend([
                    ("season_number", t.to_string()),
                    ("episode_number", e.to_string()),
                ]);
            }
        }
        achadas = consultar(c, parametros).await?;
    }
    if so_exatas {
        achadas.retain(|r| r.is_hash_match);
    }
    // As do próprio arquivo primeiro, depois as feitas por pessoas, o português do Brasil e as
    // mais baixadas.
    achadas.sort_by_key(|r| {
        (
            !r.is_hash_match,
            r.ai_translated || r.machine_translated,
            r.codigo == "pt-pt",
            std::cmp::Reverse(r.download_count),
        )
    });
    achadas.truncate(MAX_RESULTADOS);
    Ok(achadas)
}

/// Baixa o resultado escolhido e o liga ao título como mais uma faixa.
///
/// # Errors
/// Veja [`Falha`].
pub async fn baixar(
    pool: &DbPool,
    cache: &Path,
    item_id: &str,
    legenda: &str,
) -> Result<(), Falha> {
    let c = Credenciais::atuais().ok_or(Falha::Desligado)?;
    baixar_com(pool, cache, &c, item_id, legenda).await
}

async fn baixar_com(
    pool: &DbPool,
    cache: &Path,
    c: &Credenciais,
    item_id: &str,
    legenda: &str,
) -> Result<(), Falha> {
    let (codigo, arquivo) = legenda
        .split_once('_')
        .and_then(|(codigo, n)| Some((codigo, n.parse::<i64>().ok()?)))
        .filter(|(codigo, n)| codigo_valido(codigo) && *n > 0)
        .ok_or(Falha::Id)?;
    let p = item(pool, item_id).await?;
    let anterior: Option<(String,)> =
        sqlx::query_as("SELECT arquivo FROM legendas_manuais WHERE item_id = ? AND arquivo_id = ?")
            .bind(&p.id)
            .bind(arquivo)
            .fetch_optional(pool)
            .await?;
    // Já baixada: não gasta a cota de novo.
    if anterior.is_some_and(|(a,)| Path::new(&a).is_file()) {
        return Ok(());
    }

    let sessao = sessao(c).await?;
    let mut pedido = cliente()?
        .post(format!("{}/download", sessao.base))
        .header("Api-Key", &c.chave)
        .header("Accept", "application/json")
        // Legendas ASS (comuns em animes) chegam convertidas.
        .json(&json!({ "file_id": arquivo, "sub_format": "srt" }));
    if let Some(token) = &sessao.token {
        pedido = pedido.bearer_auth(token);
    }
    let resposta = pedir_json(pedido).await?;
    if resposta
        .get("remaining")
        .and_then(Value::as_i64)
        .is_some_and(|r| r <= 0)
    {
        pausar_ate_amanha();
    }
    let link = resposta
        .get("link")
        .and_then(Value::as_str)
        .ok_or_else(|| Falha::Provedor("no link".into()))?;
    let bytes = enviar(cliente()?.get(link))
        .await?
        .bytes()
        .await
        .map_err(|e| Falha::Provedor(e.to_string()))?;
    let texto = para_utf8(&bytes);
    if bytes.len() > MAX_LEGENDA || !texto.contains("-->") {
        return Err(Falha::Provedor(
            t!(
                "o arquivo não é uma legenda SRT",
                "the file is not an SRT subtitle"
            )
            .into(),
        ));
    }

    let destino = gravar(cache, &p.id, arquivo, codigo, &texto)
        .await
        .map_err(|e| Falha::Interno(e.to_string()))?;
    sqlx::query(
        "INSERT INTO legendas_manuais (item_id, arquivo_id, idioma, arquivo) VALUES (?, ?, ?, ?)
         ON CONFLICT(item_id, arquivo_id) DO UPDATE SET arquivo = excluded.arquivo",
    )
    .bind(&p.id)
    .bind(arquivo)
    .bind(codigo)
    .bind(destino.to_string_lossy().as_ref())
    .execute(pool)
    .await?;
    crate::api::facets::invalidar();
    info!(
        "{}",
        tf!(
            "OpenSubtitles: legenda escolhida no app salva em {}",
            "OpenSubtitles: subtitle picked in the app saved to {}",
            destino.display(),
        )
    );
    Ok(())
}

/// Grava por um arquivo temporário, para nunca deixar uma legenda pela metade.
async fn gravar(
    cache: &Path,
    item_id: &str,
    arquivo: i64,
    codigo: &str,
    texto: &str,
) -> std::io::Result<PathBuf> {
    let pasta = cache.join("legendas").join("manuais");
    tokio::fs::create_dir_all(&pasta).await?;
    let destino = pasta.join(format!("{item_id}-{arquivo}.{codigo}.srt"));
    let tmp = pasta.join(format!("{}.part", uuid::Uuid::new_v4().simple()));
    let gravado = async {
        tokio::fs::write(&tmp, texto).await?;
        tokio::fs::rename(&tmp, &destino).await
    }
    .await;
    if let Err(e) = gravado {
        let _ = tokio::fs::remove_file(&tmp).await;
        return Err(e);
    }
    Ok(destino)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[test]
    fn traduz_os_idiomas_pedidos_pelos_apps() {
        let casos = [
            ("por", Some("pt-br,pt-pt")),
            ("pob", Some("pt-br")),
            ("pt-BR", Some("pt-br")),
            ("eng", Some("en")),
            ("jpn", Some("ja")),
            ("ger", Some("de")),
            ("chi", Some("zh-cn,zh-tw")),
            ("xx", Some("xx")),
            ("qqq", None),
            ("a/", None),
        ];
        for (pedido, esperado) in casos {
            assert_eq!(codigos_da_busca(pedido).as_deref(), esperado, "{pedido}");
        }
        assert_eq!(idioma_e_titulo("pt-br").0, "por");
        assert_eq!(idioma_e_titulo("en"), ("eng".into(), "English".into()));
        assert!(!codigo_valido("../x") && codigo_valido("zh-cn"));
    }

    /// API mínima: a busca pelo TMDB não acha nada, a busca pelo nome acha duas.
    async fn servidor() -> (String, Arc<Mutex<Vec<String>>>) {
        let escuta = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://127.0.0.1:{}", escuta.local_addr().unwrap().port());
        let pedidos = Arc::new(Mutex::new(Vec::new()));
        let (registro, link) = (pedidos.clone(), format!("{base}/arquivo.srt"));
        tokio::spawn(async move {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            loop {
                let Ok((mut s, _)) = escuta.accept().await else {
                    return;
                };
                let mut buf = vec![0_u8; 16384];
                let n = s.read(&mut buf).await.unwrap_or(0);
                let pedido = String::from_utf8_lossy(&buf[..n]).into_owned();
                registro.lock().unwrap().push(pedido.clone());
                let corpo = if pedido.starts_with("GET /subtitles") && pedido.contains("query=") {
                    json!({ "data": [
                        { "attributes": { "language": "pt-PT", "download_count": 900,
                                          "files": [{ "file_id": 1 }] } },
                        { "attributes": { "language": "pt-BR", "download_count": 3,
                                          "release": "Bleach 021", "files": [{ "file_id": 2 }] } },
                    ] })
                    .to_string()
                } else if pedido.starts_with("GET /subtitles") {
                    json!({ "data": [] }).to_string()
                } else if pedido.starts_with("POST /download") {
                    json!({ "link": link, "remaining": 19 }).to_string()
                } else {
                    "1\n00:00:01,000 --> 00:00:02,000\nOi\n".to_string()
                };
                let resposta = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\
                     Content-Length: {}\r\nConnection: close\r\n\r\n{corpo}",
                    corpo.len()
                );
                let _ = s.write_all(resposta.as_bytes()).await;
            }
        });
        (base, pedidos)
    }

    #[tokio::test]
    async fn busca_pelo_nome_e_baixa_a_escolhida_uma_vez_so() {
        let base = std::env::temp_dir().join(format!("rustyfin-manual-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let pool = crate::db::init_db(&format!(
            "sqlite://{}?mode=rwc",
            base.join("t.db").to_string_lossy().replace('\\', "/")
        ))
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO items (id, name, path, media_type, series_id, series_name,
                season_number, episode_number, streams_json)
             VALUES ('e21', 'Ep', '/nao/existe.mkv', 'Episode', 's', 'Bleach', 1, 21, '[]')",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query("INSERT INTO series (id, tmdb_id) VALUES ('s', 30984)")
            .execute(&pool)
            .await
            .unwrap();

        let (url, pedidos) = servidor().await;
        let c = Credenciais {
            chave: "k".into(),
            usuario: None,
            senha: None,
            url,
        };
        let achadas = buscar_com(&pool, &c, "e21", "por", false).await.unwrap();
        assert_eq!(
            achadas.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
            ["pt-br_2", "pt-pt_1"]
        );
        let dto = serde_json::to_value(&achadas[0]).unwrap();
        assert_eq!(dto["ThreeLetterISOLanguageName"], "por");
        assert_eq!(dto["Name"], "Bleach 021");
        assert!(pedidos.lock().unwrap()[1].starts_with(
            "GET /subtitles?episode_number=21&languages=pt-br,pt-pt&query=bleach&season_number=1 "
        ));

        let cache = base.join("cache");
        baixar_com(&pool, &cache, &c, "e21", "pt-br_2")
            .await
            .unwrap();
        baixar_com(&pool, &cache, &c, "e21", "pt-br_2")
            .await
            .unwrap();
        let downloads = pedidos
            .lock()
            .unwrap()
            .iter()
            .filter(|p| p.starts_with("POST /download"))
            .count();
        assert_eq!(downloads, 1);
        let (arquivo,): (String,) = sqlx::query_as("SELECT arquivo FROM legendas_manuais")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert!(std::fs::read_to_string(arquivo).unwrap().contains("-->"));
        assert!(matches!(
            baixar_com(&pool, &cache, &c, "e21", "../x_1").await,
            Err(Falha::Id)
        ));
        let _ = std::fs::remove_dir_all(&base);
    }
}
