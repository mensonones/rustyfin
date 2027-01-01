//! Cota de caches que podem ser recriados sem alterar referências no banco.
use crate::{config::AppConfig, recursos::Recursos};
use std::{
    io,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime},
};
use tokio::fs;
use tracing::{info, warn};

const MIB: u64 = 1024 * 1024;
const INTERVALO: Duration = Duration::from_mins(5);
const IDADE_MINIMA: Duration = Duration::from_secs(60);
const PASTAS: [&str; 3] = ["thumbs", "resized", "subs"];

pub fn limite_recriaveis() -> u64 {
    std::env::var("RUSTYFIN_CACHE_MAX_BYTES")
        .ok().and_then(|v| v.parse().ok()).unwrap_or(512 * MIB)
}

pub fn limite_trickplay() -> u64 {
    std::env::var("RUSTYFIN_TRICKPLAY_MAX_BYTES")
        .ok().and_then(|v| v.parse().ok()).unwrap_or(512 * MIB)
}

fn hex(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn digitos(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

/// Apenas nomes gerados pelos handlers. Temporários, aliases e outros arquivos não entram.
fn gerado(pasta: &str, nome: &str) -> bool {
    let Some((base, ext)) = nome.rsplit_once('.') else { return false };
    match pasta {
        "thumbs" => ext == "jpg" && base.rsplit_once('-').is_some_and(|(id, rev)| {
            hex(id.strip_suffix("_bd").unwrap_or(id)) && digitos(rev)
        }),
        "resized" => matches!(ext, "jpg" | "webp") && base.len() == 16 && hex(base),
        "subs" => {
            let partes: Vec<_> = base.split('-').collect();
            matches!(ext, "srt" | "vtt" | "ass") && partes.len() == 4
                && hex(partes[0]) && digitos(partes[1]) && digitos(partes[2]) && hex(partes[3])
        }
        _ => false,
    }
}

struct Arquivo {
    caminho: PathBuf,
    tamanho: u64,
    modificado: SystemTime,
}

async fn pasta_regular(pasta: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(pasta).await {
        Ok(meta) => Ok(meta.is_dir() && !meta.file_type().is_symlink()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

async fn arquivos(cache: &Path) -> io::Result<Vec<Arquivo>> {
    let mut encontrados = Vec::new();
    for pasta in PASTAS {
        let caminho = cache.join(pasta);
        if !pasta_regular(&caminho).await? {
            continue;
        }
        let mut entradas = fs::read_dir(&caminho).await?;
        while let Some(entrada) = entradas.next_entry().await? {
            if !entrada.file_type().await?.is_file()
                || !gerado(pasta, &entrada.file_name().to_string_lossy()) {
                continue;
            }
            let meta = fs::symlink_metadata(entrada.path()).await?;
            if meta.is_file() {
                encontrados.push(Arquivo {
                    caminho: entrada.path(), tamanho: meta.len(), modificado: meta.modified()?,
                });
            }
        }
    }
    Ok(encontrados)
}

fn total(arquivos: &[Arquivo]) -> u64 {
    arquivos.iter().fold(0_u64, |n, a| n.saturating_add(a.tamanho))
}

pub async fn medir_recriaveis(cache: &Path) -> io::Result<u64> {
    Ok(total(&arquivos(cache).await?))
}

/// Deixa uma folga para não refazer a limpeza a cada nova imagem (90% da cota).
pub fn alvo(limite: u64) -> u64 {
    limite - limite / 10
}

async fn limpar(cache: &Path, limite: u64, recursos: &Recursos) -> io::Result<u64> {
    if limite == 0 {
        return Ok(0);
    }
    let mut arquivos = arquivos(cache).await?;
    let mut usados = total(&arquivos);
    if usados <= limite {
        return Ok(0);
    }
    arquivos.sort_unstable_by_key(|a| a.modificado);
    let mut liberados = 0_u64;
    let agora = SystemTime::now();
    for a in arquivos {
        if usados <= alvo(limite) || recursos.ocupado().await {
            break;
        }
        if agora.duration_since(a.modificado).unwrap_or_default() < IDADE_MINIMA {
            continue;
        }
        // Pode ter sido recriado desde a listagem. Não segue links nem remove temporários.
        let Ok(meta) = fs::symlink_metadata(&a.caminho).await else { continue };
        if !meta.is_file() || meta.len() != a.tamanho || meta.modified().ok() != Some(a.modificado) {
            continue;
        }
        if fs::remove_file(&a.caminho).await.is_ok() {
            usados = usados.saturating_sub(a.tamanho);
            liberados = liberados.saturating_add(a.tamanho);
        }
    }
    Ok(liberados)
}

/// Limpeza independente da varredura (funciona mesmo com o polling desligado).
pub fn iniciar(config: Arc<AppConfig>) {
    let limite = limite_recriaveis();
    if limite == 0 {
        return;
    }
    tokio::spawn(async move {
        loop {
            {
                let Some(_vaga) = config.recursos.vaga_fundo().await else { return };
                match limpar(&config.cache_dir, limite, &config.recursos).await {
                    Ok(bytes) if bytes > 0 => info!("{}", tf!(
                        "Cache recriável: {bytes} bytes liberados.",
                        "Regenerable cache: {bytes} bytes reclaimed.",
                    )),
                    Ok(_) => {}
                    Err(e) => warn!("{}", tf!(
                        "Limpeza do cache adiada: {e}",
                        "Cache cleanup postponed: {e}",
                    )),
                }
            }
            tokio::time::sleep(INTERVALO).await;
        }
    });
}

/// Mede a árvore de trickplay sem seguir links, incluindo arquivos de títulos anteriores.
pub async fn medir_trickplay(cache: &Path) -> io::Result<u64> {
    medir_pasta(&cache.join("trickplay")).await
}

pub(crate) async fn medir_pasta(raiz: &Path) -> io::Result<u64> {
    match fs::symlink_metadata(raiz).await {
        Ok(meta) if meta.is_dir() => {}
        Ok(_) => return Err(io::Error::new(io::ErrorKind::InvalidData, t!("diretório de cache inválido", "invalid cache directory"))),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(0),
        Err(e) => return Err(e),
    }
    let mut pastas = vec![raiz.to_path_buf()];
    let mut bytes = 0_u64;
    while let Some(pasta) = pastas.pop() {
        let mut entradas = fs::read_dir(&pasta).await?;
        while let Some(entrada) = entradas.next_entry().await? {
            let tipo = entrada.file_type().await?;
            if tipo.is_dir() {
                pastas.push(entrada.path());
            } else if tipo.is_file() {
                bytes = bytes.saturating_add(fs::symlink_metadata(entrada.path()).await?.len());
            }
        }
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn gravar(base: &Path, nome: &str, idade: u64) {
        let caminho = base.join(nome);
        std::fs::create_dir_all(caminho.parent().unwrap()).unwrap();
        let mut arquivo = std::fs::File::create(caminho).unwrap();
        arquivo.write_all(b"1234567890").unwrap();
        arquivo.set_modified(SystemTime::now() - Duration::from_secs(idade)).unwrap();
    }

    #[tokio::test]
    async fn remove_os_mais_antigos_sem_tocar_em_dados_permanentes() {
        let base = std::env::temp_dir().join(format!("rustyfin-cache-{}", uuid::Uuid::new_v4()));
        gravar(&base, "thumbs/abc-1.jpg", 300);
        gravar(&base, "resized/1234567890abcdef.webp", 150);
        gravar(&base, "subs/abc-123-456-0.srt", 0);
        for nome in ["thumbs/abc-1.tmp.jpg", "subs/abc-123-456-x.tmp.srt",
            "tmdb/capa.jpg", "trickplay/abc/320/0.jpg", "preparos/a.mp4", "transcodes/a/0.ts",
            "avatars/a.png", "legendas/f.srt", "userdata/avatars/a.png"] {
            gravar(&base, nome, 300);
        }
        assert_eq!(medir_recriaveis(&base).await.unwrap(), 30);
        let r = Recursos::new(false);
        assert_eq!(limpar(&base, 15, &r).await.unwrap(), 20);
        assert!(!base.join("thumbs/abc-1.jpg").exists());
        assert!(!base.join("resized/1234567890abcdef.webp").exists());
        assert!(base.join("subs/abc-123-456-0.srt").exists());
        assert!(base.join("thumbs/abc-1.tmp.jpg").exists());
        assert!(base.join("tmdb/capa.jpg").exists());
        assert!(base.join("preparos/a.mp4").exists());
        assert!(base.join("transcodes/a/0.ts").exists());
        assert!(base.join("avatars/a.png").exists());
        assert!(base.join("legendas/f.srt").exists());
        assert!(base.join("userdata/avatars/a.png").exists());
        assert_eq!(medir_trickplay(&base).await.unwrap(), 10);
        assert_eq!(limpar(&base, 1, &r).await.unwrap(), 0, "arquivo recente não é removido");
        assert_eq!(limpar(&base, 0, &r).await.unwrap(), 0);
        fs::remove_dir_all(base).await.unwrap();
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn nao_percorre_links_para_outras_pastas() {
        let base = std::env::temp_dir().join(format!("rustyfin-cache-link-{}", uuid::Uuid::new_v4()));
        gravar(&base, "userdata/abc-1.jpg", 300);
        std::os::unix::fs::symlink(base.join("userdata"), base.join("thumbs")).unwrap();
        assert_eq!(limpar(&base, 1, &Recursos::new(false)).await.unwrap(), 0);
        assert!(base.join("userdata/abc-1.jpg").exists());
        fs::remove_dir_all(base).await.unwrap();
    }
}
