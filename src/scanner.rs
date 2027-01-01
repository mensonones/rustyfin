mod identidade;

use crate::{
    db::DbPool,
    libraries::{self, LibRef, Library},
    models::MediaStream,
    parser::{self, Kind, Parsed},
    recursos::Recursos,
};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, UNIX_EPOCH},
};
use tokio::process::Command;
use tracing::{error, info, warn};
use uuid::Uuid;
use walkdir::WalkDir;

const VIDEO_EXTENSIONS: &[&str] = &["mkv", "mp4", "avi", "mov", "webm", "m4v", "ts"];

pub struct MediaMetadata {
    pub duration_ticks: i64,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub video_codec: Option<String>,
    pub audio_codec: Option<String>,
    pub streams: Vec<MediaStream>,
    /// Capítulos do arquivo (podem não existir).
    pub chapters: Vec<crate::capitulos::Capitulo>,
}

/// ID inicial determinístico (UUID v5 do caminho). Mudanças reconhecidas mantêm o ID anterior.
pub fn item_id_for_path(path: &str) -> String {
    Uuid::new_v5(&Uuid::NAMESPACE_URL, path.as_bytes())
        .simple()
        .to_string()
}

const IMAGE_EXTENSIONS: &[&str] = &["jpg", "jpeg", "png", "webp"];
/// Nomes de pasta (sem extensão) aceitos como poster/backdrop quando o filme está sozinho na pasta.
const FOLDER_POSTERS: &[&str] = &["poster", "cover", "folder", "movie"];
const FOLDER_BACKDROPS: &[&str] = &["backdrop", "fanart", "background", "landscape"];
const SERIES_POSTERS: &[&str] = &["poster", "cover", "folder"];
const SEASON_POSTERS: &[&str] = &["folder", "poster"];

type FolderArt = HashMap<PathBuf, HashMap<String, PathBuf>>;

/// Arquivo relevante (vídeo, imagem ou legenda) de uma pasta, listado uma única vez por varredura.
struct DirEntryInfo {
    path: PathBuf,
    is_file: bool,
}

/// Conteúdo de cada pasta com vídeos. Sem isto, cada vídeo relistava a própria pasta e fazia um `stat`
/// por entrada (N vídeos × N entradas): em pastas grandes ou em montagens lentas a varredura não terminava.
type DirListings = HashMap<PathBuf, Vec<DirEntryInfo>>;

/// Lista uma pasta sem um `stat` por entrada (só os links simbólicos precisam resolver o destino).
fn list_dir(dir: &Path) -> Vec<DirEntryInfo> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .filter_map(std::result::Result::ok)
        .map(|entry| {
            let is_file = match entry.file_type() {
                Ok(kind) if kind.is_symlink() => entry.path().is_file(),
                Ok(kind) => kind.is_file(),
                Err(_) => false,
            };
            DirEntryInfo { path: entry.path(), is_file }
        })
        .collect()
}

#[derive(Debug, Default, PartialEq, Eq)]
struct LocalAssets {
    poster: Option<String>,
    backdrop: Option<String>,
    subtitle: Option<String>,
    series_poster: Option<String>,
    series_backdrop: Option<String>,
    season_poster: Option<String>,
}

/// Sufixos de `Filme.<sufixo>.srt` lidos como português do Brasil (sem diferença de caixa).
const SUFIXOS_PTBR: &[&str] = &["pt-br", "pt_br", "ptbr", "pob", "pt", "por"];

/// Prioridade de `<legenda>.srt` para o vídeo `<video>`: `0` para `<video>.pt-BR.srt` (e os outros
/// sufixos de português), `1` para `<video>.srt`; `None` se a legenda não é desse vídeo.
fn prioridade_da_legenda(video: &str, legenda: &str) -> Option<u8> {
    if legenda == video {
        return Some(1);
    }
    let sufixo = legenda.strip_prefix(video)?.strip_prefix('.')?;
    SUFIXOS_PTBR.iter().any(|s| sufixo.eq_ignore_ascii_case(s)).then_some(0)
}

/// Idioma de uma legenda externa pelo nome (`Filme.pt-BR.srt` → `por`); `None` para `Filme.srt`.
pub fn idioma_da_legenda(caminho: &str) -> Option<&'static str> {
    let nome = Path::new(caminho).file_stem()?.to_str()?;
    let (_, sufixo) = nome.rsplit_once('.')?;
    SUFIXOS_PTBR.iter().any(|s| sufixo.eq_ignore_ascii_case(s)).then_some("por")
}

/// Procura imagens e legendas locais ao lado do vídeo (bloqueante: use `spawn_blocking`).
///
/// - `<nome>.jpg`, `<nome>-poster.jpg` → poster; `<nome>-fanart.jpg`, `<nome>-backdrop.jpg` → backdrop
/// - `poster.jpg`/`cover.jpg`/`folder.jpg`... só valem se o vídeo é o único da pasta
///   (evita que todos os filmes de uma pasta "solta" herdem o mesmo poster).
/// - `<nome>.srt` → legenda de texto; o nome base deve coincidir com o do vídeo.
///   `<nome>.pt-BR.srt` (ou `.pt`, `.por`...) tem preferência e é anunciada em português.
fn find_local_assets(video: &Path, listings: &DirListings) -> LocalAssets {
    let (Some(dir), Some(stem)) = (video.parent(), video.file_stem().and_then(|s| s.to_str())) else {
        return LocalAssets::default();
    };
    let fallback;
    let entries: &[DirEntryInfo] = if let Some(listing) = listings.get(dir) {
        listing
    } else {
        fallback = list_dir(dir);
        &fallback
    };

    let image_stem = stem.to_lowercase();
    let mut videos = 0usize;
    // (prioridade, caminho): menor prioridade vence.
    let mut poster: Option<(u8, PathBuf)> = None;
    let mut backdrop: Option<(u8, PathBuf)> = None;
    let mut folder_poster: Option<(u8, PathBuf)> = None;
    let mut folder_backdrop: Option<(u8, PathBuf)> = None;
    let mut subtitle: Option<(u8, bool, PathBuf)> = None;

    for info in entries {
        let p = &info.path;
        let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("");
        if ext.eq_ignore_ascii_case("srt") {
            let prioridade = p
                .file_stem()
                .and_then(|s| s.to_str())
                .and_then(|legenda| prioridade_da_legenda(stem, legenda));
            if let (Some(prioridade), true) = (prioridade, info.is_file) {
                // `Filme.pt-BR.srt` vence `Filme.srt`; com o mesmo nome, vence a extensão
                // minúscula.
                let candidate = (prioridade, ext != "srt", p.clone());
                if subtitle.as_ref().is_none_or(|current| &candidate < current) {
                    subtitle = Some(candidate);
                }
            }
            continue;
        }
        if !info.is_file {
            continue;
        }
        let ext = ext.to_lowercase();
        if VIDEO_EXTENSIONS.contains(&ext.as_str()) {
            videos += 1;
            continue;
        }
        if !IMAGE_EXTENSIONS.contains(&ext.as_str()) {
            continue;
        }
        let name = p
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_lowercase();

        let consider = |slot: &mut Option<(u8, PathBuf)>, prio: u8| {
            if slot.as_ref().is_none_or(|(p0, _)| prio < *p0) {
                *slot = Some((prio, p.clone()));
            }
        };

        if name == format!("{image_stem}-poster") {
            consider(&mut poster, 0);
        } else if name == image_stem {
            consider(&mut poster, 1);
        } else if name == format!("{image_stem}-fanart") || name == format!("{image_stem}-backdrop") {
            consider(&mut backdrop, 0);
        } else if let Some(i) = FOLDER_POSTERS.iter().position(|n| *n == name) {
            consider(&mut folder_poster, i as u8);
        } else if let Some(i) = FOLDER_BACKDROPS.iter().position(|n| *n == name) {
            consider(&mut folder_backdrop, i as u8);
        }
    }

    let alone = videos <= 1;
    let to_s = |o: Option<(u8, PathBuf)>| o.map(|(_, p)| p.to_string_lossy().to_string());
    LocalAssets {
        poster: to_s(poster.or(if alone { folder_poster } else { None })),
        backdrop: to_s(backdrop.or(if alone { folder_backdrop } else { None })),
        subtitle: subtitle.map(|(_, _, path)| path.to_string_lossy().into_owned()),
        ..Default::default()
    }
}

fn add_folder_art(art: &mut FolderArt, path: &Path) {
    let (Some(dir), Some(stem)) = (path.parent(), path.file_stem().and_then(|s| s.to_str())) else {
        return;
    };
    let name = stem.to_lowercase();
    if SERIES_POSTERS.contains(&name.as_str()) || FOLDER_BACKDROPS.contains(&name.as_str()) {
        let entry = art.entry(dir.to_path_buf()).or_default().entry(name);
        entry
            .and_modify(|current| {
                if path < current.as_path() {
                    *current = path.to_path_buf();
                }
            })
            .or_insert_with(|| path.to_path_buf());
    }
}

fn folder_image(art: &FolderArt, dir: &Path, names: &[&str]) -> Option<String> {
    let entries = art.get(dir)?;
    names.iter().find_map(|&name| entries.get(name)).map(|p| p.to_string_lossy().into_owned())
}

fn normalize_series_key(name: &str) -> String {
    name.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

/// Identidade da série: nome normalizado + ano de estreia quando conhecido, para que
/// "Ghosts (2019)" e "Ghosts (2021)" sejam séries distintas.
fn series_key(name: &str, year: Option<i32>) -> String {
    match year {
        Some(y) => format!("{} ({y})", normalize_series_key(name)),
        None => normalize_series_key(name),
    }
}

/// ID determinístico da série (UUID v5): mesmos episódios, mesma série.
pub fn series_id_for(series_name: &str, year: Option<i32>) -> String {
    let key = format!("series:{}", series_key(series_name, year));
    Uuid::new_v5(&Uuid::NAMESPACE_URL, key.as_bytes()).simple().to_string()
}

pub fn season_id_for(series_name: &str, year: Option<i32>, season: i32) -> String {
    let key = format!("season:{}:{}", series_key(series_name, year), season);
    Uuid::new_v5(&Uuid::NAMESPACE_URL, key.as_bytes()).simple().to_string()
}

/// Séries e temporadas cujo ID antigo já foi conferido neste processo: a migração roda uma vez por série e temporada, e
/// não a cada episódio de cada varredura.
type SerieMigrada = (String, i32, Option<i32>);

fn migradas() -> &'static Mutex<HashSet<SerieMigrada>> {
    static MIGRADAS: OnceLock<Mutex<HashSet<SerieMigrada>>> = OnceLock::new();
    MIGRADAS.get_or_init(|| Mutex::new(HashSet::new()))
}

/// Antes de o ano entrar na identidade, o ID dependia só do nome. Ao passar para o ID novo, os dados da série (TMDB), o
/// poster da temporada e os **favoritos** são copiados do ID antigo, para não perder o enriquecimento, nem refazer as
/// buscas, nem sumir com a marcação. Só copia se o ano gravado for compatível; os favoritos só se o nome não tiver outra
/// série de ano diferente (senão não dá para saber para qual delas a marcação era). O progresso dos usuários fica nos
/// episódios (`playback_state`) e não é afetado.
async fn migrate_legacy_series(
    pool: &DbPool,
    name: &str,
    year: i32,
    season: Option<i32>,
) -> Result<(), sqlx::Error> {
    let chave = (name.to_lowercase(), year, season);
    if !migradas().lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(chave.clone()) {
        return Ok(());
    }
    let resultado = migrar_ids_antigos(pool, name, year, season).await;
    if resultado.is_err() {
        // Falhou: a próxima varredura tenta de novo.
        migradas().lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(&chave);
    }
    resultado
}

async fn migrar_ids_antigos(pool: &DbPool, name: &str, year: i32, season: Option<i32>) -> Result<(), sqlx::Error> {
    let old_series = series_id_for(name, None);
    let new_series = series_id_for(name, Some(year));
    // Primeiro uma leitura: só escreve quando há de fato algo antigo a copiar.
    let copiar_serie: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM series WHERE id = ?1 AND (year IS NULL OR year = ?3))          AND NOT EXISTS (SELECT 1 FROM series WHERE id = ?2)",
    )
    .bind(&old_series)
    .bind(&new_series)
    .bind(year)
    .fetch_one(pool)
    .await?;
    if copiar_serie {
        sqlx::query(
            "INSERT OR IGNORE INTO series (id, tmdb_id, tmdb_title, overview, rating, genres, year, poster, backdrop) \
             SELECT ?, tmdb_id, tmdb_title, overview, rating, genres, year, poster, backdrop FROM series \
             WHERE id = ? AND (year IS NULL OR year = ?)",
        )
        .bind(&new_series)
        .bind(&old_series)
        .bind(year)
        .execute(pool)
        .await?;
    }
    let (old_season, new_season) = match season {
        Some(n) => (Some(season_id_for(name, None, n)), Some(season_id_for(name, Some(year), n))),
        None => (None, None),
    };
    if let (Some(old), Some(new)) = (&old_season, &new_season) {
        let copiar_temporada: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM season_art WHERE season_id = ?1) \
             AND NOT EXISTS (SELECT 1 FROM season_art WHERE season_id = ?2) \
             AND EXISTS (SELECT 1 FROM series WHERE id = ?3)",
        )
        .bind(old)
        .bind(new)
        .bind(&new_series)
        .fetch_one(pool)
        .await?;
        if copiar_temporada {
            sqlx::query("INSERT OR IGNORE INTO season_art (season_id, poster) SELECT ?, poster FROM season_art WHERE season_id = ?")
                .bind(new)
                .bind(old)
                .execute(pool)
                .await?;
        }
    }

    // Favoritos da série e da temporada: só quando o nome não tem outra série de ano diferente.
    let homonimas: i64 = sqlx::query_scalar(
        "SELECT COUNT(DISTINCT production_year) FROM items \
         WHERE lower(series_name) = lower(?) AND production_year IS NOT NULL AND production_year != ?",
    )
    .bind(name)
    .bind(year)
    .fetch_one(pool)
    .await?;
    if homonimas == 0 {
        copiar_favoritos(pool, &old_series, &new_series).await?;
        if let (Some(old), Some(new)) = (&old_season, &new_season) {
            copiar_favoritos(pool, old, new).await?;
        }
    }
    Ok(())
}

/// Copia, por usuário, a marcação de favorito do ID antigo para o novo (sem apagar a antiga e sem mexer em quem já tem).
async fn copiar_favoritos(pool: &DbPool, antigo: &str, novo: &str) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO playback_state (user_id, item_id, is_favorite) \
         SELECT user_id, ?1, 1 FROM playback_state WHERE item_id = ?2 AND is_favorite = 1 \
         ON CONFLICT(user_id, item_id) DO UPDATE SET is_favorite = 1",
    )
    .bind(novo)
    .bind(antigo)
    .execute(pool)
    .await?;
    Ok(())
}

/// Indexa vídeos e arte de pasta na mesma passagem (rode dentro de `spawn_blocking`).
/// Se houve erro de leitura, arquivos não visitados não podem ser tratados como removidos.
fn collect_media_files(dir: &Path, visitadas: &HashSet<PathBuf>) -> (Vec<PathBuf>, FolderArt, DirListings, bool) {
    let mut complete = true;
    let mut files = Vec::new();
    let mut folder_art = FolderArt::new();
    let mut listings = DirListings::new();
    for entry in WalkDir::new(dir).into_iter().filter_entry(|e| !visitadas.contains(e.path())) {
        match entry {
            Ok(e) => {
                let ext = e.path().extension().and_then(|s| s.to_str()).unwrap_or("").to_lowercase();
                let is_video = VIDEO_EXTENSIONS.contains(&ext.as_str());
                let is_image = IMAGE_EXTENSIONS.contains(&ext.as_str());
                let arquivo = e.file_type().is_file();
                if (is_video || is_image || ext == "srt")
                    && (arquivo || (e.file_type().is_symlink() && e.path().is_file()))
                    && let Some(parent) = e.path().parent() {
                        listings
                            .entry(parent.to_path_buf())
                            .or_default()
                            .push(DirEntryInfo { path: e.path().to_path_buf(), is_file: true });
                    }
                if arquivo && is_video {
                    files.push(e.into_path());
                } else if arquivo && is_image {
                    add_folder_art(&mut folder_art, e.path());
                }
            }
            Err(err) => {
                warn!("{}", tf!(
                    "Erro ao ler {}: {}",
                    "Error reading {}: {}",
                    err.path().unwrap_or(dir).display(),
                    err,
                ));
                complete = false;
            }
        }
    }
    (files, folder_art, listings, complete)
}

/// Associa episódios sem ano só dentro da mesma pasta de série (ou pasta imediata).
/// Anos conflitantes nessa pasta deixam os episódios sem ano no grupo original.
fn completar_anos(arquivos: &mut [(PathBuf, Parsed)]) {
    let pasta_serie = |path: &Path, series: &str, season| {
        parser::artwork_dirs(path, series, season)
            .map(|(pasta, _)| pasta)
            .or_else(|| path.parent())
            .map(Path::to_path_buf)
    };
    let mut anos = HashMap::new();
    for (caminho, item) in arquivos.iter() {
        if let (Kind::Episode { series, season, .. }, Some(ano)) = (&item.kind, item.year) {
            let chave = (pasta_serie(caminho, series, *season), normalize_series_key(series));
            anos.entry(chave)
                .and_modify(|anterior| {
                    if *anterior != Some(ano) {
                        *anterior = None;
                    }
                })
                .or_insert(Some(ano));
        }
    }
    for (caminho, item) in arquivos {
        if let Kind::Episode { series, season, .. } = &item.kind
            && item.year.is_none() {
                let chave = (pasta_serie(caminho, series, *season), normalize_series_key(series));
                item.year = anos.get(&chave).copied().flatten();
            }
    }
}

/// Arquivos processados em paralelo (`RUSTYFIN_SCAN_CONCURRENCY`; padrão: núcleos, entre 2 e 8).
fn scan_concurrency() -> usize {
    std::env::var("RUSTYFIN_SCAN_CONCURRENCY")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .filter(|n| *n > 0)
        .map_or_else(
            || {
                std::thread::available_parallelism()
                    .map_or(2, std::num::NonZero::get)
                    .clamp(2, 8)
            },
            |n| n.min(32),
        )
}

const MARCADOR_RAIZ: &str = ".rustyfin-media";

pub(crate) fn exigir_marcador() -> bool {
    std::env::var("RUSTYFIN_SCAN_REQUIRE_MARKER").is_ok_and(|v| {
        matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on")
    })
}

#[derive(Clone, Copy, Default)]
pub(crate) struct ResultadoScan {
    pub arquivos: usize,
    pub completo: bool,
    pub raizes_indisponiveis: usize,
}

struct Lote {
    raiz: PathBuf,
    arquivos: Vec<(PathBuf, Parsed)>,
    refs: Vec<LibRef>,
    folder_art: FolderArt,
    listings: DirListings,
}

struct RaizesScan {
    exigir_marcador: bool,
    indisponiveis: HashSet<PathBuf>,
}

impl RaizesScan {
    async fn verificar(&mut self, dir: &Path) -> bool {
        let pasta = tokio::fs::metadata(dir).await.is_ok_and(|m| m.is_dir());
        let marcador = !self.exigir_marcador || tokio::fs::symlink_metadata(dir.join(MARCADOR_RAIZ))
            .await.is_ok_and(|m| m.is_file());
        if pasta && marcador {
            return true;
        }
        if self.indisponiveis.insert(dir.to_path_buf()) {
            if pasta {
                warn!("{}", tf!(
                    "Marcador de mídia ausente em {}: catálogo preservado.",
                    "Media marker missing in {}: catalog preserved.",
                    dir.display(),
                ));
            } else {
                warn!("{}", tf!(
                    "Pasta indisponível, ignorada neste scan: {}",
                    "Folder unavailable, skipped in this scan: {}",
                    dir.display(),
                ));
            }
        }
        false
    }

    async fn revalidar(&mut self, raizes: &[(PathBuf, Vec<LibRef>)]) -> bool {
        let mut completas = true;
        for (dir, _) in raizes {
            completas &= self.verificar(dir).await;
        }
        completas
    }
}

async fn coletar_lotes(
    raizes: &[(PathBuf, Vec<LibRef>)], recursos: &Recursos, estado: &mut RaizesScan,
) -> (Vec<Lote>, bool) {
    let mut lotes = Vec::new();
    let mut all_dirs_ok = true;
    let mut visitadas = HashSet::new();
    for (dir, refs) in raizes {
        recursos.esperar_ocioso().await;
        // Uma raiz inacessível não deve ser atravessada por outra raiz ancestral.
        if !estado.verificar(dir).await {
            visitadas.insert(dir.clone());
            all_dirs_ok = false;
            continue;
        }

        info!("{}", tf!("Varrendo diretório: {}", "Scanning folder: {}", dir.display()));

        let dir_owned = dir.clone();
        let anteriores = visitadas.clone();
        let leitura = tokio::task::spawn_blocking(move || collect_media_files(&dir_owned, &anteriores));
        let (files, folder_art, listings) = match leitura.await {
            Ok((files, folder_art, listings, complete)) => {
                if complete {
                    visitadas.insert(dir.clone());
                } else {
                    warn!("{}", tf!(
                        "Varredura incompleta de {}: nada será removido neste ciclo.",
                        "Incomplete scan of {}: nothing will be removed in this cycle.",
                        dir.display()
                    ));
                    all_dirs_ok = false;
                }
                (files, folder_art, listings)
            }
            Err(e) => {
                error!("{}", tf!(
                    "Falha na varredura de {}: {}",
                    "Scan of {} failed: {}",
                    dir.display(),
                    e,
                ));
                all_dirs_ok = false;
                continue;
            }
        };

        let mut arquivos: Vec<_> = files.into_iter().map(|path| {
            let parsed = parser::parse_path(&path);
            (path, parsed)
        }).collect();
        completar_anos(&mut arquivos);
        lotes.push(Lote { raiz: dir.clone(), arquivos, refs: refs.clone(), folder_art, listings });
    }
    (lotes, all_dirs_ok)
}

// Mantém no JoinSet apenas as tarefas em execução ou prontas para coleta.
async fn aguardar_tarefa(tasks: &mut tokio::task::JoinSet<bool>) -> bool {
    match tasks.join_next().await {
        Some(Ok(completa)) => completa,
        Some(Err(erro)) => {
            warn!("{}", tf!("Falha na tarefa do scanner: {erro}", "Scanner task failed: {erro}"));
            false
        }
        None => true,
    }
}

async fn aguardar_vaga(tasks: &mut tokio::task::JoinSet<bool>, limite: usize) -> bool {
    let mut completa = true;
    while tasks.len() >= limite {
        completa &= aguardar_tarefa(tasks).await;
    }
    completa
}

async fn indexar_lote(pool: &DbPool, lote: Lote, recursos: &Recursos) -> bool {
    // ffprobe domina o custo: processa vários arquivos ao mesmo tempo (limitado).
    let refs = Arc::new(lote.refs);
    let limite = scan_concurrency();
    let folder_art = Arc::new(lote.folder_art);
    let listings = Arc::new(lote.listings);
    let mut tasks = tokio::task::JoinSet::new();
    let mut completa = true;
    for (path, parsed) in lote.arquivos {
        completa &= aguardar_vaga(&mut tasks, limite).await;
        recursos.esperar_ocioso().await;
        let (pool, refs) = (pool.clone(), refs.clone());
        let folder_art = folder_art.clone();
        let listings = listings.clone();
        tasks.spawn(async move {
            match process_media_file(&pool, &path, &parsed, &refs, &folder_art, &listings).await {
                Ok(()) => true,
                Err(err) => {
                    error!("{}", tf!(
                        "Erro ao processar {}: {}",
                        "Error processing {}: {}",
                        path.display(),
                        err,
                    ));
                    false
                }
            }
        });
    }
    while !tasks.is_empty() {
        completa &= aguardar_tarefa(&mut tasks).await;
    }
    completa
}

/// Varre as pastas de todas as bibliotecas e devolve quantos arquivos de vídeo foram vistos.
pub async fn run_scan(pool: &DbPool, libraries: &[Library]) -> usize {
    run_scan_com_recursos(pool, libraries, &Recursos::new(false)).await
}

pub async fn run_scan_com_recursos(pool: &DbPool, libraries: &[Library], recursos: &Recursos) -> usize {
    executar_scan(pool, libraries, recursos, exigir_marcador()).await.arquivos
}

pub(crate) async fn executar_scan(
    pool: &DbPool, libraries: &[Library], recursos: &Recursos, exigir_marcador: bool,
) -> ResultadoScan {
    recursos.esperar_ocioso().await;
    info!("{}", t!(
        "Iniciando varredura das pastas de mídia...",
        "Starting the media folder scan...",
    ));
    let raizes = libraries::scan_roots(libraries);
    let mut estado = RaizesScan { exigir_marcador, indisponiveis: HashSet::new() };
    let (mut lotes, mut all_dirs_ok) = coletar_lotes(&raizes, recursos, &mut estado).await;
    let mut vistos = HashMap::new();
    for lote in &mut lotes {
        // Raízes mais profundas vêm primeiro e conservam a biblioteca mais específica.
        lote.arquivos.retain(|(path, parsed)| {
            let caminho = path.to_string_lossy().into_owned();
            if let std::collections::hash_map::Entry::Vacant(entrada) = vistos.entry(caminho) {
                entrada.insert(libraries::pick_library(
                    &lote.refs, matches!(parsed.kind, Kind::Episode { .. }),
                ));
                return true;
            }
            false
        });
    }

    recursos.esperar_ocioso().await;
    let verificacao = match identidade::preparar(pool, vistos.keys().cloned().collect()).await {
        Ok(resultado) => resultado,
        Err(erro) => {
            error!("{}", tf!(
                "Falha ao verificar identidades de mídia: {erro}",
                "Failed to check media identities: {erro}",
            ));
            return ResultadoScan {
                arquivos: vistos.len(),
                completo: false,
                raizes_indisponiveis: estado.indisponiveis.len(),
            };
        }
    };
    all_dirs_ok &= verificacao.completa;
    all_dirs_ok &= estado.revalidar(&raizes).await;
    if all_dirs_ok
        && let Err(erro) = verificacao.mover(pool, &vistos).await {
            error!("{}", tf!(
                "Falha ao reassociar arquivos movidos: {erro}",
                "Failed to reassociate moved files: {erro}",
            ));
            all_dirs_ok = false;
        }
    for lote in lotes {
        if estado.verificar(&lote.raiz).await {
            all_dirs_ok &= indexar_lote(pool, lote, recursos).await;
        } else {
            all_dirs_ok = false;
        }
    }
    if let Err(erro) = verificacao.salvar(pool).await {
        error!("{}", tf!(
            "Falha ao salvar assinaturas de mídia: {erro}",
            "Failed to save media fingerprints: {erro}",
        ));
        all_dirs_ok = false;
    }

    // Revalida também depois da indexação: o disco pode ter sido desmontado durante o scan.
    all_dirs_ok &= estado.revalidar(&raizes).await;
    // Só remove órfãos se todas as pastas e tarefas terminaram sem erros.
    if all_dirs_ok
        && let Err(e) = remove_missing(pool, &vistos).await {
            error!("{}", tf!(
                "Erro ao remover itens ausentes: {}",
                "Error removing missing items: {}",
                e,
            ));
            all_dirs_ok = false;
        }

    if all_dirs_ok {
        info!("{}", tf!(
            "Varredura de mídia concluída ({} arquivos).",
            "Media scan finished ({} files).",
            vistos.len(),
        ));
    } else {
        warn!("{}", tf!(
            "Varredura incompleta ({} arquivos vistos). Limpeza automática não confirmada.",
            "Incomplete scan ({} files seen). Automatic cleanup not confirmed.",
            vistos.len(),
        ));
    }
    ResultadoScan {
        arquivos: vistos.len(),
        completo: all_dirs_ok,
        raizes_indisponiveis: estado.indisponiveis.len(),
    }
}

/// Calcula em segundo plano os hashes de conteúdo que a varredura adiou (veja `identidade::verificar`).
pub async fn completar_hashes(pool: &DbPool) {
    completar_hashes_com_recursos(pool, &Recursos::new(false)).await;
}

pub async fn completar_hashes_com_recursos(pool: &DbPool, recursos: &Recursos) {
    identidade::completar_pendentes(pool, recursos).await;
}

async fn remove_missing(
    pool: &DbPool,
    vistos: &HashMap<String, Option<String>>,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let rows: Vec<(String, String)> = sqlx::query_as("SELECT id, path FROM items")
        .fetch_all(pool)
        .await?;

    let ausentes: Vec<_> = rows.into_iter().filter(|(_, path)| !vistos.contains_key(path)).collect();
    if ausentes.is_empty() {
        return Ok(());
    }
    let mut tx = pool.begin().await?;
    for (id, path) in &ausentes {
        let removido = sqlx::query("DELETE FROM items WHERE id = ? AND path = ?")
            .bind(id).bind(path).execute(&mut *tx).await?;
        if removido.rows_affected() != 0 {
            sqlx::query("DELETE FROM playback_state WHERE item_id = ?")
                .bind(id).execute(&mut *tx).await?;
        }
    }
    tx.commit().await?;
    for (_, path) in ausentes {
        info!("{}", tf!("Removido (arquivo ausente): {path}", "Removed (missing file): {path}"));
    }
    Ok(())
}

async fn process_media_file(
    pool: &DbPool,
    path: &Path,
    parsed: &Parsed,
    libs: &[LibRef],
    folder_art: &FolderArt,
    listings: &DirListings,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let path_str = path.to_string_lossy().to_string();
    let library_id = libraries::pick_library(libs, matches!(parsed.kind, Kind::Episode { .. }));
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("mkv")
        .to_lowercase();

    let metadata = tokio::fs::metadata(path).await?;
    let size_bytes = metadata.len() as i64;
    let modified_at = metadata
        .modified()
        .ok()
        .and_then(|m| m.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs() as i64);

    let mut assets = find_local_assets(path, listings);
    if let Kind::Episode { series, season, .. } = &parsed.kind
        && let Some((show_dir, season_dir)) = parser::artwork_dirs(path, series, *season) {
            assets.series_poster = folder_image(folder_art, show_dir, SERIES_POSTERS);
            assets.series_backdrop = folder_image(folder_art, show_dir, FOLDER_BACKDROPS);
            assets.season_poster = season_dir.and_then(|dir| folder_image(folder_art, dir, SEASON_POSTERS));
        }

    let existing: Option<(String, i64, i64, bool)> =
        sqlx::query_as("SELECT id, size_bytes, modified_at, probed FROM items WHERE path = ?")
            .bind(&path_str)
            .fetch_optional(pool)
            .await?;

    // Atualiza arquivos auxiliares mesmo quando o vídeo já foi inspecionado e não mudou.
    if let Some((_, old_size, old_mtime, probed)) = &existing
        && *old_size == size_bytes && *old_mtime == modified_at && *probed {
            update_parsed(pool, &path_str, parsed, &assets, library_id.as_deref()).await?;
            return Ok(());
        }

    let item_id = if let Some((id, ..)) = existing {
        id
    } else {
        let inicial = item_id_for_path(&path_str);
        let ocupado: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM items WHERE id = ?1)")
            .bind(&inicial)
            .fetch_one(pool)
            .await?;
        if ocupado { Uuid::new_v4().simple().to_string() } else { inicial }
    };

    // Sem ffprobe não inventamos codecs: ficam NULL e `probed = 0` (nova tentativa no próximo scan).
    let probed_meta = probe_file(path).await;
    let probed = probed_meta.is_some();
    let media_meta = probed_meta.unwrap_or(MediaMetadata {
        duration_ticks: 0,
        width: None,
        height: None,
        video_codec: None,
        audio_codec: None,
        streams: Vec::new(),
        chapters: Vec::new(),
    });
    // `[]` quando o arquivo foi inspecionado e não tem capítulos; NULL (nunca inspecionado) só quando o ffprobe falhou.
    let chapters_json = probed.then(|| serde_json::to_string(&media_meta.chapters).ok()).flatten();
    let streams_json = if media_meta.streams.is_empty() {
        None
    } else {
        serde_json::to_string(&media_meta.streams).ok()
    };

    sqlx::query(
        r"
        INSERT INTO items (id, name, path, media_type, container, duration_ticks, size_bytes,
                           width, height, video_codec, audio_codec, modified_at, probed, streams_json, chapters_json)
        VALUES (?, ?, ?, 'Movie', ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
        ON CONFLICT(path) DO UPDATE SET
            container = excluded.container,
            size_bytes = excluded.size_bytes,
            duration_ticks = excluded.duration_ticks,
            width = excluded.width,
            height = excluded.height,
            video_codec = excluded.video_codec,
            audio_codec = excluded.audio_codec,
            modified_at = excluded.modified_at,
            probed = excluded.probed,
            streams_json = excluded.streams_json,
            chapters_json = excluded.chapters_json,
            trickplay_json = CASE
                WHEN items.size_bytes = excluded.size_bytes AND items.duration_ticks = excluded.duration_ticks
                THEN items.trickplay_json ELSE NULL END
        ",
    )
    .bind(&item_id)
    .bind(&parsed.title)
    .bind(&path_str)
    .bind(&ext)
    .bind(media_meta.duration_ticks)
    .bind(size_bytes)
    .bind(media_meta.width)
    .bind(media_meta.height)
    .bind(media_meta.video_codec)
    .bind(media_meta.audio_codec)
    .bind(modified_at)
    .bind(probed)
    .bind(streams_json)
    .bind(chapters_json)
    .execute(pool)
    .await?;

    update_parsed(pool, &path_str, parsed, &assets, library_id.as_deref()).await?;

    info!("{}", tf!("Indexado: {} [{}]", "Indexed: {} [{}]", parsed.title, item_id));
    Ok(())
}

/// Campos derivados do nome do arquivo e dos arquivos auxiliares (recalculados a cada scan).
async fn update_parsed(
    pool: &DbPool,
    path: &str,
    parsed: &Parsed,
    assets: &LocalAssets,
    library_id: Option<&str>,
) -> Result<(), sqlx::Error> {
    let (kind, series, season, episode) = match &parsed.kind {
        Kind::Movie => ("Movie", None, None, None),
        Kind::Episode { series, season, episode } => {
            ("Episode", Some(series.as_str()), Some(*season), Some(*episode))
        }
    };
    let series_id = series.map(|s| series_id_for(s, parsed.year));
    let season_id = series.zip(season).map(|(s, n)| season_id_for(s, parsed.year, n));
    if let (Some(name), Some(year)) = (series, parsed.year) {
        migrate_legacy_series(pool, name, year, season).await?;
    }
    sqlx::query(
        r"
        UPDATE items SET
            name = ?, media_type = ?, production_year = COALESCE(?, production_year),
            series_name = ?, season_number = ?, episode_number = ?,
            series_id = ?, season_id = ?,
            poster_path = ?, backdrop_path = ?,
            subtitle_path = COALESCE(
                ?, (SELECT arquivo FROM legendas_ptbr WHERE item_id = items.id)
            ),
            library_id = ?,
            series_poster_path = ?, series_backdrop_path = ?, season_poster_path = ?
        WHERE path = ?
        ",
    )
    .bind(&parsed.title)
    .bind(kind)
    .bind(parsed.year)
    .bind(series)
    .bind(season)
    .bind(episode)
    .bind(series_id)
    .bind(season_id)
    .bind(&assets.poster)
    .bind(&assets.backdrop)
    .bind(&assets.subtitle)
    .bind(library_id)
    .bind(&assets.series_poster)
    .bind(&assets.series_backdrop)
    .bind(&assets.season_poster)
    .bind(path)
    .execute(pool)
    .await?;
    Ok(())
}

const FFPROBE_TIMEOUT: Duration = Duration::from_secs(60);

async fn executar_probe(mut comando: Command, limite: Duration) -> std::io::Result<std::process::Output> {
    tokio::time::timeout(limite, comando.kill_on_drop(true).output())
        .await
        .map_err(|_| std::io::Error::from(std::io::ErrorKind::TimedOut))?
}

async fn probe_file(path: &Path) -> Option<MediaMetadata> {
    let mut comando = Command::new(crate::transcode::ffprobe_path());
    comando.args(["-v", "quiet", "-print_format", "json", "-show_format", "-show_streams", "-show_chapters"])
        .arg(path);
    let output = match executar_probe(comando, FFPROBE_TIMEOUT).await {
        Ok(output) => output,
        Err(erro) => {
            if erro.kind() == std::io::ErrorKind::TimedOut {
                warn!("{}", tf!(
                    "Tempo limite do ffprobe excedido para {}. Nova tentativa no próximo scan.",
                    "ffprobe timed out for {}. Will retry on the next scan.",
                    path.display(),
                ));
            }
            return None;
        }
    };

    if !output.status.success() {
        return None;
    }

    parse_ffprobe(&output.stdout)
}

/// Bits por componente: o ffprobe informa em `bits_per_raw_sample` ou só no formato de pixel.
fn bit_depth(stream: &serde_json::Value) -> Option<i32> {
    if let Some(bits) = stream["bits_per_raw_sample"].as_str().and_then(|v| v.parse().ok()) {
        return Some(bits);
    }
    let pix = stream["pix_fmt"].as_str()?;
    Some(if pix.contains("p10") {
        10
    } else if pix.contains("p12") {
        12
    } else {
        8
    })
}

fn parse_ffprobe(stdout: &[u8]) -> Option<MediaMetadata> {
    let json: serde_json::Value = serde_json::from_slice(stdout).ok()?;

    let duration_secs = json
        .get("format")
        .and_then(|f| f.get("duration"))
        .and_then(|d| d.as_str())
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(0.0);

    // Jellyfin: 1 segundo = 10.000.000 ticks
    let duration_ticks = (duration_secs * 10_000_000.0) as i64;

    let mut video_codec = None;
    let mut audio_codec = None;
    let mut width = None;
    let mut height = None;
    let mut streams = Vec::new();

    if let Some(list) = json.get("streams").and_then(|s| s.as_array()) {
        for (pos, stream) in list.iter().enumerate() {
            let codec_type = stream.get("codec_type").and_then(|t| t.as_str()).unwrap_or("");
            let kind = match codec_type {
                "video" => "Video",
                "audio" => "Audio",
                "subtitle" => "Subtitle",
                _ => continue, // attachments/data não são expostos
            };
            // Capas embutidas (mjpeg/png) aparecem como "video" com disposition attached_pic.
            let is_pic = stream
                .pointer("/disposition/attached_pic")
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(0)
                == 1;
            if kind == "Video" && is_pic {
                continue;
            }

            let codec = stream
                .get("codec_name")
                .and_then(|c| c.as_str())
                .unwrap_or("unknown")
                .to_string();
            let index = stream
                .get("index")
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(pos as i64) as i32;
            let w = stream.get("width").and_then(serde_json::Value::as_i64).map(|v| v as i32);
            let h = stream.get("height").and_then(serde_json::Value::as_i64).map(|v| v as i32);
            let channels = stream.get("channels").and_then(serde_json::Value::as_i64).map(|v| v as i32);
            let sample_rate = stream
                .get("sample_rate")
                .and_then(|v| v.as_str())
                .and_then(|v| v.parse::<i32>().ok());
            let language = stream
                .pointer("/tags/language")
                .and_then(|v| v.as_str())
                .map(String::from);
            let title = stream.pointer("/tags/title").and_then(|v| v.as_str());
            let is_forced = stream
                .pointer("/disposition/forced")
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(0)
                == 1;
            let is_default = stream
                .pointer("/disposition/default")
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(0)
                == 1;

            if kind == "Video" && video_codec.is_none() {
                video_codec = Some(codec.clone());
                width = w;
                height = h;
            } else if kind == "Audio" && audio_codec.is_none() {
                audio_codec = Some(codec.clone());
            }

            let display_title = Some(match (title, &language) {
                (Some(t), _) => t.to_string(),
                (None, Some(l)) => format!("{l} ({codec})"),
                (None, None) => codec.clone(),
            });

            streams.push(MediaStream {
                width: w,
                height: h,
                channels,
                sample_rate,
                profile: stream.get("profile").and_then(|v| v.as_str()).map(String::from),
                level: stream
                    .get("level")
                    .and_then(serde_json::Value::as_i64)
                    .filter(|l| *l > 0)
                    .map(|l| l as i32),
                bit_depth: (kind == "Video").then(|| bit_depth(stream)).flatten(),
                color_transfer: stream.get("color_transfer").and_then(|v| v.as_str()).map(String::from),
                color_primaries: stream.get("color_primaries").and_then(|v| v.as_str()).map(String::from),
                color_space: stream.get("color_space").and_then(|v| v.as_str()).map(String::from),
                display_title,
                language,
                is_default,
                title: title.map(String::from),
                is_forced,
                ..MediaStream::basic(&codec, kind, index)
            });
        }
    }

    Some(MediaMetadata {
        duration_ticks,
        width,
        height,
        video_codec,
        audio_codec,
        streams,
        chapters: crate::capitulos::ler(&json),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn quantidade_de_tarefas_do_scanner_e_limitada() {
        let mut tasks = tokio::task::JoinSet::new();
        let concluidas = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let limite = 3;
        for _ in 0..100 {
            assert!(aguardar_vaga(&mut tasks, limite).await);
            let concluidas = concluidas.clone();
            tasks.spawn(async move {
                tokio::task::yield_now().await;
                concluidas.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                true
            });
            assert!(tasks.len() <= limite);
        }
        while !tasks.is_empty() {
            assert!(aguardar_tarefa(&mut tasks).await);
        }
        assert_eq!(concluidas.load(std::sync::atomic::Ordering::Relaxed), 100);
    }

    #[tokio::test]
    async fn marcador_ausente_preserva_catalogo_e_historico_ate_reconectar() {
        let pool = crate::db::init_db("sqlite::memory:").await.unwrap();
        let dir = std::env::temp_dir().join(format!("rf_marker_{}", Uuid::new_v4()));
        let raiz = dir.join("midia");
        let desconectado = dir.join("desconectado");
        std::fs::create_dir_all(&raiz).unwrap();
        let marcador = raiz.join(MARCADOR_RAIZ);
        let video = raiz.join("Filme.mp4");
        std::fs::write(&marcador, b"").unwrap();
        std::fs::write(&video, b"video").unwrap();
        let libs = [Library {
            id: "filmes".into(),
            name: "Filmes".into(),
            collection_type: "movies".into(),
            paths: vec![raiz.to_string_lossy().into_owned()],
        }];
        let recursos = Recursos::new(false);
        let scan = executar_scan(&pool, &libs, &recursos, true).await;
        assert!(scan.completo);
        assert_eq!(scan.arquivos, 1);
        let id = item_id_for_path(&video.to_string_lossy());
        sqlx::query(
            "INSERT INTO playback_state (user_id, item_id, position_ticks, is_favorite) \
             VALUES ('u1', ?, 123, 1)",
        ).bind(&id).execute(&pool).await.unwrap();

        // A montagem some mas a pasta vazia continua existindo.
        std::fs::rename(&raiz, &desconectado).unwrap();
        std::fs::create_dir(&raiz).unwrap();
        let scan = executar_scan(&pool, &libs, &recursos, true).await;
        assert!(!scan.completo);
        assert_eq!(scan.arquivos, 0);
        assert_eq!(scan.raizes_indisponiveis, 1);
        let historico: (i64, bool) = sqlx::query_as(
            "SELECT position_ticks, is_favorite FROM playback_state WHERE item_id = ?",
        ).bind(&id).fetch_one(&pool).await.unwrap();
        assert_eq!(historico, (123, true));
        let total: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM items")
            .fetch_one(&pool).await.unwrap();
        assert_eq!(total, 1);

        std::fs::remove_dir(&raiz).unwrap();
        std::fs::rename(&desconectado, &raiz).unwrap();
        let scan = executar_scan(&pool, &libs, &recursos, true).await;
        assert!(scan.completo);
        assert_eq!(scan.raizes_indisponiveis, 0);
        let mesmo_id: String = sqlx::query_scalar("SELECT id FROM items")
            .fetch_one(&pool).await.unwrap();
        assert_eq!(mesmo_id, id);
        let historico: (i64, bool) = sqlx::query_as(
            "SELECT position_ticks, is_favorite FROM playback_state WHERE item_id = ?",
        ).bind(&id).fetch_one(&pool).await.unwrap();
        assert_eq!(historico, (123, true));

        // Uma remoção real, com o disco identificado, continua válida.
        std::fs::remove_file(&video).unwrap();
        assert!(executar_scan(&pool, &libs, &recursos, true).await.completo);
        let total: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM items")
            .fetch_one(&pool).await.unwrap();
        assert_eq!(total, 0);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn raiz_aninhada_sem_marcador_nao_e_varrida_pela_raiz_pai() {
        let dir = std::env::temp_dir().join(format!("rf_nested_{}", Uuid::new_v4()));
        let filha = dir.join("rede");
        std::fs::create_dir_all(&filha).unwrap();
        std::fs::write(dir.join(MARCADOR_RAIZ), b"").unwrap();
        std::fs::write(dir.join("Local.mp4"), b"1").unwrap();
        std::fs::write(filha.join("Remoto.mp4"), b"2").unwrap();
        let raizes = [(filha.clone(), Vec::new()), (dir.clone(), Vec::new())];
        let mut estado = RaizesScan { exigir_marcador: true, indisponiveis: HashSet::new() };
        let (lotes, completo) = coletar_lotes(&raizes, &Recursos::new(false), &mut estado).await;
        assert!(!completo);
        assert_eq!(estado.indisponiveis.len(), 1);
        assert_eq!(lotes.len(), 1);
        assert_eq!(lotes[0].arquivos.len(), 1);
        assert_eq!(lotes[0].arquivos[0].0, dir.join("Local.mp4"));
        let mut sem_protecao = RaizesScan { exigir_marcador: false, indisponiveis: HashSet::new() };
        assert!(sem_protecao.revalidar(&raizes).await);
        std::fs::write(filha.join(MARCADOR_RAIZ), b"").unwrap();
        let mut estado = RaizesScan { exigir_marcador: true, indisponiveis: HashSet::new() };
        assert!(estado.revalidar(&raizes).await);
        std::fs::remove_file(filha.join(MARCADOR_RAIZ)).unwrap();
        assert!(!estado.revalidar(&raizes).await);
        assert_eq!(estado.indisponiveis.len(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn erro_na_indexacao_e_propagado_ao_resultado_do_lote() {
        let pool = crate::db::init_db("sqlite::memory:").await.unwrap();
        let raiz = std::env::temp_dir().join(format!("rf_missing_{}", Uuid::new_v4()));
        let ausente = raiz.join("Sumiu.mp4");
        let lote = Lote {
            raiz,
            arquivos: vec![(ausente.clone(), parser::parse_path(&ausente))],
            refs: Vec::new(),
            folder_art: FolderArt::new(),
            listings: DirListings::new(),
        };
        assert!(!indexar_lote(&pool, lote, &Recursos::new(false)).await);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn probe_interrompe_processo_lento_e_aceita_processo_rapido() {
        let mut lento = Command::new("sh");
        lento.args(["-c", "exec sleep 5"]);
        let erro = executar_probe(lento, Duration::from_millis(50)).await.unwrap_err();
        assert_eq!(erro.kind(), std::io::ErrorKind::TimedOut);

        let mut rapido = Command::new("sh");
        rapido.args(["-c", "printf ok"]);
        let saida = executar_probe(rapido, Duration::from_secs(5)).await.unwrap();
        assert!(saida.status.success());
        assert_eq!(saida.stdout, b"ok");
    }


    #[test]
    fn completa_ano_so_na_mesma_pasta_e_sem_conflito() {
        let caminhos = [
            "/media/a/Ghosts/Season 1/Ghosts (2019) S01E01.mkv",
            "/media/a/Ghosts/Season 2/Ghosts S02E01.mkv",
            "/media/b/Ghosts/Season 1/Ghosts (2021) S01E01.mkv",
            "/media/b/Ghosts/Season 1/Ghosts S01E02.mkv",
            "/media/c/Ghosts/Ghosts (2019) S01E01.mkv",
            "/media/c/Ghosts/Ghosts (2021) S01E02.mkv",
            "/media/c/Ghosts/Ghosts S01E03.mkv",
            "/media/d/Ghosts/Ghosts S01E01.mkv",
        ];
        let mut itens: Vec<_> = caminhos.iter().map(|caminho| {
            let path = PathBuf::from(caminho);
            let parsed = parser::parse_path(&path);
            (path, parsed)
        }).collect();
        completar_anos(&mut itens);
        let anos: Vec<_> = itens.into_iter().map(|(_, item)| item.year).collect();
        assert_eq!(anos, [Some(2019), Some(2019), Some(2021), Some(2021),
            Some(2019), Some(2021), None, None]);
    }

    #[test]
    fn finds_local_images() {
        let dir = std::env::temp_dir().join(format!("rf_img_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let touch = |n: &str| std::fs::write(dir.join(n), b"x").unwrap();
        touch("Filme.mkv");
        touch("Poster.JPG");
        touch("fanart.png");
        let r = find_local_assets(&dir.join("Filme.mkv"), &DirListings::new());
        assert!(r.poster.unwrap().to_lowercase().ends_with("poster.jpg"));
        assert!(r.backdrop.unwrap().ends_with("fanart.png"));

        // Com dois vídeos, imagens de pasta não são herdadas; imagens por nome sim.
        touch("Outro.mkv");
        touch("Filme-poster.jpg");
        let r = find_local_assets(&dir.join("Filme.mkv"), &DirListings::new());
        assert!(r.poster.unwrap().ends_with("Filme-poster.jpg"));
        assert_eq!(r.backdrop, None);
        assert_eq!(find_local_assets(&dir.join("Outro.mkv"), &DirListings::new()), LocalAssets::default());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn a_migracao_de_ids_antigos_leva_o_favorito_da_serie_e_da_temporada() {
        let pool = crate::db::init_db("sqlite::memory:").await.unwrap();
        let nome = "Serie Migrada A";
        let (antiga, nova) = (series_id_for(nome, None), series_id_for(nome, Some(2019)));
        let (t_antiga, t_nova) = (season_id_for(nome, None, 1), season_id_for(nome, Some(2019), 1));
        for id in [&antiga, &t_antiga] {
            sqlx::query("INSERT INTO playback_state (user_id, item_id, is_favorite) VALUES ('u1', ?, 1)")
                .bind(id)
                .execute(&pool)
                .await
                .unwrap();
        }
        migrate_legacy_series(&pool, nome, 2019, Some(1)).await.unwrap();
        let favorito = |id: String| {
            let pool = pool.clone();
            async move {
                sqlx::query_scalar::<_, bool>("SELECT is_favorite FROM playback_state WHERE user_id = 'u1' AND item_id = ?")
                    .bind(id)
                    .fetch_optional(&pool)
                    .await
                    .unwrap()
            }
        };
        assert_eq!(favorito(nova.clone()).await, Some(true), "a série com ano herda o favorito");
        assert_eq!(favorito(t_nova).await, Some(true), "a temporada também");
        assert_eq!(favorito(antiga).await, Some(true), "a marcação antiga não é apagada");
        // Repetir (outro episódio, outra varredura) não faz nada nem falha.
        migrate_legacy_series(&pool, nome, 2019, Some(1)).await.unwrap();
        assert_eq!(favorito(nova).await, Some(true));
    }

    #[tokio::test]
    async fn favorito_de_nome_com_series_de_outro_ano_nao_e_copiado() {
        let pool = crate::db::init_db("sqlite::memory:").await.unwrap();
        let nome = "Serie Migrada B";
        let antiga = series_id_for(nome, None);
        sqlx::query("INSERT INTO playback_state (user_id, item_id, is_favorite) VALUES ('u1', ?, 1)")
            .bind(&antiga)
            .execute(&pool)
            .await
            .unwrap();
        // Já existe outra série com o mesmo nome e ano diferente: não dá para saber para qual era o favorito.
        sqlx::query("INSERT INTO items (id, name, path, media_type, series_name, production_year) VALUES ('e1', 'E1', '/x/e1.mkv', 'Episode', ?, 2021)")
            .bind(nome)
            .execute(&pool)
            .await
            .unwrap();
        migrate_legacy_series(&pool, nome, 2019, None).await.unwrap();
        let copias: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM playback_state WHERE item_id = ?")
            .bind(series_id_for(nome, Some(2019)))
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(copias, 0, "em caso ambíguo a marcação fica só no ID antigo");
    }

    #[tokio::test]
    async fn incremental_scan_refreshes_same_name_subtitles() {
        let pool = crate::db::init_db("sqlite::memory:").await.unwrap();
        let dir = std::env::temp_dir().join(format!("rf_sub_{}", Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        let video = dir.join("Filme.mkv");
        let subtitle = dir.join("Filme.SRT");
        std::fs::write(&video, b"x").unwrap();
        std::fs::write(dir.join("Outro.srt"), b"x").unwrap();
        let path = video.to_str().unwrap();
        let modified_at = std::fs::metadata(&video)
            .unwrap()
            .modified()
            .unwrap()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64;
        sqlx::query("INSERT INTO items (id, name, path, media_type, size_bytes, modified_at, probed) VALUES ('old', 'Filme', ?, 'Movie', 1, ?, 1)")
            .bind(path)
            .bind(modified_at)
            .execute(&pool)
            .await
            .unwrap();
        let read_subtitle = || {
            sqlx::query_scalar::<_, Option<String>>("SELECT subtitle_path FROM items WHERE id = 'old'")
                .fetch_one(&pool)
        };

        process_media_file(&pool, &video, &parser::parse_path(&video), &[], &FolderArt::new(), &DirListings::new()).await.unwrap();
        assert_eq!(read_subtitle().await.unwrap(), None);

        std::fs::write(&subtitle, b"x").unwrap();
        process_media_file(&pool, &video, &parser::parse_path(&video), &[], &FolderArt::new(), &DirListings::new()).await.unwrap();
        assert_eq!(read_subtitle().await.unwrap().as_deref(), subtitle.to_str());

        std::fs::remove_file(&subtitle).unwrap();
        process_media_file(&pool, &video, &parser::parse_path(&video), &[], &FolderArt::new(), &DirListings::new()).await.unwrap();
        assert_eq!(read_subtitle().await.unwrap(), None);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn legenda_ptbr_tem_preferencia_e_a_do_cache_sobrevive_ao_scan() {
        let pool = crate::db::init_db("sqlite::memory:").await.unwrap();
        let dir = std::env::temp_dir().join(format!("rf_sub_ptbr_{}", Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        let video = dir.join("Filme.mkv");
        std::fs::write(&video, b"x").unwrap();
        let modified_at = std::fs::metadata(&video).unwrap().modified().unwrap()
            .duration_since(UNIX_EPOCH).unwrap().as_secs() as i64;
        sqlx::query(
            "INSERT INTO items (id, name, path, media_type, size_bytes, modified_at, probed)
             VALUES ('f', 'Filme', ?, 'Movie', 1, ?, 1)",
        )
            .bind(video.to_str().unwrap())
            .bind(modified_at)
            .execute(&pool)
            .await
            .unwrap();
        let ler = || {
            sqlx::query_scalar::<_, Option<String>>(
                "SELECT subtitle_path FROM items WHERE id = 'f'",
            )
            .fetch_one(&pool)
        };
        let (analisado, arte, listas) =
            (parser::parse_path(&video), FolderArt::new(), DirListings::new());
        let escanear = || process_media_file(&pool, &video, &analisado, &[], &arte, &listas);

        // Uma cópia baixada para o cache (pasta só de leitura) continua ligada ao item depois do
        // scan.
        sqlx::query(
            "INSERT INTO legendas_ptbr (item_id, situacao, consultado_em, arquivo)
             VALUES ('f', 'baixada', 0, '/cache/f.pt-BR.srt')",
        )
            .execute(&pool)
            .await
            .unwrap();
        escanear().await.unwrap();
        assert_eq!(ler().await.unwrap().as_deref(), Some("/cache/f.pt-BR.srt"));

        // Ao lado do vídeo, `Filme.pt-BR.srt` vence `Filme.srt` e a cópia do cache.
        std::fs::write(dir.join("Filme.srt"), b"x").unwrap();
        escanear().await.unwrap();
        assert_eq!(ler().await.unwrap().as_deref(), dir.join("Filme.srt").to_str());
        let ptbr = dir.join("Filme.pt-BR.srt");
        std::fs::write(&ptbr, b"x").unwrap();
        escanear().await.unwrap();
        assert_eq!(ler().await.unwrap().as_deref(), ptbr.to_str());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn sufixos_de_legenda_em_portugues() {
        assert_eq!(prioridade_da_legenda("Filme", "Filme"), Some(1));
        for sufixo in ["pt-BR", "pt-br", "PT", "por", "pob", "ptbr", "pt_BR"] {
            let nome = format!("Filme.{sufixo}");
            assert_eq!(prioridade_da_legenda("Filme", &nome), Some(0), "{sufixo}");
        }
        assert_eq!(prioridade_da_legenda("Filme", "Filme.en"), None);
        assert_eq!(prioridade_da_legenda("Filme", "Filme 2.pt-BR"), None);
        assert_eq!(prioridade_da_legenda("Filme", "Outro"), None);
        assert_eq!(idioma_da_legenda("/m/Filme.pt-BR.srt"), Some("por"));
        assert_eq!(idioma_da_legenda("/m/Filme (2010).srt"), None);
        assert_eq!(idioma_da_legenda("/m/Filme.2010.srt"), None);
    }

    #[test]
    fn series_ids_ignore_case_and_spacing() {
        assert_eq!(series_id_for("Dark", None), series_id_for("  dark ", None));
        assert_ne!(series_id_for("Dark", None), series_id_for("Lost", None));
        assert_ne!(season_id_for("Dark", None, 1), season_id_for("Dark", None, 2));
        assert_ne!(series_id_for("Dark", None), season_id_for("Dark", None, 1));
        // Mesmo nome, anos diferentes = séries diferentes (e temporadas diferentes).
        assert_ne!(series_id_for("Ghosts", Some(2019)), series_id_for("Ghosts", Some(2021)));
        assert_ne!(series_id_for("Ghosts", Some(2019)), series_id_for("Ghosts", None));
        assert_ne!(season_id_for("Ghosts", Some(2019), 1), season_id_for("Ghosts", Some(2021), 1));
    }

    #[test]
    fn ids_are_deterministic_and_32_hex() {
        let a = item_id_for_path("/media/a.mkv");
        assert_eq!(a, item_id_for_path("/media/a.mkv"));
        assert_ne!(a, item_id_for_path("/media/b.mkv"));
        assert_eq!(a.len(), 32);
    }

    #[test]
    fn parses_ffprobe_json() {
        let json = br#"{"format":{"duration":"10.5"},"streams":[
            {"codec_type":"video","codec_name":"hevc","width":1920,"height":1080},
            {"codec_type":"audio","codec_name":"dts"}]}"#;
        let m = parse_ffprobe(json).unwrap();
        assert_eq!(m.duration_ticks, 105_000_000);
        assert_eq!(m.video_codec.as_deref(), Some("hevc"));
        assert_eq!(m.audio_codec.as_deref(), Some("dts"));
        assert_eq!(m.height, Some(1080));
        assert_eq!(m.streams.len(), 2);
    }

    #[test]
    fn parses_tracks_languages_and_skips_cover_art() {
        let json = br#"{"format":{"duration":"1"},"streams":[
            {"index":0,"codec_type":"video","codec_name":"h264","width":1280,"height":720},
            {"index":1,"codec_type":"audio","codec_name":"aac","channels":6,"sample_rate":"48000",
             "tags":{"language":"por"},"disposition":{"default":1}},
            {"index":2,"codec_type":"audio","codec_name":"ac3","tags":{"language":"eng"}},
            {"index":3,"codec_type":"subtitle","codec_name":"ass","tags":{"language":"eng","title":"Full"}},
            {"index":4,"codec_type":"video","codec_name":"mjpeg","disposition":{"attached_pic":1}},
            {"index":5,"codec_type":"attachment","codec_name":"ttf"}]}"#;
        let m = parse_ffprobe(json).unwrap();
        assert_eq!(m.streams.len(), 4);
        assert_eq!(m.streams[1].channels, Some(6));
        assert_eq!(m.streams[1].language.as_deref(), Some("por"));
        assert!(m.streams[1].is_default);
        assert_eq!(m.streams[3].r#type, "Subtitle");
        assert_eq!(m.streams[3].display_title.as_deref(), Some("Full"));
    }

    #[test]
    fn ffprobe_com_capitulos_devolve_nome_e_inicio() {
        let saida = br#"{"format":{"duration":"1400.0"},"streams":[],"chapters":[
            {"id":0,"start_time":"0.000000","tags":{"title":"Abertura"}},
            {"id":1,"start_time":"90.000000","tags":{"title":"Cena 1"}}]}"#;
        let meta = parse_ffprobe(saida).unwrap();
        assert_eq!(meta.duration_ticks, 14_000_000_000);
        assert_eq!(meta.chapters.len(), 2);
        assert_eq!((meta.chapters[0].nome.as_str(), meta.chapters[1].inicio_ticks), ("Abertura", 900_000_000));
        assert!(parse_ffprobe(br#"{"format":{"duration":"1.0"},"streams":[]}"#).unwrap().chapters.is_empty());
    }
}
