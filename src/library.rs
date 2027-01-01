//! Varredura automática da biblioteca: scan inicial, por eventos do sistema de arquivos,
//! periódico (polling de segurança) e sob demanda.

use crate::{config::AppConfig, db::DbPool, libraries, metadata, scanner};
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::sync::{Notify, Semaphore};
use tracing::{info, warn};

static RUNNING: AtomicBool = AtomicBool::new(false);
/// Há um scan pedido que ainda não começou.
static PENDING: AtomicBool = AtomicBool::new(false);
/// O próximo scan não precisa esperar o debounce (pedido explícito, não rajada de eventos).
static IMMEDIATE: AtomicBool = AtomicBool::new(false);
// Horário, totais e resultado do mesmo ciclo são publicados juntos.
#[derive(Clone, Copy, Default)]
pub(crate) struct UltimoScan {
    pub fim: i64,
    pub resultado: scanner::ResultadoScan,
}

static ULTIMO_SCAN: Mutex<Option<UltimoScan>> = Mutex::new(None);

pub(crate) fn ultimo_scan() -> Option<UltimoScan> {
    *ULTIMO_SCAN.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub(crate) fn scan_em_andamento() -> (bool, bool) {
    (RUNNING.load(Ordering::Relaxed), PENDING.load(Ordering::Relaxed))
}

/// (em andamento, pendente, fim do último scan em segundos desde 1970 ou 0, arquivos vistos no último scan)
pub fn scan_status() -> (bool, bool, i64, usize) {
    let (running, pending) = scan_em_andamento();
    let ultimo = ultimo_scan().unwrap_or_default();
    (running, pending, ultimo.fim, ultimo.resultado.arquivos)
}

/// Pede um scan imediato (painel, `/Library/Refresh`): sem esperar o debounce dos eventos de arquivo.
pub fn request_scan_now(trigger: &ScanTrigger) {
    PENDING.store(true, Ordering::Relaxed);
    IMMEDIATE.store(true, Ordering::Relaxed);
    trigger.notify_one();
}

/// Dispara um novo scan (usado por `/Library/Refresh` e pelo watcher). Pedidos feitos durante
/// um scan são coalescidos em um único scan seguinte.
pub type ScanTrigger = Arc<Notify>;

/// Espera após o primeiro evento para agrupar rajadas (ex.: cópia de um arquivo grande).
const DEBOUNCE: Duration = Duration::from_secs(3);

const WATCHED_EXTENSIONS: &[&str] = &[
    "mkv", "mp4", "avi", "mov", "webm", "m4v", "ts", "jpg", "jpeg", "png", "webp", "srt",
];

/// Evento relevante: criação/remoção/alteração de vídeo, imagem, legenda ou pasta.
/// Ignora acessos, temporários (`.part`, `.tmp`) e os diretórios internos de cache e dados permanentes.
fn is_relevant(event: &Event, cache_dir: &Path, user_data_dir: &Path) -> bool {
    if !matches!(
        event.kind,
        EventKind::Create(_) | EventKind::Remove(_) | EventKind::Modify(_)
    ) {
        return false;
    }
    event.paths.iter().any(|p| {
        if p.starts_with(cache_dir) || p.starts_with(user_data_dir) {
            return false;
        }
        match p.extension().and_then(|e| e.to_str()) {
            Some(ext) => WATCHED_EXTENSIONS.contains(&ext.to_lowercase().as_str()),
            None => true, // pasta (ou arquivo sem extensão): pode conter mídia
        }
    })
}

struct Watching {
    watcher: RecommendedWatcher,
    watched: HashSet<PathBuf>,
}

impl Watching {
    fn new(trigger: ScanTrigger, cache_dir: PathBuf, user_data_dir: PathBuf) -> notify::Result<Self> {
        let watcher = notify::recommended_watcher(move |res: notify::Result<Event>| match res {
            Ok(event) if is_relevant(&event, &cache_dir, &user_data_dir) => trigger.notify_one(),
            Ok(_) => {}
            Err(e) => warn!("{}", tf!(
                "Erro no monitor de pastas: {}",
                "Folder watcher error: {}",
                e,
            )),
        })?;
        Ok(Self { watcher, watched: HashSet::new() })
    }

    /// Passa a monitorar pastas que existem e ainda não eram monitoradas (podem surgir depois).
    fn sync(&mut self, dirs: &[PathBuf]) {
        for dir in dirs {
            if self.watched.contains(dir) || !dir.is_dir() {
                continue;
            }
            match self.watcher.watch(dir, RecursiveMode::Recursive) {
                Ok(()) => {
                    info!("{}", tf!(
                        "Monitorando alterações em: {}",
                        "Watching changes in: {}",
                        dir.display(),
                    ));
                    self.watched.insert(dir.clone());
                }
                Err(e) => warn!("{}", tf!(
                    "Não foi possível monitorar {} ({}); o scan periódico continua ativo.",
                    "Could not watch {} ({}); the periodic scan stays active.",
                    dir.display(),
                    e
                )),
            }
        }
    }
}

pub fn spawn_autoscan(pool: DbPool, config: Arc<AppConfig>, trigger: ScanTrigger) {
    tokio::spawn(async move {
        let mut watching = if config.watch_enabled {
            match Watching::new(trigger.clone(), config.cache_dir.clone(), config.user_data_dir.clone()) {
                Ok(w) => Some(w),
                Err(e) => {
                    warn!("{}", tf!(
                        "Monitor de pastas indisponível ({}); usando apenas scan periódico.",
                        "Folder watcher unavailable ({}); using the periodic scan only.",
                        e
                    ));
                    None
                }
            }
        } else {
            None
        };

        loop {
            let libs = match libraries::list(&pool).await {
                Ok(l) => l,
                Err(e) => {
                    // Uma lista vazia por erro faria o scan apagar o catálogo: pula e tenta de novo.
                    warn!("{}", tf!(
                        "Falha ao ler as bibliotecas; scan adiado: {}",
                        "Failed to read the libraries; scan postponed: {}",
                        e,
                    ));
                    *ULTIMO_SCAN.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(UltimoScan {
                        fim: SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64),
                        resultado: scanner::ResultadoScan::default(),
                    });
                    tokio::time::sleep(Duration::from_secs(30)).await;
                    continue;
                }
            };
            PENDING.store(false, Ordering::Relaxed);
            RUNNING.store(true, Ordering::Relaxed);
            let resultado = scanner::executar_scan(
                &pool, &libs, &config.recursos, scanner::exigir_marcador(),
            ).await;
            config.recursos.esperar_ocioso().await;
            metadata::enrich_pending(&pool, &config).await;
            config.recursos.esperar_ocioso().await;
            crate::anilist::enriquecer(&pool, &config).await;
            crate::api::facets::invalidar();
            // Assinaturas de conteúdo que a varredura adiou: não atrasam a biblioteca.
            static HASHING: Semaphore = Semaphore::const_new(1);
            if let Ok(guard) = HASHING.try_acquire() {
                let (pool, recursos) = (pool.clone(), config.recursos.clone());
                tokio::spawn(async move {
                    let _guard = guard;
                    scanner::completar_hashes_com_recursos(&pool, &recursos).await;
                });
            }
            static MINIATURAS: Semaphore = Semaphore::const_new(1);
            if config.trickplay && !crate::transcode::direct_play_only()
                && let Ok(guard) = MINIATURAS.try_acquire() {
                let (pool, config) = (pool.clone(), config.clone());
                tokio::spawn(async move {
                    let _guard = guard;
                    crate::trickplay::gerar_pendentes_com_recursos(
                        &pool, &config.cache_dir, &config.recursos,
                    ).await;
                });
            }
            // Legendas automáticas e pré-geração de capas: no máximo um produtor de cada tipo.
            static LEGENDAS: Semaphore = Semaphore::const_new(1);
            if crate::opensubtitles::ligado() && let Ok(guard) = LEGENDAS.try_acquire() {
                let (pool, config) = (pool.clone(), config.clone());
                tokio::spawn(async move {
                    let _guard = guard;
                    crate::opensubtitles::baixar_pendentes_com_recursos(
                        &pool, &config.user_data_dir, &config.recursos,
                    ).await;
                });
            }
            static CAPAS: Semaphore = Semaphore::const_new(1);
            if !crate::transcode::direct_play_only() && let Ok(guard) = CAPAS.try_acquire() {
                let (pool, config) = (pool.clone(), config.clone());
                tokio::spawn(async move {
                    let _guard = guard;
                    crate::api::images::pregenerate(pool, config).await;
                });
            }
            *ULTIMO_SCAN.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(UltimoScan {
                fim: SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64),
                resultado,
            });
            RUNNING.store(false, Ordering::Relaxed);

            // Pastas novas (adicionadas no painel) passam a ser monitoradas a cada ciclo.
            if let Some(w) = watching.as_mut() {
                let dirs: Vec<PathBuf> = libs
                    .iter()
                    .flat_map(|l| l.paths.iter().map(PathBuf::from))
                    .collect::<HashSet<_>>()
                    .into_iter()
                    .collect();
                w.sync(&dirs);
            }

            let interval = crate::settings::scan_interval_secs();
            if interval == 0 {
                trigger.notified().await;
            } else {
                tokio::select! {
                    () = trigger.notified() => {}
                    () = tokio::time::sleep(Duration::from_secs(interval)) => {}
                }
            }

            // Debounce: aguarda a rajada de eventos terminar e descarta o aviso acumulado,
            // senão cada cópia de arquivo geraria um scan extra.
            if !IMMEDIATE.swap(false, Ordering::Relaxed) {
                tokio::time::sleep(DEBOUNCE).await;
                let _ = tokio::time::timeout(Duration::ZERO, trigger.notified()).await;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use notify::event::{AccessKind, CreateKind, ModifyKind};

    fn ev(kind: EventKind, path: &str) -> Event {
        Event::new(kind).add_path(PathBuf::from(path))
    }

    #[test]
    fn relevance_filter() {
        let cache = Path::new("/data/cache");
        let dados = Path::new("/data/userdata");
        let create = EventKind::Create(CreateKind::File);
        assert!(is_relevant(&ev(create, "/media/a.MKV"), cache, dados));
        assert!(is_relevant(&ev(create, "/media/poster.jpg"), cache, dados));
        assert!(is_relevant(&ev(create, "/media/a.SRT"), cache, dados));
        assert!(is_relevant(&ev(create, "/media/NovaPasta"), cache, dados));
        assert!(is_relevant(&ev(EventKind::Modify(ModifyKind::Any), "/media/a.mp4"), cache, dados));
        assert!(!is_relevant(&ev(create, "/media/a.mkv.part"), cache, dados));
        assert!(!is_relevant(&ev(create, "/media/notas.txt"), cache, dados));
        assert!(!is_relevant(&ev(create, "/data/cache/thumbs/x.jpg"), cache, dados));
        assert!(!is_relevant(&ev(create, "/data/userdata/legendas/x.srt"), cache, dados));
        assert!(!is_relevant(&ev(EventKind::Access(AccessKind::Any), "/media/a.mkv"), cache, dados));
    }
}
