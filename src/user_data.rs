//! Migração dos arquivos permanentes que antes eram guardados no cache.
//! Executada antes de atender clientes ou iniciar o scanner.

use crate::db::DbPool;
use std::{io, path::{Path, PathBuf}};
use tokio::{fs, io::AsyncReadExt};
use tracing::warn;
use uuid::Uuid;

fn nome_simples(nome: &str) -> bool {
    !nome.contains(['/', '\\']) && Path::new(nome).file_name() == Some(std::ffi::OsStr::new(nome))
}

async fn arquivo_regular(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path).await {
        Ok(meta) if meta.is_file() => Ok(true),
        Ok(_) => Err(io::Error::new(io::ErrorKind::InvalidData, tf!(
            "Arquivo de dados não regular: {}",
            "Not a regular data file: {}",
            path.display(),
        ))),
        Err(erro) if erro.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(erro) => Err(erro),
    }
}

// Compara em blocos para que até uma legenda grande não seja carregada inteira em memória.
async fn iguais(a: &Path, b: &Path) -> io::Result<bool> {
    let (mut a, mut b) = (fs::File::open(a).await?, fs::File::open(b).await?);
    let mut restante = a.metadata().await?.len();
    if restante != b.metadata().await?.len() {
        return Ok(false);
    }
    let (mut ba, mut bb) = (vec![0; 8192], vec![0; 8192]);
    while restante > 0 {
        let n = restante.min(8192) as usize;
        a.read_exact(&mut ba[..n]).await?;
        b.read_exact(&mut bb[..n]).await?;
        if ba[..n] != bb[..n] {
            return Ok(false);
        }
        restante -= n as u64;
    }
    Ok(true)
}

// A cópia é publicada só após terminar. A origem nunca é removida pela migração.
// Uma cópia já feita antes de uma interrupção pode ser reutilizada no próximo início.
async fn copiar(origem: &Path, destino: &Path) -> io::Result<bool> {
    let existe_origem = arquivo_regular(origem).await?;
    if arquivo_regular(destino).await? {
        if !existe_origem || iguais(origem, destino).await? {
            return Ok(true);
        }
        return Err(io::Error::new(io::ErrorKind::AlreadyExists, tf!(
            "Conflito ao migrar dados: {} e {} são diferentes. Nenhum arquivo foi substituído.",
            "Data migration conflict: {} and {} differ. Neither file was replaced.",
            origem.display(), destino.display(),
        )));
    }
    if !existe_origem {
        warn!("{}", tf!(
            "Arquivo de dados referenciado não encontrado: {}",
            "Referenced data file not found: {}",
            origem.display(),
        ));
        return Ok(false);
    }
    if let Some(pasta) = destino.parent() {
        fs::create_dir_all(pasta).await?;
    }
    let temporario = destino.with_file_name(format!(".migrando-{}.part", Uuid::new_v4().simple()));
    let resultado = async {
        let mut entrada = fs::File::open(origem).await?;
        let mut saida = fs::OpenOptions::new().create_new(true).write(true).open(&temporario).await?;
        tokio::io::copy(&mut entrada, &mut saida).await?;
        saida.sync_all().await?;
        drop(saida);
        fs::rename(&temporario, destino).await
    }.await;
    if let Err(erro) = resultado {
        let _ = fs::remove_file(&temporario).await;
        return Err(erro);
    }
    Ok(true)
}

// Apenas as duas pastas de legendas gerenciadas pelo servidor; nunca move arquivos junto ao vídeo.
fn legenda_relativa(cache: &Path, arquivo: &Path) -> io::Result<Option<PathBuf>> {
    let arquivo = std::path::absolute(arquivo)?;
    let Some(nome) = arquivo.file_name() else {
        return Ok(None);
    };
    let pasta = cache.join("legendas");
    Ok(if arquivo.parent() == Some(pasta.as_path()) {
        Some(Path::new("legendas").join(nome))
    } else if arquivo.parent() == Some(pasta.join("manuais").as_path()) {
        Some(Path::new("legendas/manuais").join(nome))
    } else {
        None
    })
}

/// Move as referências no banco apenas após a cópia; não apaga o legado.
/// A configuração deve manter dados permanentes e cache em árvores independentes.
pub async fn migrar(pool: &DbPool, cache: &Path, dados: &Path) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    fs::create_dir_all(cache).await?;
    fs::create_dir_all(dados).await?;
    let cache_real = fs::canonicalize(cache).await?;
    let dados_real = fs::canonicalize(dados).await?;
    if cache_real.starts_with(&dados_real) || dados_real.starts_with(&cache_real) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, t!(
            "RUSTYFIN_CACHE_DIR e RUSTYFIN_USER_DATA_DIR devem ser pastas independentes.",
            "RUSTYFIN_CACHE_DIR and RUSTYFIN_USER_DATA_DIR must be independent directories.",
        )).into());
    }

    let avatares = sqlx::query_scalar::<_, String>("SELECT avatar FROM users WHERE avatar IS NOT NULL")
        .fetch_all(pool).await?;
    for nome in avatares {
        if nome_simples(&nome) {
            copiar(&cache.join("avatars").join(&nome), &dados.join("avatars").join(&nome)).await?;
        }
    }

    let cache_absoluto = std::path::absolute(cache)?;
    let caminhos = sqlx::query_scalar::<_, String>(
        "SELECT arquivo FROM legendas_ptbr WHERE arquivo IS NOT NULL
         UNION SELECT arquivo FROM legendas_manuais
         UNION SELECT subtitle_path FROM items WHERE subtitle_path IS NOT NULL",
    ).fetch_all(pool).await?;
    for antigo in caminhos {
        if antigo.is_empty() {
            continue;
        }
        let Some(relativo) = legenda_relativa(&cache_absoluto, Path::new(&antigo))? else {
            continue;
        };
        let destino = dados.join(&relativo);
        if !copiar(Path::new(&antigo), &destino).await? {
            continue;
        }
        let novo = destino.to_str().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, t!(
            "Caminho dos dados permanentes não é UTF-8.",
            "User data path is not UTF-8.",
        )))?;
        let mut tx = pool.begin().await?;
        sqlx::query("UPDATE legendas_ptbr SET arquivo = ? WHERE arquivo = ?")
            .bind(novo).bind(&antigo).execute(&mut *tx).await?;
        sqlx::query("UPDATE legendas_manuais SET arquivo = ? WHERE arquivo = ?")
            .bind(novo).bind(&antigo).execute(&mut *tx).await?;
        sqlx::query("UPDATE items SET subtitle_path = ? WHERE subtitle_path = ?")
            .bind(novo).bind(&antigo).execute(&mut *tx).await?;
        tx.commit().await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn migra_dados_referenciados_e_preserva_legendas_ao_lado_dos_videos() {
        let base = std::env::temp_dir().join(format!("rustyfin-dados-{}", Uuid::new_v4()));
        let cache = base.join("cache");
        let dados = base.join("userdata");
        let avatar = cache.join("avatars/abc-1.png");
        let auto = cache.join("legendas/i.pt-BR.srt");
        let manual = cache.join("legendas/manuais/i-1.en.srt");
        let lado = base.join("filme.pt-BR.srt");
        for (path, conteudo) in [(&avatar, "avatar"), (&auto, "auto"), (&manual, "manual"), (&lado, "lado")] {
            fs::create_dir_all(path.parent().unwrap()).await.unwrap();
            fs::write(path, conteudo).await.unwrap();
        }
        let pool = crate::db::init_db("sqlite::memory:").await.unwrap();
        sqlx::query("INSERT INTO users (id, name, avatar) VALUES ('abc', 'Admin', 'abc-1.png')")
            .execute(&pool).await.unwrap();
        for (id, path) in [("i", &auto), ("j", &lado)] {
            sqlx::query("INSERT INTO items (id, name, path, media_type, subtitle_path) VALUES (?, ?, ?, 'Movie', ?)")
                .bind(id).bind(id).bind(format!("{id}.mkv")).bind(path.to_str().unwrap())
                .execute(&pool).await.unwrap();
        }
        sqlx::query("INSERT INTO legendas_ptbr (item_id, situacao, consultado_em, arquivo) VALUES ('i', 'baixada', 1, ?)")
            .bind(auto.to_str().unwrap()).execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO legendas_manuais (item_id, arquivo_id, idioma, arquivo) VALUES ('i', 1, 'en', ?)")
            .bind(manual.to_str().unwrap()).execute(&pool).await.unwrap();

        migrar(&pool, &cache, &dados).await.unwrap();
        migrar(&pool, &cache, &dados).await.unwrap();
        assert!(avatar.is_file() && auto.is_file() && manual.is_file());
        fs::remove_dir_all(&cache).await.unwrap();
        migrar(&pool, &cache, &dados).await.unwrap();
        assert_eq!(fs::read(dados.join("avatars/abc-1.png")).await.unwrap(), b"avatar");
        assert_eq!(fs::read(dados.join("legendas/i.pt-BR.srt")).await.unwrap(), b"auto");
        assert_eq!(fs::read(dados.join("legendas/manuais/i-1.en.srt")).await.unwrap(), b"manual");
        assert_eq!(fs::read(&lado).await.unwrap(), b"lado");
        for (sql, esperado) in [
            ("SELECT arquivo FROM legendas_ptbr WHERE item_id = 'i'", dados.join("legendas/i.pt-BR.srt")),
            ("SELECT arquivo FROM legendas_manuais WHERE item_id = 'i'", dados.join("legendas/manuais/i-1.en.srt")),
            ("SELECT subtitle_path FROM items WHERE id = 'i'", dados.join("legendas/i.pt-BR.srt")),
            ("SELECT subtitle_path FROM items WHERE id = 'j'", lado),
        ] {
            let caminho = sqlx::query_scalar::<_, String>(sql).fetch_one(&pool).await.unwrap();
            assert_eq!(PathBuf::from(caminho), esperado);
        }
        pool.close().await;
        fs::remove_dir_all(base).await.unwrap();
    }

    #[tokio::test]
    async fn nao_sobrescreve_conflitos_e_rejeita_pastas_sobrepostas() {
        let base = std::env::temp_dir().join(format!("rustyfin-conflito-{}", Uuid::new_v4()));
        fs::create_dir_all(&base).await.unwrap();
        let origem = base.join("origem.png");
        let destino = base.join("destino.png");
        fs::write(&origem, b"original").await.unwrap();
        fs::write(&destino, b"diferente").await.unwrap();
        assert_eq!(copiar(&origem, &destino).await.unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&origem).await.unwrap(), b"original");
        assert_eq!(fs::read(&destino).await.unwrap(), b"diferente");
        let pool = crate::db::init_db("sqlite::memory:").await.unwrap();
        let cache = base.join("cache");
        assert!(migrar(&pool, &cache, &cache.join("userdata")).await.is_err());
        pool.close().await;
        fs::remove_dir_all(base).await.unwrap();
    }
}
