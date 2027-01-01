//! Legendas em português do Brasil baixadas do `OpenSubtitles` (API REST), opcional e desligada por
//! padrão.
//!
//! Liga com a chave de um *consumer* criado em <https://www.opensubtitles.com/consumers>,
//! informada no painel (**Configurações → Legendas pt-BR**) ou em
//! `RUSTYFIN_OPENSUBTITLES_API_KEY`; o painel vence. Sem conta, o `OpenSubtitles` libera poucos
//! downloads por dia por IP; usuário e senha (no painel ou em `RUSTYFIN_OPENSUBTITLES_USERNAME` e
//! `RUSTYFIN_OPENSUBTITLES_PASSWORD`) passam a usar a cota da conta.
//! `RUSTYFIN_OPENSUBTITLES_URL` troca o endereço (testes).
//!
//! Depois de cada varredura, os filmes e episódios sem legenda em português (nem embutida, nem
//! `Filme.pt-BR.srt` ou `Filme.srt` ao lado do vídeo) são buscados, dos mais novos para os mais
//! antigos:
//! - pelo ID do TMDB (do filme, ou da série com temporada e episódio) e pelo hash do arquivo. Sem
//!   ID do TMDB, só vale uma legenda feita para este mesmo arquivo (o hash precisa bater);
//! - legendas traduzidas por máquina ou por IA e as que só traduzem trechos em outro idioma são
//!   descartadas;
//! - a legenda vai para `Filme.pt-BR.srt`, ao lado do vídeo, ou para os dados permanentes quando a pasta é só de
//!   leitura;
//! - sem resultado, o item é consultado de novo depois de 7 dias; com a cota do dia esgotada (HTTP
//!   406), a busca para até a virada do dia em UTC, quando o `OpenSubtitles` renova a cota.

pub mod manual;

use crate::{db::DbPool, models::MediaStream, preferencias::mesmo_idioma};
use serde_json::{Value, json};
use std::{
    io::{self, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicI64, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tracing::{info, warn};

const URL_PADRAO: &str = "https://api.opensubtitles.com/api/v1";
/// Código do português do Brasil na API (o de Portugal é `pt-pt`).
const IDIOMA: &str = "pt-br";
/// Sufixo do arquivo gravado ao lado do vídeo (`Filme.pt-BR.srt`), que o scanner reconhece.
const SUFIXO: &str = "pt-BR";
/// Itens consultados por varredura: a cota gratuita é de poucas dezenas de downloads por dia.
const BUSCAS_POR_CICLO: usize = 25;
/// A API aceita cerca de 40 pedidos a cada 10 segundos.
const ESPERA_ENTRE_ITENS: Duration = Duration::from_millis(1100);
const REPETIR_SEM_RESULTADO: i64 = 7 * 24 * 3600;
const REPETIR_ERRO: i64 = 24 * 3600;
/// O login vale 24 horas; renovamos antes.
const VALIDADE_DO_LOGIN: i64 = 12 * 3600;
/// Chave ou login recusados: espera antes de tentar de novo, para não insistir a cada varredura.
const PAUSA_RECUSADO: i64 = 6 * 3600;
const MAX_LEGENDA: usize = 2 * 1024 * 1024;

/// Até quando (segundos Unix) não consultar o `OpenSubtitles` (cota esgotada ou chave recusada).
static PAUSADO_ATE: AtomicI64 = AtomicI64::new(0);
static SESSAO: Mutex<Option<(Sessao, i64)>> = Mutex::new(None);

/// Chave e conta do `OpenSubtitles` (do painel ou do ambiente).
#[derive(Debug, Clone)]
pub struct Credenciais {
    chave: String,
    usuario: Option<String>,
    senha: Option<String>,
    url: String,
}

impl Credenciais {
    /// As credenciais em vigor (painel, senão ambiente). `None` sem chave: o recurso fica
    /// desligado.
    #[must_use]
    pub fn atuais() -> Option<Self> {
        let rt = crate::settings::snapshot();
        let url = std::env::var("RUSTYFIN_OPENSUBTITLES_URL")
            .ok()
            .map(|u| u.trim().trim_end_matches('/').to_string())
            .filter(|u| !u.is_empty())
            .unwrap_or_else(|| URL_PADRAO.to_string());
        Some(Self {
            chave: rt.opensubtitles_api_key?,
            usuario: rt.opensubtitles_username,
            senha: rt.opensubtitles_password,
            url,
        })
    }
}

/// Esquece o login guardado e a pausa (cota esgotada ou chave recusada): chamado quando as
/// credenciais mudam no painel.
pub fn reiniciar() {
    esquecer_sessao();
    PAUSADO_ATE.store(0, Ordering::Relaxed);
}

/// O download automático de legendas está configurado.
#[must_use]
pub fn ligado() -> bool {
    Credenciais::atuais().is_some()
}

#[derive(Debug)]
enum Erro {
    /// Sem rede, falha de transporte ou o serviço fora do ar (5xx).
    SemRede(String),
    /// 406: a cota de downloads do dia acabou.
    Cota,
    /// 429: pedidos demais em pouco tempo.
    Limite,
    /// 401/403: chave ou login recusados.
    Recusado(u16),
    /// Outro status (o pedido deste item falhou; os demais seguem).
    Status(u16),
}

fn agora() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

/// A cota do `OpenSubtitles` renova à meia-noite UTC.
fn pausar_ate_amanha() {
    let a = agora();
    PAUSADO_ATE.store(a - a.rem_euclid(86_400) + 86_400 + 60, Ordering::Relaxed);
}

fn cliente() -> Result<&'static reqwest::Client, Erro> {
    static CLIENTE: OnceLock<Option<reqwest::Client>> = OnceLock::new();
    CLIENTE
        .get_or_init(|| {
            // O `OpenSubtitles` exige um User-Agent com o nome e a versão do aplicativo.
            reqwest::Client::builder()
                .timeout(Duration::from_secs(30))
                .user_agent(concat!("Rustyfin v", env!("CARGO_PKG_VERSION")))
                .build()
                .ok()
        })
        .as_ref()
        .ok_or_else(|| {
            Erro::SemRede(t!("cliente HTTP indisponível", "HTTP client unavailable").to_string())
        })
}

async fn enviar(req: reqwest::RequestBuilder) -> Result<reqwest::Response, Erro> {
    let resp = req.send().await.map_err(|e| Erro::SemRede(e.to_string()))?;
    match resp.status().as_u16() {
        200..=299 => Ok(resp),
        406 => Err(Erro::Cota),
        429 => Err(Erro::Limite),
        s @ (401 | 403) => Err(Erro::Recusado(s)),
        s @ 500.. => Err(Erro::SemRede(format!("HTTP {s}"))),
        s => Err(Erro::Status(s)),
    }
}

async fn pedir_json(req: reqwest::RequestBuilder) -> Result<Value, Erro> {
    enviar(req)
        .await?
        .json()
        .await
        .map_err(|e| Erro::SemRede(e.to_string()))
}

#[derive(Debug, Clone)]
struct Sessao {
    base: String,
    token: Option<String>,
}

/// Entra na conta (se houver usuário e senha) e guarda o token; sem conta, usa a cota anônima.
async fn sessao(c: &Credenciais) -> Result<Sessao, Erro> {
    let (Some(usuario), Some(senha)) = (&c.usuario, &c.senha) else {
        return Ok(Sessao {
            base: c.url.clone(),
            token: None,
        });
    };
    if let Some((s, desde)) = SESSAO.lock().ok().and_then(|g| g.clone())
        && agora() - desde < VALIDADE_DO_LOGIN {
            return Ok(s);
        }
    let req = cliente()?
        .post(format!("{}/login", c.url))
        .header("Api-Key", &c.chave)
        .header("Accept", "application/json")
        .json(&json!({ "username": usuario, "password": senha }));
    let v = pedir_json(req).await?;
    let token = v
        .get("token")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);
    // Contas VIP recebem outro servidor em `base_url`.
    let base = match v.get("base_url").and_then(Value::as_str).map(str::trim) {
        Some(b) if c.url == URL_PADRAO && !b.is_empty() => {
            format!("https://{}/api/v1", b.trim_end_matches('/'))
        }
        _ => c.url.clone(),
    };
    let s = Sessao { base, token };
    if let Ok(mut g) = SESSAO.lock() {
        *g = Some((s.clone(), agora()));
    }
    Ok(s)
}

fn esquecer_sessao() {
    if let Ok(mut g) = SESSAO.lock() {
        *g = None;
    }
}

/// Hash do `OpenSubtitles`: tamanho do arquivo mais a soma (u64, little-endian, com estouro) dos
/// primeiros e dos últimos 64 KiB. `None` para arquivos menores que 128 KiB (bloqueante: use
/// `spawn_blocking`).
pub fn hash_do_arquivo(caminho: &Path) -> io::Result<Option<String>> {
    const BLOCO: u64 = 64 * 1024;
    let mut arquivo = std::fs::File::open(caminho)?;
    let tamanho = arquivo.metadata()?.len();
    if tamanho < BLOCO * 2 {
        return Ok(None);
    }
    let mut buf = vec![0_u8; 64 * 1024];
    arquivo.read_exact(&mut buf)?;
    let mut soma = somar(tamanho, &buf);
    arquivo.seek(SeekFrom::Start(tamanho - BLOCO))?;
    arquivo.read_exact(&mut buf)?;
    soma = somar(soma, &buf);
    Ok(Some(format!("{soma:016x}")))
}

fn somar(mut soma: u64, bytes: &[u8]) -> u64 {
    for pedaco in bytes.as_chunks::<8>().0 {
        let mut palavra = [0_u8; 8];
        palavra.copy_from_slice(pedaco);
        soma = soma.wrapping_add(u64::from_le_bytes(palavra));
    }
    soma
}

/// O que identifica o vídeo na busca.
#[derive(Debug, Default, PartialEq, Eq)]
struct Alvo {
    tmdb_filme: Option<i64>,
    tmdb_serie: Option<i64>,
    temporada: Option<i32>,
    episodio: Option<i32>,
    hash: Option<String>,
}

impl Alvo {
    /// Parâmetros da busca em ordem alfabética e em minúsculas, como a API pede (senão ela
    /// redireciona). `None` sem nada que identifique o vídeo.
    fn parametros(&self) -> Option<(Vec<(&'static str, String)>, bool)> {
        let mut p = vec![("languages", IDIOMA.to_string())];
        let tem_tmdb = if let (Some(serie), Some(t), Some(e)) =
            (self.tmdb_serie, self.temporada, self.episodio)
        {
            p.extend([
                ("parent_tmdb_id", serie.to_string()),
                ("season_number", t.to_string()),
                ("episode_number", e.to_string()),
            ]);
            true
        } else if let Some(filme) = self.tmdb_filme {
            p.push(("tmdb_id", filme.to_string()));
            true
        } else {
            false
        };
        if let Some(h) = &self.hash {
            p.push(("moviehash", h.to_lowercase()));
        } else if !tem_tmdb {
            return None;
        }
        p.sort_by_key(|(k, _)| *k);
        Some((p, tem_tmdb))
    }
}

/// Uma legenda encontrada, reduzida ao que importa para escolher.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Opcao {
    arquivo: i64,
    hash_bate: bool,
    para_surdos: bool,
    downloads: i64,
}

/// Lê `data[].attributes` da busca, já sem as traduções automáticas e as legendas só de trechos
/// estrangeiros.
fn ler_busca(v: &Value) -> Vec<Opcao> {
    let sim = |a: &Value, campo: &str| a.get(campo).and_then(Value::as_bool).unwrap_or(false);
    v.get("data")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|d| {
            let a = d.get("attributes")?;
            let idioma = a.get("language").and_then(Value::as_str)?;
            if !idioma.eq_ignore_ascii_case(IDIOMA)
                || sim(a, "foreign_parts_only")
                || sim(a, "ai_translated")
                || sim(a, "machine_translated")
            {
                return None;
            }
            Some(Opcao {
                arquivo: a.pointer("/files/0/file_id").and_then(Value::as_i64)?,
                hash_bate: sim(a, "moviehash_match"),
                para_surdos: sim(a, "hearing_impaired"),
                downloads: a.get("download_count").and_then(Value::as_i64).unwrap_or(0),
            })
        })
        .collect()
}

/// A melhor opção: a feita para este arquivo, depois a sem descrições para surdos, depois a mais
/// baixada.
fn escolher(opcoes: &[Opcao], exige_hash: bool) -> Option<&Opcao> {
    opcoes
        .iter()
        .filter(|o| o.hash_bate || !exige_hash)
        .max_by_key(|o| (o.hash_bate, !o.para_surdos, o.downloads))
}

/// Converte a legenda para UTF-8: aceita UTF-8 (com ou sem BOM), UTF-16 com BOM e, no resto,
/// Windows-1252, a codificação comum das legendas antigas em português.
fn para_utf8(bytes: &[u8]) -> String {
    if let Some(resto) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(resto).into_owned();
    }
    let utf16 = |resto: &[u8], le: bool| {
        let unidades: Vec<u16> = resto
            .as_chunks::<2>().0.iter()
            .map(|c| {
                if le {
                    u16::from_le_bytes([c[0], c[1]])
                } else {
                    u16::from_be_bytes([c[0], c[1]])
                }
            })
            .collect();
        String::from_utf16_lossy(&unidades)
    };
    if let Some(resto) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        return utf16(resto, true);
    }
    if let Some(resto) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        return utf16(resto, false);
    }
    match std::str::from_utf8(bytes) {
        Ok(texto) => texto.to_owned(),
        Err(_) => bytes.iter().map(|&b| windows_1252(b)).collect(),
    }
}

fn windows_1252(b: u8) -> char {
    match b {
        0x80 => '€',
        0x82 => '‚',
        0x83 => 'ƒ',
        0x84 => '„',
        0x85 => '…',
        0x86 => '†',
        0x87 => '‡',
        0x88 => 'ˆ',
        0x89 => '‰',
        0x8A => 'Š',
        0x8B => '‹',
        0x8C => 'Œ',
        0x8E => 'Ž',
        0x91 => '‘',
        0x92 => '’',
        0x93 => '“',
        0x94 => '”',
        0x95 => '•',
        0x96 => '–',
        0x97 => '—',
        0x98 => '˜',
        0x99 => '™',
        0x9A => 'š',
        0x9B => '›',
        0x9C => 'œ',
        0x9E => 'ž',
        0x9F => 'Ÿ',
        _ => char::from(b),
    }
}

/// O vídeo já tem uma legenda completa em português embutida (as forçadas não contam).
fn tem_portugues_embutido(streams_json: Option<&str>) -> bool {
    streams_json
        .and_then(|j| serde_json::from_str::<Vec<MediaStream>>(j).ok())
        .is_some_and(|faixas| {
            faixas.iter().any(|f| {
                f.r#type == "Subtitle"
                    && !f.is_forced
                    && f.language
                        .as_deref()
                        .is_some_and(|l| mesmo_idioma(l, "por"))
            })
        })
}

/// `Filme.mkv` → `Filme.pt-BR.srt` na mesma pasta.
fn caminho_ao_lado(video: &Path) -> Option<PathBuf> {
    let nome = video.file_stem()?.to_str()?;
    Some(video.with_file_name(format!("{nome}.{SUFIXO}.srt")))
}

/// Grava por um arquivo temporário, para nunca deixar uma legenda pela metade; não substitui um
/// arquivo existente.
async fn escrever(destino: &Path, texto: &str) -> bool {
    if tokio::fs::try_exists(destino).await.unwrap_or(true) {
        return false;
    }
    let tmp = destino.with_extension("srt.part");
    if tokio::fs::write(&tmp, texto).await.is_ok() && tokio::fs::rename(&tmp, destino).await.is_ok()
    {
        return true;
    }
    let _ = tokio::fs::remove_file(&tmp).await;
    false
}

/// Ao lado do vídeo; se a pasta não aceitar (montagem só de leitura), nos dados permanentes. Devolve o caminho e
/// se é o dos dados permanentes.
async fn gravar(video: &Path, dados: &Path, item_id: &str, texto: &str) -> Option<(PathBuf, bool)> {
    if let Some(ao_lado) = caminho_ao_lado(video)
        && escrever(&ao_lado, texto).await {
            return Some((ao_lado, false));
        }
    let pasta = dados.join("legendas");
    tokio::fs::create_dir_all(&pasta).await.ok()?;
    let em_dados = pasta.join(format!("{item_id}.{SUFIXO}.srt"));
    let _ = tokio::fs::remove_file(&em_dados).await;
    escrever(&em_dados, texto).await.then_some((em_dados, true))
}

async fn registrar(
    pool: &DbPool,
    item: &str,
    situacao: &str,
    arquivo: Option<&str>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO legendas_ptbr (item_id, situacao, consultado_em, arquivo) VALUES (?, ?, ?, ?)
         ON CONFLICT(item_id) DO UPDATE SET situacao = excluded.situacao,
            consultado_em = excluded.consultado_em, arquivo = excluded.arquivo",
    )
    .bind(item)
    .bind(situacao)
    .bind(agora())
    .bind(arquivo)
    .execute(pool)
    .await?;
    Ok(())
}

/// Liga a legenda ao item. Só a cópia dos dados permanentes fica em `legendas_ptbr.arquivo`: a que está ao lado
/// do vídeo o scan encontra sozinho, e se alguém apagá-la ela não volta.
async fn anexar(
    pool: &DbPool,
    item: &str,
    legenda: &Path,
    em_dados: bool,
) -> Result<(), sqlx::Error> {
    let caminho = legenda.to_string_lossy();
    sqlx::query("UPDATE items SET subtitle_path = ? WHERE id = ?")
        .bind(caminho.as_ref())
        .bind(item)
        .execute(pool)
        .await?;
    registrar(pool, item, "baixada", em_dados.then_some(caminho.as_ref())).await
}

/// Esquece os itens que saíram do catálogo (e apaga as cópias deles nos dados permanentes).
async fn limpar_orfas(pool: &DbPool) -> Result<(), sqlx::Error> {
    let arquivos: Vec<(String,)> = sqlx::query_as(
        "SELECT arquivo FROM legendas_ptbr
         WHERE arquivo IS NOT NULL AND item_id NOT IN (SELECT id FROM items)",
    )
    .fetch_all(pool)
    .await?;
    for (arquivo,) in arquivos {
        let _ = tokio::fs::remove_file(arquivo).await;
    }
    sqlx::query("DELETE FROM legendas_ptbr WHERE item_id NOT IN (SELECT id FROM items)")
        .execute(pool)
        .await?;
    let manuais: Vec<(String,)> = sqlx::query_as(
        "DELETE FROM legendas_manuais WHERE item_id NOT IN (SELECT id FROM items)
         RETURNING arquivo",
    )
    .fetch_all(pool)
    .await?;
    for (arquivo,) in manuais {
        let _ = tokio::fs::remove_file(arquivo).await;
    }
    Ok(())
}

#[derive(sqlx::FromRow)]
struct Pendente {
    id: String,
    path: String,
    media_type: String,
    tmdb_filme: Option<i64>,
    tmdb_serie: Option<i64>,
    season_number: Option<i32>,
    episode_number: Option<i32>,
    streams_json: Option<String>,
}

async fn listar_pendentes(pool: &DbPool) -> Result<Vec<Pendente>, sqlx::Error> {
    let agora = agora();
    let pendentes: Vec<Pendente> = sqlx::query_as(
        "SELECT i.id, i.path, i.media_type, i.tmdb_id AS tmdb_filme, s.tmdb_id AS tmdb_serie,
                i.season_number, i.episode_number, i.streams_json
         FROM items i
         LEFT JOIN series s ON s.id = i.series_id
         LEFT JOIN legendas_ptbr l ON l.item_id = i.id
         WHERE i.media_type IN ('Movie', 'Episode') AND i.subtitle_path IS NULL
           AND i.streams_json IS NOT NULL
           AND NOT EXISTS (SELECT 1 FROM legendas_manuais m
                           WHERE m.item_id = i.id AND m.idioma = 'pt-br')
           AND (l.item_id IS NULL
                OR (l.situacao = 'sem_resultado' AND l.consultado_em < ?)
                OR (l.situacao = 'erro' AND l.consultado_em < ?))
         ORDER BY i.created_at DESC, i.id",
    )
    .bind(agora - REPETIR_SEM_RESULTADO)
    .bind(agora - REPETIR_ERRO)
    .fetch_all(pool)
    .await?;
    Ok(pendentes
        .into_iter()
        .filter(|p| !tem_portugues_embutido(p.streams_json.as_deref()))
        .take(BUSCAS_POR_CICLO)
        .collect())
}

/// TMDB, temporada, episódio e hash do arquivo do item.
async fn alvo_de(p: &Pendente) -> Alvo {
    let video = PathBuf::from(&p.path);
    let hash = tokio::task::spawn_blocking(move || hash_do_arquivo(&video))
        .await
        .ok()
        .and_then(Result::ok)
        .flatten();
    let episodio = p.media_type == "Episode";
    Alvo {
        tmdb_filme: (!episodio).then_some(p.tmdb_filme).flatten(),
        tmdb_serie: episodio.then_some(p.tmdb_serie).flatten(),
        temporada: p.season_number,
        episodio: p.episode_number,
        hash,
    }
}

/// Busca e baixa a legenda de um item. `Ok(true)` quando baixou.
async fn processar(
    pool: &DbPool,
    dados: &Path,
    c: &Credenciais,
    sessao: &Sessao,
    p: &Pendente,
) -> Result<bool, Erro> {
    let banco = |e: sqlx::Error| Erro::SemRede(e.to_string());
    let video = PathBuf::from(&p.path);
    // A legenda já está ao lado do vídeo (baixada antes, ou colocada à mão depois do último scan).
    if let Some(ao_lado) = caminho_ao_lado(&video).filter(|a| a.is_file()) {
        anexar(pool, &p.id, &ao_lado, false).await.map_err(banco)?;
        return Ok(false);
    }
    let Some((parametros, tem_tmdb)) = alvo_de(p).await.parametros() else {
        registrar(pool, &p.id, "sem_resultado", None)
            .await
            .map_err(banco)?;
        return Ok(false);
    };
    let consulta: Vec<String> = parametros.iter().map(|(k, v)| format!("{k}={v}")).collect();
    let busca = cliente()?
        .get(format!("{}/subtitles?{}", sessao.base, consulta.join("&")))
        .header("Api-Key", &c.chave)
        .header("Accept", "application/json");
    let opcoes = ler_busca(&pedir_json(busca).await?);
    let Some(opcao) = escolher(&opcoes, !tem_tmdb) else {
        registrar(pool, &p.id, "sem_resultado", None)
            .await
            .map_err(banco)?;
        return Ok(false);
    };

    let mut pedido = cliente()?
        .post(format!("{}/download", sessao.base))
        .header("Api-Key", &c.chave)
        .header("Accept", "application/json")
        .json(&json!({ "file_id": opcao.arquivo }));
    if let Some(token) = &sessao.token {
        pedido = pedido.bearer_auth(token);
    }
    let resposta = pedir_json(pedido).await?;
    if resposta
        .get("remaining")
        .and_then(Value::as_i64)
        .is_some_and(|r| r <= 0)
    {
        // Este download ainda valeu; os próximos esperam a cota renovar.
        pausar_ate_amanha();
    }
    let Some(link) = resposta.get("link").and_then(Value::as_str) else {
        registrar(pool, &p.id, "erro", None).await.map_err(banco)?;
        return Ok(false);
    };
    let bytes = enviar(cliente()?.get(link))
        .await?
        .bytes()
        .await
        .map_err(|e| Erro::SemRede(e.to_string()))?;
    let texto = para_utf8(&bytes);
    if bytes.len() > MAX_LEGENDA || !texto.contains("-->") {
        registrar(pool, &p.id, "erro", None).await.map_err(banco)?;
        return Ok(false);
    }
    let Some((destino, em_dados)) = gravar(&video, dados, &p.id, &texto).await else {
        warn!(
            "{}",
            tf!(
                "OpenSubtitles: não foi possível gravar a legenda de {}",
                "OpenSubtitles: could not save the subtitle for {}",
                p.path,
            )
        );
        registrar(pool, &p.id, "erro", None).await.map_err(banco)?;
        return Ok(false);
    };
    anexar(pool, &p.id, &destino, em_dados)
        .await
        .map_err(banco)?;
    info!(
        "{}",
        tf!(
            "OpenSubtitles: legenda pt-BR salva em {}",
            "OpenSubtitles: pt-BR subtitle saved to {}",
            destino.display(),
        )
    );
    Ok(true)
}

/// Baixa as legendas pt-BR que faltam. Chamada depois de cada varredura; não faz nada se o recurso
/// estiver desligado.
pub async fn baixar_pendentes(pool: &DbPool, dados: &Path) {
    baixar_pendentes_com_recursos(pool, dados, &crate::recursos::Recursos::new(false)).await;
}

pub async fn baixar_pendentes_com_recursos(pool: &DbPool, dados: &Path, recursos: &crate::recursos::Recursos) {
    if let Some(c) = Credenciais::atuais() {
        baixar_pendentes_com(pool, dados, &c, recursos).await;
    }
}

async fn baixar_pendentes_com(pool: &DbPool, dados: &Path, c: &Credenciais, recursos: &crate::recursos::Recursos) {
    recursos.esperar_ocioso().await;
    if agora() < PAUSADO_ATE.load(Ordering::Relaxed) {
        return;
    }
    if let Err(e) = limpar_orfas(pool).await {
        warn!(
            "{}",
            tf!(
                "OpenSubtitles: falha ao limpar o registro: {e}",
                "OpenSubtitles: failed to clean up: {e}"
            )
        );
    }
    let pendentes = match listar_pendentes(pool).await {
        Ok(p) if !p.is_empty() => p,
        Ok(_) => return,
        Err(e) => {
            warn!(
                "{}",
                tf!(
                    "OpenSubtitles: falha ao listar os itens sem legenda: {e}",
                    "OpenSubtitles: failed to list items without subtitles: {e}",
                )
            );
            return;
        }
    };
    let sessao = match sessao(c).await {
        Ok(s) => s,
        Err(e) => {
            if matches!(e, Erro::Recusado(_)) {
                PAUSADO_ATE.store(agora() + PAUSA_RECUSADO, Ordering::Relaxed);
            }
            warn!(
                "{}",
                tf!(
                    "OpenSubtitles: login falhou ({e:?}); confira o usuário e a senha.",
                    "OpenSubtitles: login failed ({e:?}); check the username and password.",
                )
            );
            return;
        }
    };
    info!(
        "{}",
        tf!(
            "OpenSubtitles: buscando legendas pt-BR para {} itens...",
            "OpenSubtitles: looking for pt-BR subtitles for {} items...",
            pendentes.len(),
        )
    );
    let mut baixadas = 0;
    for (n, p) in pendentes.iter().enumerate() {
        if agora() < PAUSADO_ATE.load(Ordering::Relaxed) {
            break;
        }
        if n > 0 {
            tokio::time::sleep(ESPERA_ENTRE_ITENS).await;
        }
        recursos.esperar_ocioso().await;
        match processar(pool, dados, c, &sessao, p).await {
            Ok(baixou) => baixadas += usize::from(baixou),
            Err(Erro::Cota) => {
                pausar_ate_amanha();
                warn!(
                    "{}",
                    t!(
                        "OpenSubtitles: a cota de downloads do dia acabou; \
                         a busca volta depois da meia-noite (UTC).",
                        "OpenSubtitles: the daily download quota is used up; \
                         searching resumes after midnight (UTC).",
                    )
                );
                break;
            }
            Err(Erro::Limite) => {
                warn!(
                    "{}",
                    t!(
                        "OpenSubtitles: pedidos demais; o resto fica para a próxima varredura.",
                        "OpenSubtitles: too many requests; the rest waits for the next scan.",
                    )
                );
                break;
            }
            Err(Erro::Recusado(s)) => {
                esquecer_sessao();
                PAUSADO_ATE.store(agora() + PAUSA_RECUSADO, Ordering::Relaxed);
                warn!(
                    "{}",
                    tf!(
                        "OpenSubtitles: HTTP {s}; \
                         confira RUSTYFIN_OPENSUBTITLES_API_KEY e a conta.",
                        "OpenSubtitles: HTTP {s}; \
                         check RUSTYFIN_OPENSUBTITLES_API_KEY and the account.",
                    )
                );
                break;
            }
            Err(Erro::SemRede(e)) => {
                warn!(
                    "{}",
                    tf!(
                        "OpenSubtitles: sem conexão, tentando na próxima varredura ({e})",
                        "OpenSubtitles: no connection, retrying on the next scan ({e})",
                    )
                );
                break;
            }
            Err(Erro::Status(s)) => {
                warn!(
                    "{}",
                    tf!(
                        "OpenSubtitles: HTTP {s} para {}",
                        "OpenSubtitles: HTTP {s} for {}",
                        p.path,
                    )
                );
                let _ = registrar(pool, &p.id, "erro", None).await;
            }
        }
    }
    if baixadas > 0 {
        crate::api::facets::invalidar();
        info!(
            "{}",
            tf!(
                "OpenSubtitles: {baixadas} legendas pt-BR baixadas.",
                "OpenSubtitles: {baixadas} pt-BR subtitles downloaded.",
            )
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn hash_soma_o_tamanho_com_o_comeco_e_o_fim() {
        let dir = std::env::temp_dir().join(format!("rustyfin-oshash-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // Só zeros: o hash é o próprio tamanho.
        let zeros = dir.join("zeros.bin");
        std::fs::write(&zeros, vec![0_u8; 128 * 1024]).unwrap();
        assert_eq!(
            hash_do_arquivo(&zeros).unwrap().as_deref(),
            Some("0000000000020000")
        );
        // Uma palavra 1 no começo e outra no fim, com o meio ignorado.
        let mut dados = vec![0_u8; 200 * 1024];
        dados[0] = 1;
        let fim = dados.len() - 8;
        dados[fim] = 1;
        dados[100 * 1024] = 0xFF;
        let marcado = dir.join("marcado.bin");
        std::fs::write(&marcado, &dados).unwrap();
        assert_eq!(
            hash_do_arquivo(&marcado).unwrap(),
            Some(format!("{:016x}", 200 * 1024 + 2))
        );
        // Pequeno demais para o hash.
        let pequeno = dir.join("pequeno.bin");
        std::fs::write(&pequeno, b"x").unwrap();
        assert_eq!(hash_do_arquivo(&pequeno).unwrap(), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn parametros_em_ordem_e_hash_obrigatorio_sem_tmdb() {
        let episodio = Alvo {
            tmdb_serie: Some(30_984),
            temporada: Some(1),
            episodio: Some(21),
            hash: Some("ABCDEF0123456789".into()),
            ..Alvo::default()
        };
        let (p, tem_tmdb) = episodio.parametros().unwrap();
        let chaves: Vec<_> = p.iter().map(|(k, _)| *k).collect();
        assert_eq!(
            chaves,
            [
                "episode_number",
                "languages",
                "moviehash",
                "parent_tmdb_id",
                "season_number"
            ]
        );
        assert!(p.contains(&("moviehash", "abcdef0123456789".into())) && tem_tmdb);
        let filme = Alvo {
            tmdb_filme: Some(27_205),
            ..Alvo::default()
        };
        assert_eq!(
            filme.parametros().unwrap().0,
            [("languages", "pt-br".into()), ("tmdb_id", "27205".into())]
        );
        // Sem TMDB, só pelo hash; sem nenhum dos dois, não há busca.
        let so_hash = Alvo {
            hash: Some("1".into()),
            ..Alvo::default()
        };
        assert!(!so_hash.parametros().unwrap().1);
        assert!(Alvo::default().parametros().is_none());
    }

    fn resultado(id: i64, idioma: &str, extra: &Value) -> Value {
        let mut a =
            json!({ "language": idioma, "download_count": 10, "files": [{ "file_id": id }] });
        if let (Some(a), Some(extra)) = (a.as_object_mut(), extra.as_object()) {
            a.extend(extra.clone());
        }
        json!({ "attributes": a })
    }

    #[test]
    fn escolhe_a_do_arquivo_e_descarta_traducoes_automaticas() {
        let busca = json!({ "data": [
            resultado(1, "pt-BR", &json!({ "download_count": 900 })),
            resultado(2, "pt-BR", &json!({ "moviehash_match": true, "download_count": 5 })),
            resultado(3, "pt-BR", &json!({ "machine_translated": true, "moviehash_match": true })),
            resultado(4, "pt-PT", &json!({ "moviehash_match": true })),
            resultado(5, "pt-BR", &json!({ "foreign_parts_only": true })),
            resultado(6, "pt-BR", &json!({ "ai_translated": true })),
        ] });
        let opcoes = ler_busca(&busca);
        assert_eq!(opcoes.iter().map(|o| o.arquivo).collect::<Vec<_>>(), [1, 2]);
        assert_eq!(escolher(&opcoes, false).map(|o| o.arquivo), Some(2));
        // Sem hash que bata, a mais baixada; sem TMDB, nenhuma.
        let sem_hash: Vec<_> = opcoes.into_iter().filter(|o| !o.hash_bate).collect();
        assert_eq!(escolher(&sem_hash, false).map(|o| o.arquivo), Some(1));
        assert_eq!(escolher(&sem_hash, true), None);
    }

    #[test]
    fn converte_windows_1252_e_bom() {
        assert_eq!(para_utf8(b"Ol\xe1, \x93a\xe7\xe3o\x94"), "Olá, “ação”");
        assert_eq!(para_utf8("\u{feff}já".as_bytes()), "já");
        assert_eq!(para_utf8("é".as_bytes()), "é");
        assert_eq!(para_utf8(&[0xFF, 0xFE, b'o', 0, b'k', 0]), "ok");
    }

    #[test]
    fn so_legenda_completa_em_portugues_conta_como_embutida() {
        let faixa = |idioma: &str, forcada: bool| {
            json!({ "Codec": "subrip", "Language": idioma, "Type": "Subtitle", "Index": 2,
                    "IsDefault": false, "IsForced": forcada })
        };
        let json = |f: Value| Some(json!([f]).to_string());
        assert!(tem_portugues_embutido(json(faixa("por", false)).as_deref()));
        assert!(!tem_portugues_embutido(json(faixa("por", true)).as_deref()));
        assert!(!tem_portugues_embutido(
            json(faixa("eng", false)).as_deref()
        ));
        assert!(!tem_portugues_embutido(Some("[]")));
    }

    /// Servidor HTTP mínimo da API: login, busca, pedido de download e o arquivo. Guarda a primeira
    /// linha e os cabeçalhos de cada pedido.
    async fn servidor(srt: &'static [u8]) -> (String, Arc<Mutex<Vec<String>>>) {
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
                let (registro, link) = (registro.clone(), link.clone());
                tokio::spawn(async move {
                    let mut buf = vec![0_u8; 16384];
                    let n = s.read(&mut buf).await.unwrap_or(0);
                    let pedido = String::from_utf8_lossy(&buf[..n]).into_owned();
                    registro.lock().unwrap().push(pedido.clone());
                    let (tipo, corpo) = if pedido.starts_with("POST /login") {
                        (
                            "application/json",
                            json!({ "token": "jwt", "base_url": "outro.host" })
                                .to_string()
                                .into_bytes(),
                        )
                    } else if pedido.starts_with("GET /subtitles") {
                        let busca = json!({ "data": [
                            resultado(7, "pt-BR", &json!({ "download_count": 3 })),
                            resultado(8, "pt-BR", &json!({ "moviehash_match": true })),
                        ] });
                        ("application/json", busca.to_string().into_bytes())
                    } else if pedido.starts_with("POST /download") {
                        (
                            "application/json",
                            json!({ "link": link, "remaining": 19 })
                                .to_string()
                                .into_bytes(),
                        )
                    } else {
                        ("application/x-subrip", srt.to_vec())
                    };
                    let cabecalho = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: {tipo}\r\nContent-Length: {}\r\n\
                         Connection: close\r\n\r\n",
                        corpo.len()
                    );
                    let _ = s.write_all(cabecalho.as_bytes()).await;
                    let _ = s.write_all(&corpo).await;
                });
            }
        });
        (base, pedidos)
    }

    #[tokio::test]
    async fn baixa_a_legenda_ptbr_ao_lado_do_episodio_sem_legenda() {
        let base =
            std::env::temp_dir().join(format!("rustyfin-opensubtitles-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let midia = base.join("Bleach (2004)").join("Season 01");
        std::fs::create_dir_all(&midia).unwrap();
        let pool = crate::db::init_db(&format!(
            "sqlite://{}?mode=rwc",
            base.join("t.db").to_string_lossy().replace('\\', "/")
        ))
        .await
        .unwrap();

        let video = midia.join("Bleach - S01E021.mkv");
        std::fs::write(&video, vec![1_u8; 256 * 1024]).unwrap();
        let com_embutida = midia.join("Bleach - S01E022.mkv");
        std::fs::write(&com_embutida, b"x").unwrap();
        let embutida =
            json!([{ "Codec": "subrip", "Language": "por", "Type": "Subtitle", "Index": 2,
                                "IsDefault": false }])
            .to_string();
        for (id, caminho, ep, faixas) in [
            ("e21", &video, 21, "[]"),
            ("e22", &com_embutida, 22, embutida.as_str()),
        ] {
            sqlx::query(
                "INSERT INTO items (id, name, path, media_type, series_id, series_name,
                    season_number, episode_number, streams_json)
                 VALUES (?, 'Bleach', ?, 'Episode', 's-bleach', 'Bleach', 1, ?, ?)",
            )
            .bind(id)
            .bind(caminho.to_string_lossy().as_ref())
            .bind(ep)
            .bind(faixas)
            .execute(&pool)
            .await
            .unwrap();
        }
        sqlx::query("INSERT INTO series (id, tmdb_id) VALUES ('s-bleach', 30984)")
            .execute(&pool)
            .await
            .unwrap();

        let (url, pedidos) = servidor(b"1\r\n00:00:01,000 --> 00:00:02,000\r\nN\xe3o!\r\n").await;
        let c = Credenciais {
            chave: "chave".into(),
            usuario: Some("jack".into()),
            senha: Some("s".into()),
            url,
        };
        baixar_pendentes_com(&pool, &base.join("cache"), &c, &crate::recursos::Recursos::new(false)).await;

        let ao_lado = midia.join("Bleach - S01E021.pt-BR.srt");
        assert_eq!(
            std::fs::read_to_string(&ao_lado).unwrap(),
            "1\r\n00:00:01,000 --> 00:00:02,000\r\nNão!\r\n"
        );
        let (legenda, situacao, arquivo): (Option<String>, String, Option<String>) =
            sqlx::query_as(
                "SELECT i.subtitle_path, l.situacao, l.arquivo
             FROM items i JOIN legendas_ptbr l ON l.item_id = i.id WHERE i.id = 'e21'",
            )
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(legenda.as_deref(), Some(ao_lado.to_string_lossy().as_ref()));
        assert_eq!((situacao.as_str(), arquivo), ("baixada", None));
        // O episódio com português embutido não é consultado.
        let outro: Option<(String,)> =
            sqlx::query_as("SELECT situacao FROM legendas_ptbr WHERE item_id = 'e22'")
                .fetch_optional(&pool)
                .await
                .unwrap();
        assert!(outro.is_none());

        let pedidos = pedidos.lock().unwrap().clone();
        let busca = pedidos
            .iter()
            .find(|p| p.starts_with("GET /subtitles"))
            .unwrap();
        let hash = hash_do_arquivo(&video).unwrap().unwrap();
        assert!(busca.starts_with(&format!(
            "GET /subtitles?episode_number=21&languages=pt-br&moviehash={hash}\
             &parent_tmdb_id=30984&season_number=1 "
        )));
        assert!(busca.to_lowercase().contains("api-key: chave") && busca.contains("Rustyfin v"));
        let download = pedidos
            .iter()
            .find(|p| p.starts_with("POST /download"))
            .unwrap();
        // O arquivo do hash que bate (8), com o token do login.
        assert!(
            download.contains("\"file_id\":8")
                && download
                    .to_lowercase()
                    .contains("authorization: bearer jwt")
        );
        assert_eq!(
            pedidos
                .iter()
                .filter(|p| p.starts_with("GET /subtitles"))
                .count(),
            1
        );

        pool.close().await;
        let _ = std::fs::remove_dir_all(&base);
    }
}
