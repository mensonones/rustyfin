//! Miniaturas ao avançar (trickplay): quadros do vídeo em folhas de 10 x 10 miniaturas, uma a cada 10 segundos por padrão, que os apps
//! mostram ao arrastar a barra de progresso. O formato é o do Jellyfin: `Trickplay` nos detalhes do item e as folhas em
//! `GET /Videos/{id}/Trickplay/{largura}/{n}.jpg`.
//!
//! As folhas são geradas pelo ffmpeg **em segundo plano**, uma por vez, quando o servidor está ocioso.
//! A geração cede a vez à reprodução. Enquanto um título não tem folhas, ele não anuncia `Trickplay` e o app simplesmente não mostra a prévia.

use crate::{db::DbPool, recursos::Recursos, transcode};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    process::Stdio,
    sync::OnceLock,
    time::Duration,
};
use tokio::process::Command;
use tracing::{info, warn};

/// Largura padrão de cada miniatura, em pixels.
pub const LARGURA: u32 = 320;
/// Tempo padrão entre duas miniaturas, em milissegundos.
pub const INTERVALO_MS: u32 = 10_000;
/// Perfil econômico ou padrão, usado apenas nas novas gerações.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Perfil {
    largura: u32,
    intervalo_ms: u32,
}

impl Default for Perfil {
    fn default() -> Self {
        Self { largura: LARGURA, intervalo_ms: INTERVALO_MS }
    }
}

impl Perfil {
    fn de_valores(largura: Option<&str>, intervalo_secs: Option<&str>) -> Self {
        let largura_valida = largura.and_then(|v| v.trim().parse::<u32>().ok())
            .filter(|v| matches!(*v, 160 | 320));
        let intervalo_valido = intervalo_secs.and_then(|v| v.trim().parse::<u32>().ok())
            .filter(|v| (5..=60).contains(v));
        if largura.is_some() && largura_valida.is_none() {
            warn!("{}", t!(
                "RUSTYFIN_TRICKPLAY_WIDTH inválida; usando 320.",
                "Invalid RUSTYFIN_TRICKPLAY_WIDTH; using 320.",
            ));
        }
        if intervalo_secs.is_some() && intervalo_valido.is_none() {
            warn!("{}", t!(
                "RUSTYFIN_TRICKPLAY_INTERVAL_SECS inválido; usando 10.",
                "Invalid RUSTYFIN_TRICKPLAY_INTERVAL_SECS; using 10.",
            ));
        }
        Self {
            largura: largura_valida.unwrap_or(LARGURA),
            intervalo_ms: intervalo_valido.map_or(INTERVALO_MS, |s| s * 1000),
        }
    }

    fn atual() -> Self {
        static PERFIL: OnceLock<Perfil> = OnceLock::new();
        *PERFIL.get_or_init(|| Self::de_valores(
            std::env::var("RUSTYFIN_TRICKPLAY_WIDTH").ok().as_deref(),
            std::env::var("RUSTYFIN_TRICKPLAY_INTERVAL_SECS").ok().as_deref(),
        ))
    }

    /// Arredonda para o múltiplo de dois mais próximo, como `scale=largura:-2` do `FFmpeg`.
    fn altura(self, video_largura: Option<i32>, video_altura: Option<i32>) -> u32 {
        match (video_largura, video_altura) {
            (Some(l), Some(a)) if l > 0 && a > 0 => {
                let metade = (f64::from(self.largura) * f64::from(a) / f64::from(l) / 2.0)
                    .round() as u32;
                metade.clamp(1, u32::MAX / 2) * 2
            }
            _ => self.largura * 9 / 16,
        }
    }

    fn contar(self, duracao_ticks: i64) -> u32 {
        let ms = u64::try_from(duracao_ticks / 10_000).unwrap_or(0);
        u32::try_from(ms / u64::from(self.intervalo_ms)).unwrap_or(u32::MAX).max(1)
    }
}

/// Colunas e linhas de miniaturas por folha.
pub const GRADE: u32 = 10;
/// Vídeos mais curtos que isto não ganham miniaturas (2 minutos, em ticks de 100 ns).
const DURACAO_MINIMA_TICKS: i64 = 1_200_000_000;
/// Tempo máximo do ffmpeg em um título.
const LIMITE_DO_FFMPEG: Duration = Duration::from_hours(3);

/// Descrição das folhas de uma largura, como a API do Jellyfin a entrega (`TrickplayInfoDto`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Info {
    pub width: u32,
    pub height: u32,
    pub tile_width: u32,
    pub tile_height: u32,
    pub thumbnail_count: u32,
    pub interval: u32,
    pub bandwidth: u64,
}

/// Altura da miniatura para a largura padrão, mantendo a proporção e sempre par.
pub fn altura_para(video_largura: Option<i32>, video_altura: Option<i32>) -> u32 {
    Perfil::default().altura(video_largura, video_altura)
}

/// Quantas miniaturas o vídeo tem: uma por intervalo completo (o ffmpeg entrega de 0 a 1 a menos, conforme onde caem os
/// quadros-chave; a diferença é só uma célula em branco no fim da última folha).
pub fn contar_miniaturas(duracao_ticks: i64) -> u32 {
    Perfil::default().contar(duracao_ticks)
}

/// Pasta das folhas de um título para uma largura.
pub fn pasta(cache: &Path, id: &str, largura: u32) -> PathBuf {
    cache.join("trickplay").join(id).join(largura.to_string())
}

/// A folha `n` (a partir de 0), se o id e os números forem válidos. O id só tem hexadecimais: nada de `..` ou barras.
pub fn arquivo_da_folha(cache: &Path, id: &str, largura: u32, n: u32) -> Option<PathBuf> {
    (!id.is_empty() && id.chars().all(|c| c.is_ascii_hexdigit())).then(|| pasta(cache, id, largura).join(format!("{n}.jpg")))
}

/// Os argumentos do ffmpeg que escrevem as folhas `0.jpg`, `1.jpg`... em `saida`.
pub fn argumentos_ffmpeg(entrada: &Path, saida: &Path) -> Vec<String> {
    argumentos_do_perfil(entrada, saida, Perfil::default())
}

fn argumentos_do_perfil(entrada: &Path, saida: &Path, perfil: Perfil) -> Vec<String> {
    let Perfil { largura, intervalo_ms } = perfil;
    let filtro = format!("fps=1000/{intervalo_ms},scale={largura}:-2,tile={GRADE}x{GRADE}");
    [
        "-nostdin", "-v", "error", "-y", "-threads", "1", "-skip_frame", "nokey", "-i",
    ]
    .iter()
    .map(ToString::to_string)
    .chain([
        entrada.to_string_lossy().into_owned(),
        "-an".into(),
        "-sn".into(),
        "-dn".into(),
        "-vf".into(),
        filtro,
        "-q:v".into(),
        "4".into(),
        "-start_number".into(),
        "0".into(),
        "-f".into(),
        "image2".into(),
        saida.join("%d.jpg").to_string_lossy().into_owned(),
    ])
    .collect()
}

/// `Info` de uma pasta de folhas já gerada. Largura de banda como o Jellyfin: a maior folha, em bits por segundo de vídeo
/// que ela cobre.
fn descrever(perfil: Perfil, altura: u32, miniaturas: u32, maior_folha_bytes: u64) -> Info {
    let segundos = f64::from(GRADE * GRADE * perfil.intervalo_ms) / 1000.0;
    Info {
        width: perfil.largura,
        height: altura,
        tile_width: GRADE,
        tile_height: GRADE,
        thumbnail_count: miniaturas,
        interval: perfil.intervalo_ms,
        bandwidth: ((maior_folha_bytes as f64 * 8.0) / segundos).ceil() as u64,
    }
}

enum FalhaGeracao {
    Erro(String),
    Ocupado,
    SemEspaco,
}

impl From<String> for FalhaGeracao {
    fn from(erro: String) -> Self { Self::Erro(erro) }
}

#[derive(Clone, Copy)]
struct Limites {
    perfil: Perfil,
    bytes: u64,
}

/// Gera as folhas de um título numa pasta temporária e a põe no lugar de uma vez.
pub async fn gerar(
    cache: &Path,
    id: &str,
    entrada: &Path,
    duracao_ticks: i64,
    video_largura: Option<i32>,
    video_altura: Option<i32>,
) -> Result<Info, String> {
    gerar_limitada(cache, id, entrada, duracao_ticks, (video_largura, video_altura),
        &Recursos::new(false), Limites { perfil: Perfil::atual(), bytes: u64::MAX })
        .await.map(|(info, _)| info).map_err(|e| match e {
            FalhaGeracao::Erro(e) => e,
            FalhaGeracao::Ocupado => t!("Geração adiada", "Generation postponed").into(),
            FalhaGeracao::SemEspaco => t!("Cota de trickplay atingida", "Trickplay quota reached").into(),
        })
}

/// Orçamento cooperativo: verifica também enquanto as folhas temporárias são geradas.
async fn esperar_exceder(pasta: &Path, restante: u64) -> std::io::Result<()> {
    loop {
        tokio::time::sleep(Duration::from_secs(1)).await;
        if crate::cache::medir_pasta(pasta).await? > restante {
            return Ok(());
        }
    }
}

async fn gerar_limitada(
    cache: &Path,
    id: &str,
    entrada: &Path,
    duracao_ticks: i64,
    dimensoes: (Option<i32>, Option<i32>),
    recursos: &Recursos,
    limites: Limites,
) -> Result<(Info, u64), FalhaGeracao> {
    let Limites { perfil, bytes: restante } = limites;
    let temporaria = cache.join("trickplay").join(format!(".gerando-{id}"));
    let _ = tokio::fs::remove_dir_all(&temporaria).await;
    tokio::fs::create_dir_all(&temporaria).await.map_err(|e| tf!(
        "não criou a pasta temporária: {e}",
        "could not create the temporary folder: {e}",
    ))?;

    let ffmpeg = Command::new(transcode::ffmpeg_path())
        .args(argumentos_do_perfil(entrada, &temporaria, perfil))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .output();
    let tentativa = tokio::select! {
        r = tokio::time::timeout(LIMITE_DO_FFMPEG, ffmpeg) => Ok(r),
        () = recursos.esperar_ocupado() => Err(FalhaGeracao::Ocupado),
        r = esperar_exceder(&temporaria, restante) => Err(match r {
            Ok(()) => FalhaGeracao::SemEspaco,
            Err(e) => FalhaGeracao::Erro(e.to_string()),
        }),
    };
    let saida = match tentativa {
        Ok(r) => r,
        Err(e) => {
            let _ = tokio::fs::remove_dir_all(&temporaria).await;
            return Err(e);
        }
    };
    let resultado: Result<(), String> = match saida {
        Ok(Ok(saida)) if saida.status.success() => Ok(()),
        Ok(Ok(saida)) => {
            let stderr = String::from_utf8_lossy(&saida.stderr);
            let ultima = stderr.lines().last().unwrap_or(t!("sem mensagem", "no message"));
            Err(tf!("o ffmpeg falhou: {ultima}", "ffmpeg failed: {ultima}"))
        }
        Ok(Err(e)) => Err(tf!(
            "não foi possível iniciar o ffmpeg: {e}",
            "could not start ffmpeg: {e}",
        )),
        Err(_) => Err(t!("o ffmpeg passou do tempo limite", "ffmpeg timed out").into()),
    };
    if let Err(e) = resultado {
        let _ = tokio::fs::remove_dir_all(&temporaria).await;
        return Err(e.into());
    }

    let (mut folhas, mut maior, mut total) = (0_u32, 0_u64, 0_u64);
    let mut dir = tokio::fs::read_dir(&temporaria).await.map_err(|e| e.to_string())?;
    while let Some(entrada_dir) = dir.next_entry().await.map_err(|e| e.to_string())? {
        if entrada_dir.file_name().to_string_lossy().ends_with(".jpg") {
            folhas += 1;
            let tamanho = entrada_dir.metadata().await.map_err(|e| e.to_string())?.len();
            maior = maior.max(tamanho);
            total = total.saturating_add(tamanho);
        }
    }
    if total > restante {
        let _ = tokio::fs::remove_dir_all(&temporaria).await;
        return Err(FalhaGeracao::SemEspaco);
    }
    let miniaturas = perfil.contar(duracao_ticks);
    if folhas == 0 || folhas < miniaturas.div_ceil(GRADE * GRADE) {
        let _ = tokio::fs::remove_dir_all(&temporaria).await;
        let esperadas = miniaturas.div_ceil(GRADE * GRADE);
        return Err(tf!(
            "o ffmpeg gerou {folhas} folha(s), esperava {esperadas}",
            "ffmpeg produced {folhas} sheet(s), expected {esperadas}"
        ).into());
    }

    let destino = pasta(cache, id, perfil.largura);
    let _ = tokio::fs::remove_dir_all(&destino).await;
    if let Some(pai) = destino.parent() {
        tokio::fs::create_dir_all(pai).await.map_err(|e| e.to_string())?;
    }
    tokio::fs::rename(&temporaria, &destino).await.map_err(|e| tf!(
        "não moveu as folhas: {e}",
        "could not move the sheets: {e}",
    ))?;
    let altura = perfil.altura(dimensoes.0, dimensoes.1);
    Ok((descrever(perfil, altura, miniaturas, maior), total))
}

type Pendente = (String, String, i64, Option<i32>, Option<i32>);

/// Apaga as pastas de títulos que não existem mais no catálogo.
async fn limpar_orfas(pool: &DbPool, cache: &Path) {
    let Ok(mut dir) = tokio::fs::read_dir(cache.join("trickplay")).await else {
        return;
    };
    while let Ok(Some(entrada)) = dir.next_entry().await {
        let nome = entrada.file_name().to_string_lossy().into_owned();
        if nome.starts_with('.') {
            // Sobra de uma geração interrompida.
            let _ = tokio::fs::remove_dir_all(entrada.path()).await;
            continue;
        }
        let existe: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM items WHERE id = ?)")
            .bind(&nome)
            .fetch_one(pool)
            .await
            .unwrap_or(true);
        if !existe {
            let _ = tokio::fs::remove_dir_all(entrada.path()).await;
        }
    }
}

/// Gera as miniaturas dos títulos que ainda não têm, um por vez e só com o servidor sem transcodificações.
/// Quem chama garante que só uma execução roda por vez. `{}` no banco marca o título como sem miniaturas (falhou ou não
/// tem vídeo): ele só é tentado de novo se o arquivo mudar.
pub async fn gerar_pendentes(pool: &DbPool, cache: &Path) {
    gerar_pendentes_com_recursos(pool, cache, &Recursos::default()).await;
}

pub async fn gerar_pendentes_com_recursos(pool: &DbPool, cache: &Path, recursos: &Recursos) {
    if !transcode::can_transcode() {
        return;
    }
    let perfil = Perfil::atual();
    let limite = crate::cache::limite_trickplay();
    if limite == 0 {
        return;
    }
    recursos.esperar_ocioso().await;
    limpar_orfas(pool, cache).await;
    let Ok(mut usados) = crate::cache::medir_trickplay(cache).await else { return };
    loop {
        if usados >= limite {
            return;
        }
        let proximo: Option<Pendente> = sqlx::query_as(
            "SELECT id, path, duration_ticks, width, height FROM items
             WHERE trickplay_json IS NULL AND probed = 1 AND video_codec IS NOT NULL
               AND media_type IN ('Movie', 'Episode') AND duration_ticks >= ?
             ORDER BY created_at DESC, name LIMIT 1",
        )
        .bind(DURACAO_MINIMA_TICKS)
        .fetch_optional(pool)
        .await
        .unwrap_or(None);
        let Some((id, caminho, duracao, largura, altura)) = proximo else {
            return;
        };
        let Some(_vaga) = recursos.vaga_fundo().await else { return };
        info!("{}", tf!(
            "Miniaturas de avanço: gerando para {caminho}",
            "Seek thumbnails: generating for {caminho}",
        ));
        let (json, resultado) = match gerar_limitada(
            cache, &id, Path::new(&caminho), duracao, (largura, altura), recursos,
            Limites { perfil, bytes: limite - usados },
        ).await {
            Ok((i, bytes)) => {
                usados = usados.saturating_add(bytes);
                (HashMap::from([(i.width.to_string(), i)]), None)
            }
            Err(FalhaGeracao::Ocupado) => {
                info!("{}", t!("Trickplay adiado durante reprodução.", "Trickplay postponed during playback."));
                continue;
            }
            Err(FalhaGeracao::SemEspaco) => {
                info!("{}", t!("Cota de trickplay atingida.", "Trickplay quota reached."));
                return;
            }
            Err(FalhaGeracao::Erro(e)) => (HashMap::new(), Some(e)),
        };
        if let Some(e) = resultado {
            warn!("{}", tf!(
                "Miniaturas de avanço de {caminho} não geradas: {e}",
                "Seek thumbnails for {caminho} not generated: {e}",
            ));
        }
        let texto = serde_json::to_string(&json).unwrap_or_else(|_| "{}".into());
        let _ = sqlx::query("UPDATE items SET trickplay_json = ? WHERE id = ? AND path = ?")
            .bind(texto)
            .bind(&id)
            .bind(&caminho)
            .execute(pool)
            .await;
    }
}

/// O que o item anuncia em `Trickplay`: a chave externa é o ID da fonte de mídia (o do próprio item) e a interna, a largura.
pub fn anuncio(id: &str, json: Option<&str>) -> Option<HashMap<String, HashMap<String, Info>>> {
    let por_largura: HashMap<String, Info> = serde_json::from_str(json?).ok()?;
    (!por_largura.is_empty()).then(|| HashMap::from([(id.to_owned(), por_largura)]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn detecta_folhas_temporarias_acima_do_orcamento() {
        let pasta = std::env::temp_dir().join(format!("rustyfin-trickplay-{}", uuid::Uuid::new_v4()));
        tokio::fs::create_dir_all(&pasta).await.unwrap();
        tokio::fs::write(pasta.join("0.jpg"), b"1234567890").await.unwrap();
        tokio::time::timeout(Duration::from_secs(3), esperar_exceder(&pasta, 5))
            .await.unwrap().unwrap();
        tokio::fs::remove_dir_all(pasta).await.unwrap();
    }

    #[test]
    fn altura_segue_a_proporcao_e_e_par() {
        assert_eq!(altura_para(Some(1920), Some(1080)), 180);
        assert_eq!(altura_para(Some(1920), Some(800)), 134);
        assert_eq!(altura_para(Some(720), Some(480)), 214);
        assert_eq!(altura_para(None, Some(480)), 180);
        assert_eq!(altura_para(Some(0), Some(0)), 180);
        assert!(altura_para(Some(4096), Some(1)) >= 2);
    }

    #[test]
    fn miniaturas_uma_por_intervalo_completo() {
        assert_eq!(contar_miniaturas(0), 1);
        assert_eq!(contar_miniaturas(99_000_000), 1);
        assert_eq!(contar_miniaturas(200_000_000), 2);
        assert_eq!(contar_miniaturas(1_250_000_000), 12);
        assert_eq!(contar_miniaturas(7_200 * 10_000_000), 720);
    }

    #[test]
    fn folha_so_com_id_hexadecimal() {
        let c = Path::new("/cache");
        assert_eq!(arquivo_da_folha(c, "ab12", 320, 3).unwrap(), c.join("trickplay").join("ab12").join("320").join("3.jpg"));
        for ruim in ["", "../x", "a/b", "xyz", "ab12/../.."] {
            assert!(arquivo_da_folha(c, ruim, 320, 0).is_none(), "{ruim}");
        }
    }

    #[test]
    fn argumentos_do_ffmpeg_pedem_um_quadro_a_cada_intervalo_em_folhas() {
        let a = argumentos_ffmpeg(Path::new("/m/filme.mkv"), Path::new("/tmp/x"));
        let filtro = &a[a.iter().position(|x| x == "-vf").unwrap() + 1];
        assert_eq!(filtro, "fps=1000/10000,scale=320:-2,tile=10x10");
        assert!(a.windows(2).any(|p| p == ["-i", "/m/filme.mkv"]));
        assert!(a.contains(&"-an".to_string()) && a.last().unwrap().ends_with("%d.jpg"));
    }

    #[test]
    fn perfil_valida_largura_e_intervalo_independentemente() {
        assert_eq!(Perfil::de_valores(None, None), Perfil::default());
        assert_eq!(Perfil::de_valores(Some("160"), Some("30")),
            Perfil { largura: 160, intervalo_ms: 30_000 });
        assert_eq!(Perfil::de_valores(Some(" 160 "), Some("60")).intervalo_ms, 60_000);
        assert_eq!(Perfil::de_valores(Some("320"), Some("5")).intervalo_ms, 5_000);
        for ruim in ["0", "80", "9999", "-1", "abc", "4294967296"] {
            assert_eq!(Perfil::de_valores(Some(ruim), Some("30")).largura, 320);
        }
        for ruim in ["0", "4", "61", "-1", "abc", "4294967296"] {
            let perfil = Perfil::de_valores(Some("160"), Some(ruim));
            assert_eq!((perfil.largura, perfil.intervalo_ms), (160, 10_000));
        }
    }

    #[test]
    fn perfil_economico_alinha_argumentos_dimensoes_e_metadados() {
        let perfil = Perfil { largura: 160, intervalo_ms: 30_000 };
        assert_eq!(perfil.altura(Some(1920), Some(1080)), 90);
        assert_eq!(perfil.altura(Some(720), Some(480)), 106);
        assert_eq!(perfil.altura(Some(1920), Some(800)), 66);
        assert_eq!(perfil.altura(None, None), 90);
        let args = argumentos_do_perfil(Path::new("filme.mp4"), Path::new("saida"), perfil);
        assert!(args.iter().any(|a| a == "fps=1000/30000,scale=160:-2,tile=10x10"));
        let info = descrever(perfil, 90, perfil.contar(7_200 * 10_000_000), 250_000);
        assert_eq!((info.width, info.height, info.interval, info.thumbnail_count),
            (160, 90, 30_000, 240));
        assert_eq!(info.bandwidth, 667);
        let json = serde_json::to_string(&HashMap::from([("160", info.clone())])).unwrap();
        assert_eq!(anuncio("abc", Some(&json)).unwrap()["abc"]["160"], info);
    }

    // Executado separadamente na CI depois de instalar FFmpeg/FFprobe.
    #[tokio::test]
    #[ignore = "requer FFmpeg e FFprobe reais"]
    async fn gera_folha_economica_com_ffmpeg_real() {
        let cache = std::env::temp_dir().join(format!("rustyfin-trickplay-{}", uuid::Uuid::new_v4()));
        tokio::fs::create_dir_all(&cache).await.unwrap();
        let entrada = cache.join("sintetico.mp4");
        let status = Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-y", "-f", "lavfi", "-i",
                "testsrc2=size=720x480:rate=1", "-t", "122", "-c:v", "libx264",
                "-g", "1", "-threads", "1", "-preset", "ultrafast", "-pix_fmt", "yuv420p"])
            .arg(&entrada).status().await.unwrap();
        assert!(status.success());
        let perfil = Perfil { largura: 160, intervalo_ms: 30_000 };
        let Ok((info, bytes)) = gerar_limitada(
            &cache, "abc", &entrada, 1_220_000_000, (Some(720), Some(480)),
            &Recursos::new(false), Limites { perfil, bytes: 64 * 1024 * 1024 },
        ).await else {
            panic!("falha ao gerar folha econômica");
        };
        assert_eq!((info.width, info.height, info.interval, info.thumbnail_count),
            (160, 106, 30_000, 4));
        assert!(bytes > 0);
        let folha = arquivo_da_folha(&cache, "abc", 160, 0).unwrap();
        let probe = Command::new("ffprobe")
            .args(["-v", "error", "-select_streams", "v:0", "-show_entries",
                "stream=width,height", "-of", "csv=p=0"])
            .arg(folha).output().await.unwrap();
        assert!(probe.status.success());
        assert_eq!(String::from_utf8_lossy(&probe.stdout).trim(), "1600,1060");
        tokio::fs::remove_dir_all(cache).await.unwrap();
    }

    #[test]
    fn info_no_formato_do_jellyfin_e_anuncio_por_fonte_de_midia() {
        let info = descrever(Perfil::default(), 180, 721, 250_000);
        assert_eq!((info.width, info.height, info.tile_width, info.tile_height, info.interval), (320, 180, 10, 10, 10_000));
        assert_eq!(info.bandwidth, 2_000); // 250 kB * 8 em 1.000 s de vídeo por folha
        let json = serde_json::to_string(&HashMap::from([("320".to_string(), info.clone())])).unwrap();
        let a = anuncio("abc", Some(&json)).unwrap();
        assert_eq!(a["abc"]["320"], info);
        let v = serde_json::to_value(&a).unwrap();
        assert_eq!(v["abc"]["320"]["ThumbnailCount"], 721);
        // Sem folhas ({}) ou ainda não geradas (NULL): nada a anunciar.
        assert!(anuncio("abc", Some("{}")).is_none() && anuncio("abc", None).is_none());
    }
}
