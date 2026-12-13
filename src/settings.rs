//! Configurações editáveis em tempo de execução (painel `/admin`), persistidas no banco.
//!
//! Valor efetivo = o salvo no banco, senão o das variáveis de ambiente.

use crate::{config::AppConfig, db::DbPool};
use std::sync::{OnceLock, RwLock};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Runtime {
    pub tmdb_api_key: Option<String>,
    pub tmdb_language: String,
    pub server_name: String,
    /// Intervalo do scan automático em segundos (0 = só ao iniciar e sob demanda).
    pub scan_interval_secs: u64,
    pub max_transcodes: usize,
    /// Legendas pt-BR do `OpenSubtitles`: chave do consumer e, opcionalmente, a conta (cota maior).
    pub opensubtitles_api_key: Option<String>,
    pub opensubtitles_username: Option<String>,
    pub opensubtitles_password: Option<String>,
}

impl Default for Runtime {
    fn default() -> Self {
        Self {
            tmdb_api_key: None,
            tmdb_language: "pt-BR".to_string(),
            server_name: "Rustyfin".to_string(),
            scan_interval_secs: 300,
            max_transcodes: 2,
            opensubtitles_api_key: None,
            opensubtitles_username: None,
            opensubtitles_password: None,
        }
    }
}

static CURRENT: OnceLock<RwLock<Runtime>> = OnceLock::new();

/// O limite de transcodificações não foi definido (nem no painel nem no ambiente): vale o automático do hardware.
static AUTO_SLOTS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

pub fn max_transcodes_is_auto() -> bool {
    AUTO_SLOTS.load(std::sync::atomic::Ordering::Relaxed)
}

/// Guarda o limite calculado pelo hardware, para o painel mostrar o valor em uso.
pub fn set_auto_max_transcodes(n: usize) {
    if let Ok(mut w) = cell().write() {
        w.max_transcodes = n;
    }
}

fn cell() -> &'static RwLock<Runtime> {
    CURRENT.get_or_init(|| RwLock::new(Runtime::default()))
}

pub fn snapshot() -> Runtime {
    cell().read().map(|r| r.clone()).unwrap_or_default()
}

pub fn tmdb_api_key() -> Option<String> {
    snapshot().tmdb_api_key
}

pub fn tmdb_language() -> String {
    snapshot().tmdb_language
}

pub fn server_name() -> String {
    snapshot().server_name
}

pub fn scan_interval_secs() -> u64 {
    snapshot().scan_interval_secs
}

/// Variável de ambiente preenchida (sem espaços nas pontas).
fn ambiente(nome: &str) -> Option<String> {
    std::env::var(nome).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

/// Valor salvo no painel, senão o da variável de ambiente; vazio conta como ausente.
async fn painel_ou_ambiente(pool: &DbPool, chave: &str, variavel: &str) -> Option<String> {
    read(pool, chave).await.filter(|v| !v.is_empty()).or_else(|| ambiente(variavel))
}

async fn read(pool: &DbPool, key: &str) -> Option<String> {
    sqlx::query_as::<_, (String,)>("SELECT value FROM settings WHERE key = ?")
        .bind(key)
        .fetch_optional(pool)
        .await
        .ok()
        .flatten()
        .map(|r| r.0)
}

async fn write(conn: &mut sqlx::SqliteConnection, key: &str, value: Option<&str>) -> Result<(), sqlx::Error> {
    match value {
        Some(v) => {
            sqlx::query(
                "INSERT INTO settings (key, value) VALUES (?, ?) \
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            )
            .bind(key)
            .bind(v)
            .execute(&mut *conn)
            .await?;
        }
        None => {
            sqlx::query("DELETE FROM settings WHERE key = ?").bind(key).execute(&mut *conn).await?;
        }
    }
    Ok(())
}

/// Combina ambiente e banco (o banco vence). Chamar uma vez na inicialização.
pub async fn load(pool: &DbPool, config: &AppConfig) {
    let key = read(pool, "tmdb_api_key").await.or_else(|| config.tmdb_api_key.clone());
    let lang = read(pool, "tmdb_language").await.unwrap_or_else(|| config.tmdb_language.clone());
    let server_name = read(pool, "server_name").await.unwrap_or_else(|| config.server_name.clone());
    let scan_interval_secs = read(pool, "scan_interval_secs")
        .await
        .and_then(|v| v.parse().ok())
        .unwrap_or(config.scan_interval_secs);
    // Prioridade: valor salvo no painel, depois o ambiente; sem nenhum dos dois, o limite automático do hardware
    // (calculado em `transcode::init`) continua valendo.
    let explicit = read(pool, "max_transcodes")
        .await
        .and_then(|v| v.parse::<usize>().ok())
        .or(config.max_transcodes)
        .map(|m| m.clamp(1, MAX_TRANSCODES_LIMIT));
    AUTO_SLOTS.store(explicit.is_none(), std::sync::atomic::Ordering::Relaxed);
    let max_transcodes = explicit.unwrap_or_else(|| snapshot().max_transcodes);
    let opensubtitles_api_key =
        painel_ou_ambiente(pool, "opensubtitles_api_key", "RUSTYFIN_OPENSUBTITLES_API_KEY").await;
    let opensubtitles_username =
        painel_ou_ambiente(pool, "opensubtitles_username", "RUSTYFIN_OPENSUBTITLES_USERNAME").await;
    let opensubtitles_password =
        painel_ou_ambiente(pool, "opensubtitles_password", "RUSTYFIN_OPENSUBTITLES_PASSWORD").await;
    if let Ok(mut w) = cell().write() {
        *w = Runtime {
            tmdb_api_key: key.filter(|k| !k.is_empty()),
            tmdb_language: lang,
            server_name,
            scan_interval_secs,
            max_transcodes,
            opensubtitles_api_key,
            opensubtitles_username,
            opensubtitles_password,
        };
    }
    crate::transcode::set_max_slots(max_transcodes);
}

pub const MAX_TRANSCODES_LIMIT: usize = 16;

/// Alterações pedidas pelo painel; `None` deixa o valor como está.
#[derive(Default)]
pub struct Alteracoes<'a> {
    pub server_name: Option<&'a str>,
    pub scan_interval_secs: Option<u64>,
    pub max_transcodes: Option<usize>,
    /// `Some("")` apaga a chave salva (volta ao valor do ambiente, se houver).
    pub tmdb_api_key: Option<&'a str>,
    pub tmdb_language: Option<&'a str>,
    /// Para os três campos do `OpenSubtitles`, `Some("")` apaga o valor salvo.
    pub opensubtitles_api_key: Option<&'a str>,
    pub opensubtitles_username: Option<&'a str>,
    pub opensubtitles_password: Option<&'a str>,
}

/// Valida e grava todas as alterações numa única transação, e publica o estado efetivo uma vez. A trava cobre a
/// gravação e a publicação juntas: duas requisições simultâneas não se intercalam, e uma falha no meio não deixa
/// metade das configurações aplicadas.
pub async fn update(
    pool: &DbPool,
    config: &AppConfig,
    alteracoes: &Alteracoes<'_>,
) -> Result<Result<(), &'static str>, sqlx::Error> {
    let name = alteracoes.server_name.map(str::trim);
    if let Some(n) = name {
        if n.is_empty() || n.chars().count() > 64 || n.chars().any(char::is_control) {
            return Ok(Err(t!(
                "Nome do servidor inválido (1 a 64 caracteres).",
                "Invalid server name (1 to 64 characters).",
            )));
        }
    }
    if alteracoes.scan_interval_secs.is_some_and(|s| s != 0 && !(10..=86_400).contains(&s)) {
        return Ok(Err(t!(
            "Intervalo do scan: 0 (desligado) ou de 10 a 86400 segundos.",
            "Scan interval: 0 (off) or from 10 to 86400 seconds."
        )));
    }
    if alteracoes.max_transcodes.is_some_and(|m| !(1..=MAX_TRANSCODES_LIMIT).contains(&m)) {
        return Ok(Err(t!(
            "Transcodificações simultâneas: de 1 a 16.",
            "Simultaneous transcodes: from 1 to 16.",
        )));
    }
    static GUARD: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _guard = GUARD.lock().await;
    let mut tx = pool.begin().await?;
    if let Some(n) = name {
        write(&mut tx, "server_name", Some(n)).await?;
    }
    if let Some(s) = alteracoes.scan_interval_secs {
        write(&mut tx, "scan_interval_secs", Some(&s.to_string())).await?;
    }
    if let Some(m) = alteracoes.max_transcodes {
        write(&mut tx, "max_transcodes", Some(&m.to_string())).await?;
    }
    if let Some(k) = alteracoes.tmdb_api_key.map(str::trim) {
        write(&mut tx, "tmdb_api_key", if k.is_empty() { None } else { Some(k) }).await?;
    }
    if let Some(l) = alteracoes.tmdb_language.map(str::trim) {
        write(&mut tx, "tmdb_language", if l.is_empty() { None } else { Some(l) }).await?;
    }
    for (chave, valor) in [
        ("opensubtitles_api_key", alteracoes.opensubtitles_api_key),
        ("opensubtitles_username", alteracoes.opensubtitles_username),
        ("opensubtitles_password", alteracoes.opensubtitles_password),
    ] {
        if let Some(v) = valor.map(str::trim) {
            write(&mut tx, chave, if v.is_empty() { None } else { Some(v) }).await?;
        }
    }
    tx.commit().await?;
    load(pool, config).await;
    Ok(Ok(()))
}

/// Chave para exibir sem revelar: só os 4 últimos caracteres.
pub fn mask_key(key: &str) -> String {
    let tail: String = key.chars().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect();
    format!("••••{tail}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_sane() {
        let r = Runtime::default();
        assert_eq!((r.server_name.as_str(), r.scan_interval_secs, r.max_transcodes), ("Rustyfin", 300, 2));
    }

    #[test]
    fn masks_keys() {
        assert_eq!(mask_key("0123456789abcdef"), "••••cdef");
        assert_eq!(mask_key("ab"), "••••ab");
    }
}
