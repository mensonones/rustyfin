//! Diagnóstico local: histórico limitado, sem conteúdo dos logs, e métricas sob demanda.
use serde::Serialize;
use std::{
    collections::VecDeque,
    path::Path,
    sync::{Mutex, OnceLock},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::{process::Command, sync::Mutex as AsyncMutex};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::{Layer, layer::Context};

const MAX_EVENTOS: usize = 128;
const INTERVALO: Duration = Duration::from_secs(5);
const INTERVALO_DISCO: Duration = Duration::from_secs(30);

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct Falha {
    timestamp: u64,
    categoria: &'static str,
    nivel: &'static str,
    status: Option<u16>,
    vezes: u64,
}

#[derive(Default)]
struct Historico {
    eventos: VecDeque<Falha>,
    total: u64,
}

impl Historico {
    fn adicionar(&mut self, categoria: &'static str, nivel: &'static str, status: Option<u16>) {
        let timestamp = SystemTime::now().duration_since(UNIX_EPOCH)
            .unwrap_or_default().as_secs();
        self.total = self.total.saturating_add(1);
        if let Some(ultimo) = self.eventos.front_mut()
            && ultimo.categoria == categoria && ultimo.nivel == nivel && ultimo.status == status
            && timestamp.saturating_sub(ultimo.timestamp) <= 60
        {
            ultimo.vezes = ultimo.vezes.saturating_add(1);
            ultimo.timestamp = timestamp;
            return;
        }
        self.eventos.push_front(Falha { timestamp, categoria, nivel, status, vezes: 1 });
        self.eventos.truncate(MAX_EVENTOS);
    }
}

static HISTORICO: Mutex<Historico> = Mutex::new(Historico {
    eventos: VecDeque::new(), total: 0,
});
static INICIO: OnceLock<Instant> = OnceLock::new();

pub fn iniciar() {
    INICIO.get_or_init(Instant::now);
}

fn registrar(categoria: &'static str, nivel: &'static str, status: Option<u16>) {
    HISTORICO.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
        .adicionar(categoria, nivel, status);
}

/// Nunca lê mensagens/campos de eventos. Só usa a categoria conhecida e o nível.
pub struct Camada;

fn categoria_log(target: &str) -> Option<&'static str> {
    let modulo = target.strip_prefix("rustyfin::")?.split("::").next()?;
    match modulo {
        "scanner" | "library" => Some("scan"),
        "transcode" => Some("transcode"),
        "trickplay" | "cache" => Some("cache"),
        "metadata" | "anilist" | "opensubtitles" => Some("metadata"),
        "db" | "user_data" => Some("database"),
        "api" => Some("api"),
        _ => None,
    }
}

impl<S: Subscriber> Layer<S> for Camada {
    fn on_event(&self, evento: &Event<'_>, _ctx: Context<'_, S>) {
        let meta = evento.metadata();
        let nivel = match *meta.level() {
            Level::WARN => "warning",
            Level::ERROR => "error",
            _ => return,
        };
        if let Some(categoria) = categoria_log(meta.target()) {
            registrar(categoria, nivel, None);
        }
    }
}

/// Registra apenas códigos HTTP 5xx e categorias fixas, nunca o caminho em si.
pub async fn observar_http(
    req: axum::extract::Request, next: axum::middleware::Next,
) -> axum::response::Response {
    let segmento = req.uri().path().trim_start_matches('/').split('/').next();
    let categoria = match segmento {
        Some("Videos" | "Audio") => "playback",
        Some("admin") => "admin",
        _ => "api",
    };
    let resposta = next.run(req).await;
    if resposta.status().is_server_error() {
        registrar(categoria, "error", Some(resposta.status().as_u16()));
    }
    resposta
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct Recursos {
    rss_bytes: Option<u64>,
    cpu_percent: Option<f64>,
    disk_free_bytes: Option<u64>,
    regenerable_cache_bytes: Option<u64>,
    trickplay_bytes: Option<u64>,
}

#[derive(Default)]
pub struct Amostrador {
    estado: AsyncMutex<Estado>,
}

#[derive(Default)]
struct Estado {
    amostra: Recursos,
    ultima: Option<Instant>,
    ultimo_disco: Option<Instant>,
    cpu_anterior: Option<(Instant, u64)>,
    hz_consultado: bool,
    hz: Option<u64>,
}

fn rss(texto: &str) -> Option<u64> {
    let linha = texto.lines().find_map(|s| s.strip_prefix("VmRSS:"))?;
    let mut campos = linha.split_whitespace();
    let kb = campos.next()?.parse::<u64>().ok()?;
    (campos.next()? == "kB").then(|| kb.saturating_mul(1024))
}

fn ticks_cpu(stat: &str) -> Option<u64> {
    // O nome do processo pode conter espaços e parênteses; os campos seguintes são fixos.
    let (_, resto) = stat.rsplit_once(')')?;
    let mut campos = resto.split_whitespace();
    let usuario = campos.nth(11)?.parse::<u64>().ok()?;
    let sistema = campos.next()?.parse::<u64>().ok()?;
    Some(usuario.saturating_add(sistema))
}

fn percentual(anterior: (Instant, u64), agora: (Instant, u64), hz: u64) -> Option<f64> {
    let segundos = agora.0.checked_duration_since(anterior.0)?.as_secs_f64();
    let ticks = agora.1.checked_sub(anterior.1)?;
    (hz > 0 && segundos > 0.0).then(|| ticks as f64 * 100.0 / (hz as f64 * segundos))
}

async fn comando(programa: &str, args: &[&std::ffi::OsStr]) -> Option<String> {
    let subprocesso = Command::new(programa).args(args).kill_on_drop(true).output();
    let saida = tokio::time::timeout(Duration::from_secs(1), subprocesso).await.ok()?.ok()?;
    if !saida.status.success() { return None; }
    String::from_utf8(saida.stdout).ok()
}

async fn medir_processo(estado: &mut Estado) {
    if !cfg!(any(target_os = "linux", target_os = "android")) {
        return;
    }
    estado.amostra.rss_bytes = tokio::fs::read_to_string("/proc/self/status")
        .await.ok().as_deref().and_then(rss);
    if !estado.hz_consultado {
        let hz = comando("getconf", &[std::ffi::OsStr::new("CLK_TCK")]).await
            .and_then(|s| s.trim().parse::<u64>().ok()).filter(|n| *n > 0);
        estado.hz = hz;
        estado.hz_consultado = true;
    }
    let atual = tokio::fs::read_to_string("/proc/self/stat").await.ok().as_deref()
        .and_then(ticks_cpu).map(|n| (Instant::now(), n));
    estado.amostra.cpu_percent = estado.cpu_anterior.zip(atual)
        .and_then(|(anterior, agora)| percentual(anterior, agora, estado.hz?));
    estado.cpu_anterior = atual;
}

fn ler_df(texto: &str) -> Option<u64> {
    // Formato POSIX de df -Pk: dispositivo, total, usado, disponível, percentual, montagem.
    texto.lines().nth(1)?.split_whitespace().nth(3)?
        .parse::<u64>().ok().map(|kb| kb.saturating_mul(1024))
}

async fn disco_livre(cache: &Path) -> Option<u64> {
    if !cfg!(unix) { return None; }
    let caminho = match tokio::fs::canonicalize(cache).await {
        Ok(c) => c,
        Err(_) => tokio::fs::canonicalize(cache.parent()?).await.ok()?,
    };
    comando("df", &[std::ffi::OsStr::new("-Pk"), caminho.as_os_str()])
        .await.as_deref().and_then(ler_df)
}

impl Amostrador {
    async fn medir(&self, config: &crate::config::AppConfig) -> Recursos {
        let mut estado = self.estado.lock().await;
        if estado.ultima.is_none_or(|t| t.elapsed() >= INTERVALO) {
            medir_processo(&mut estado).await;
            estado.ultima = Some(Instant::now());
        }
        if estado.ultimo_disco.is_none_or(|t| t.elapsed() >= INTERVALO_DISCO) {
            // Não percorre o cache enquanto uma reprodução está ativa.
            if config.recursos.ocupado().await {
                estado.amostra.disk_free_bytes = disco_livre(&config.cache_dir).await;
            } else {
                let (disco, cache, trickplay) = tokio::join!(
                    disco_livre(&config.cache_dir),
                    tokio::time::timeout(
                        Duration::from_secs(1), crate::cache::medir_recriaveis(&config.cache_dir),
                    ),
                    tokio::time::timeout(
                        Duration::from_secs(1), crate::cache::medir_trickplay(&config.cache_dir),
                    ),
                );
                estado.amostra.disk_free_bytes = disco;
                estado.amostra.regenerable_cache_bytes = cache.ok().and_then(Result::ok);
                estado.amostra.trickplay_bytes = trickplay.ok().and_then(Result::ok);
            }
            estado.ultimo_disco = Some(Instant::now());
        }
        estado.amostra.clone()
    }

    pub async fn snapshot(
        &self, config: &crate::config::AppConfig, reproduzindo: usize, pausados: usize,
    ) -> serde_json::Value {
        let recursos = self.medir(config).await;
        let hls = crate::transcode::sessoes_hls_ativas().await;
        let prioridade = config.recursos.ocupado().await;
        let historico = HISTORICO.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        serde_json::json!({
            "uptimeSeconds": INICIO.get_or_init(Instant::now).elapsed().as_secs(),
            "resources": recursos,
            "sessions": { "playing": reproduzindo, "paused": pausados, "hls": hls },
            "playbackPriority": prioridade,
            "failureCount": historico.total,
            "failures": historico.eventos,
            "historyLimit": MAX_EVENTOS
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn historico_limitado_e_sem_mensagens() {
        let mut h = Historico::default();
        for i in 0..200 {
            h.adicionar(if i % 2 == 0 { "api" } else { "scan" }, "error", None);
        }
        assert_eq!(h.eventos.len(), MAX_EVENTOS);
        assert_eq!(h.total, 200);
        h.adicionar("scan", "error", None);
        assert_eq!(h.eventos[0].vezes, 2);
        assert_eq!(h.total, 201);
        assert_eq!(categoria_log("rustyfin::scanner::identidade"), Some("scan"));
        assert_eq!(categoria_log("externo::token"), None);
    }

    #[tokio::test]
    async fn falha_http_registra_apenas_categoria_e_status() {
        use axum::{Router, body::Body, http::{Request, StatusCode}, routing::get};
        use tower::ServiceExt;
        let rota = Router::new()
            .route("/Videos/:id", get(|| async { StatusCode::SERVICE_UNAVAILABLE }))
            .layer(axum::middleware::from_fn(observar_http));
        let resposta = rota.oneshot(Request::builder().uri("/Videos/identificador-teste?teste=valor-teste")
            .body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(resposta.status(), StatusCode::SERVICE_UNAVAILABLE);
        let h = HISTORICO.lock().unwrap();
        assert!(h.eventos.iter().any(|f| f.categoria == "playback" && f.status == Some(503)));
        let json = serde_json::to_string(&h.eventos).unwrap();
        assert!(!json.contains("identificador-teste"));
        assert!(!json.contains("valor-teste"));
    }

    #[test]
    fn interpreta_metricas_sem_inventar_valores() {
        assert_eq!(rss("Name: rf\nVmRSS: 1234 kB\n"), Some(1_263_616));
        assert_eq!(rss("VmRSS: ? kB"), None);
        assert_eq!(ticks_cpu("13 (um ) nome) S 1 2 3 4 5 6 7 8 9 10 11 13 17"), Some(24));
        assert_eq!(ler_df("header\n/dev/d 1000 100 900 10% /"), Some(921_600));
        assert_eq!(ler_df("sem dados"), None);
        let t = Instant::now();
        assert!((percentual((t, 10), (t + Duration::from_secs(2), 110), 100).unwrap() - 50.0).abs() < f64::EPSILON);
        assert_eq!(percentual((t, 10), (t, 10), 100), None);
    }
}
