use crate::{
    db::DbPool,
    parser::{self, Kind},
    recursos::Recursos,
};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    fs::{File, Metadata},
    io::{self, Read},
    path::Path,
    time::UNIX_EPOCH,
};
use tracing::{info, warn};

#[derive(sqlx::FromRow)]
struct Catalogado {
    id: String,
    path: String,
    size_bytes: i64,
    content_sha256: Option<Vec<u8>>,
    content_mtime: Option<String>,
}

struct Assinatura {
    sha256: Vec<u8>,
    mtime: String,
    tamanho: i64,
}

/// O que a varredura descobriu sobre a identidade dos arquivos. Tudo é resolvido sozinho, sem fila de revisão:
/// - `movimentos`: o mesmo conteúdo apareceu num único caminho novo; o item (ID, progresso e favoritos) vai junto;
/// - `edicoes`: o arquivo sumiu e surgiu um único candidato com o mesmo título e outro conteúdo (uma edição renomeada),
///   para um item com histórico; o item vai junto, com os marcadores de assistido e favorito, e sem a posição, que
///   não vale para outra edição;
/// - `trocas`: o conteúdo mudou no mesmo caminho; o item fica, e a posição de retomada é zerada pelo mesmo motivo.
///
/// Cópias e correspondências ambíguas não transferem nada: cada item segue com o seu histórico.
pub(super) struct Verificacao {
    recalculadas: HashMap<String, Assinatura>,
    movimentos: Vec<(String, String, String)>,
    edicoes: Vec<(String, String, String)>,
    trocas: Vec<String>,
    pub(super) completa: bool,
}

fn estado(metadados: &Metadata) -> io::Result<(String, i64)> {
    let instante = metadados
        .modified()?
        .duration_since(UNIX_EPOCH)
        .map_err(io::Error::other)?;
    let tamanho = i64::try_from(metadados.len()).map_err(io::Error::other)?;
    Ok((instante.as_nanos().to_string(), tamanho))
}

fn assinar(
    caminho: &Path,
    mtime: String,
    tamanho: i64,
    buffer: &mut [u8],
    recursos: Option<&Recursos>,
) -> io::Result<Assinatura> {
    let mut arquivo = File::open(caminho)?;
    let mut hash = Sha256::new();
    loop {
        if recursos.is_some_and(Recursos::ocupado_local) {
            return Err(io::Error::from(io::ErrorKind::Interrupted));
        }
        let lidos = arquivo.read(buffer)?;
        if lidos == 0 {
            break;
        }
        hash.update(&buffer[..lidos]);
    }
    let atual = estado(&std::fs::metadata(caminho)?)?;
    if atual != (mtime.clone(), tamanho) || estado(&arquivo.metadata()?)? != atual {
        return Err(io::Error::other(t!(
            "O arquivo mudou durante a leitura",
            "The file changed while being read",
        )));
    }
    Ok(Assinatura {
        sha256: hash.finalize().to_vec(),
        mtime,
        tamanho,
    })
}

fn verificar(caminhos: &[String], catalogo: Vec<Catalogado>, com_historico: &HashSet<String>) -> Verificacao {
    let catalogo: HashMap<_, _> = catalogo
        .into_iter()
        .map(|item| (item.path.clone(), item))
        .collect();
    let mut por_assinatura: HashMap<Vec<u8>, Vec<&str>> = HashMap::new();
    let mut recalculadas = HashMap::new();
    let mut completa = true;
    let mut buffer = vec![0; 256 * 1024];

    // Arquivos do catálogo que sumiram: só eles podem ter sido movidos ou editados.
    let vistos: HashSet<_> = caminhos.iter().map(String::as_str).collect();
    let mut ausentes: HashMap<&[u8], Vec<&Catalogado>> = HashMap::new();
    for item in catalogo.values() {
        if vistos.contains(item.path.as_str()) {
            continue;
        }
        // Sem hash (adiado pela varredura e ainda não calculado), o item não casa por conteúdo: entra com a
        // chave vazia e só pode ser oferecido na revisão do acervo, pelo nome, nunca movido sozinho.
        let hash = item.content_sha256.as_deref().unwrap_or_default();
        match Path::new(&item.path).try_exists() {
            Ok(false) => ausentes.entry(hash).or_default().push(item),
            Ok(true) => {}
            Err(e) => {
                completa = false;
                warn!("{}", tf!(
                    "Não foi possível verificar o caminho anterior {}: {e}",
                    "Could not check the previous path {}: {e}",
                    item.path
                ));
            }
        }
    }
    let tamanhos_ausentes: HashSet<i64> = ausentes.values().flatten().map(|i| i.size_bytes).collect();
    let chaves_ausentes: HashSet<Chave> = ausentes.values().flatten().map(|i| chave(&i.path).0).collect();

    // O hash do arquivo inteiro custa uma leitura completa (30 GB levavam ~5 min). Só é calculado aqui quando
    // serve para decidir algo agora: um arquivo alterado que já tinha hash (substituição) ou um arquivo novo que
    // pode ser o destino de um movimento (mesmo tamanho ou mesmo nome que um ausente). Os demais ficam sem hash
    // e o `completar_pendentes` os preenche em segundo plano, sem atrasar a biblioteca.
    for caminho in caminhos {
        let path = Path::new(caminho);
        let leitura = (|| {
            let (mtime, tamanho) = estado(&std::fs::metadata(path)?)?;
            let precisa = if let Some(item) = catalogo.get(caminho) {
                if item.size_bytes == tamanho && item.content_mtime.as_deref() == Some(&mtime)
                    && let Some(hash) = &item.content_sha256 {
                        return Ok(Some(hash.clone()));
                    }
                // Sem hash anterior e com o tamanho diferente do catalogado, o arquivo foi trocado antes de a assinatura em
                // segundo plano chegar: se alguém já assistiu ou favoritou, o conteúdo novo é lido agora para a troca virar
                // uma revisão em vez de herdar o histórico em silêncio.
                item.content_sha256.is_some() || (com_historico.contains(&item.id) && item.size_bytes != tamanho)
            } else {
                tamanhos_ausentes.contains(&tamanho) || chaves_ausentes.contains(&chave(caminho).0)
            };
            if !precisa {
                return Ok(None);
            }
            let assinatura = assinar(path, mtime, tamanho, &mut buffer, None)?;
            let hash = assinatura.sha256.clone();
            recalculadas.insert(caminho.clone(), assinatura);
            Ok::<_, io::Error>(Some(hash))
        })();
        match leitura {
            Ok(Some(hash)) => por_assinatura.entry(hash).or_default().push(caminho),
            Ok(None) => {}
            Err(e) => {
                completa = false;
                warn!("{}", tf!(
                    "Não foi possível identificar {} pelo conteúdo: {e}",
                    "Could not identify {} by its content: {e}",
                    path.display()
                ));
            }
        }
    }

    let movimentos: Vec<_> = ausentes
        .iter()
        .filter_map(|(hash, origens)| {
            let [origem] = origens.as_slice() else {
                return None;
            };
            let [destino] = por_assinatura.get(*hash)?.as_slice() else {
                return None;
            };
            if catalogo.contains_key(*destino) {
                // Uma cópia já conhecida pode ser escolhida manualmente na revisão.
                return None;
            }
            Some((
                origem.id.clone(),
                origem.path.clone(),
                (*destino).to_owned(),
            ))
        })
        .collect();
    for caminhos in por_assinatura.values_mut().filter(|c| c.len() > 1) {
        caminhos.sort_unstable();
    }
    let (edicoes, trocas) = classificar(
        &catalogo,
        &recalculadas,
        &ausentes,
        &por_assinatura,
        &movimentos,
        com_historico,
    );
    Verificacao {
        recalculadas,
        movimentos,
        edicoes,
        trocas,
        completa,
    }
}

#[derive(PartialEq, Eq, Hash)]
enum Chave {
    Filme(String),
    Episodio(String, i32, i32),
}

fn chave(caminho: &str) -> (Chave, Option<i32>) {
    let parsed = parser::parse_path(Path::new(caminho));
    let chave = match parsed.kind {
        Kind::Movie => Chave::Filme(parsed.title.to_lowercase()),
        Kind::Episode {
            series,
            season,
            episode,
        } => Chave::Episodio(series.to_lowercase(), season, episode),
    };
    (chave, parsed.year)
}

type Reassociacao = (String, String, String);

/// Separa o que mudou de conteúdo no mesmo caminho (`trocas`) das edições renomeadas (`edicoes`).
fn classificar(
    catalogo: &HashMap<String, Catalogado>,
    recalculadas: &HashMap<String, Assinatura>,
    ausentes: &HashMap<&[u8], Vec<&Catalogado>>,
    por_assinatura: &HashMap<Vec<u8>, Vec<&str>>,
    movimentos: &[Reassociacao],
    com_historico: &HashSet<String>,
) -> (Vec<Reassociacao>, Vec<String>) {
    let mut novos = HashMap::<Chave, Vec<(&str, Option<i32>)>>::new();
    let mut trocas = Vec::new();
    for (caminho, assinatura) in recalculadas {
        if let Some(item) = catalogo.get(caminho) {
            let trocado = match &item.content_sha256 {
                Some(hash) => *hash != assinatura.sha256,
                // Ainda sem hash: só o tamanho diferente do catalogado prova a troca, e só importa se há histórico.
                None => com_historico.contains(&item.id) && item.size_bytes != assinatura.tamanho,
            };
            if trocado {
                trocas.push(item.id.clone());
            }
        } else {
            let (chave, ano) = chave(caminho);
            novos.entry(chave).or_default().push((caminho, ano));
        }
    }

    let movidos: HashSet<_> = movimentos.iter().map(|(id, _, _)| id.as_str()).collect();
    let mut candidatos: Vec<(&Catalogado, &str)> = Vec::new();
    for (hash, origens) in ausentes {
        // O mesmo conteúdo em outros caminhos (cópias) é ambíguo: nenhum histórico muda de dono sozinho.
        if por_assinatura.contains_key(*hash) {
            continue;
        }
        for item in origens {
            if movidos.contains(item.id.as_str()) || !com_historico.contains(&item.id) {
                continue;
            }
            let (chave, ano) = chave(&item.path);
            let destinos: Vec<&str> = novos
                .get(&chave)
                .into_iter()
                .flatten()
                .filter(|(_, outro)| ano.is_none() || outro.is_none() || ano == *outro)
                .map(|(caminho, _)| *caminho)
                .collect();
            if let [destino] = destinos.as_slice() {
                candidatos.push((item, destino));
            }
        }
    }
    // Um destino só recebe o histórico de um item.
    let mut por_destino: HashMap<&str, usize> = HashMap::new();
    for (_, destino) in &candidatos {
        *por_destino.entry(destino).or_default() += 1;
    }
    let mut edicoes: Vec<Reassociacao> = candidatos
        .into_iter()
        .filter(|(_, destino)| por_destino[destino] == 1)
        .map(|(item, destino)| (item.id.clone(), item.path.clone(), destino.to_owned()))
        .collect();
    edicoes.sort_unstable();
    trocas.sort_unstable();
    (edicoes, trocas)
}

/// Hashes que a varredura deixou para depois (arquivos novos sem relação com algum ausente), calculados um por vez,
/// em segundo plano (quem chama garante que só um preenchimento roda por vez).
pub(super) async fn completar_pendentes(pool: &DbPool, recursos: &Recursos) {
    let pendentes: Vec<(String, i64)> =
        sqlx::query_as("SELECT path, size_bytes FROM items WHERE content_sha256 IS NULL ORDER BY size_bytes")
            .fetch_all(pool)
            .await
            .unwrap_or_default();
    if !pendentes.is_empty() {
        info!("{}", tf!(
            "Calculando a assinatura de {} arquivos em segundo plano...",
            "Computing the fingerprint of {} files in the background...",
            pendentes.len()
        ));
    }
    for (caminho, tamanho) in pendentes {
        let Some(_vaga) = recursos.vaga_fundo().await else { return };
        let alvo = caminho.clone();
        let prioridade = recursos.clone();
        let resultado = tokio::task::spawn_blocking(move || {
            let (mtime, tam) = estado(&std::fs::metadata(&alvo)?)?;
            if tam != tamanho {
                return Err(io::Error::other(t!(
                    "O tamanho mudou desde a varredura",
                    "The size changed since the scan",
                )));
            }
            let mut buffer = vec![0; 256 * 1024];
            assinar(Path::new(&alvo), mtime, tam, &mut buffer, Some(&prioridade))
        })
        .await;
        match resultado {
            Ok(Ok(a)) => {
                let _ = sqlx::query("UPDATE items SET content_sha256 = ?, content_mtime = ? WHERE path = ? AND size_bytes = ?")
                    .bind(a.sha256)
                    .bind(a.mtime)
                    .bind(&caminho)
                    .bind(a.tamanho)
                    .execute(pool)
                    .await;
            }
            Ok(Err(e)) if e.kind() == io::ErrorKind::Interrupted => {
                // Assinatura parcial não é salva; retoma no próximo ciclo.
            }
            Ok(Err(e)) => warn!("{}", tf!(
                "Assinatura adiada de {caminho} não calculada: {e}",
                "Deferred fingerprint of {caminho} not computed: {e}"
            )),
            Err(_) => {}
        }
    }
}

pub(super) async fn preparar(
    pool: &DbPool,
    caminhos: Vec<String>,
) -> Result<Verificacao, Box<dyn std::error::Error + Send + Sync>> {
    let catalogo =
        sqlx::query_as("SELECT id, path, size_bytes, content_sha256, content_mtime FROM items")
            .fetch_all(pool)
            .await?;
    // Itens que alguém já assistiu, favoritou ou parou no meio: são os que têm histórico a proteger numa troca.
    let com_historico: HashSet<String> = sqlx::query_scalar(
        "SELECT DISTINCT item_id FROM playback_state WHERE is_played = 1 OR is_favorite = 1 OR position_ticks > 0",
    )
    .fetch_all(pool)
    .await?
    .into_iter()
    .collect();
    Ok(tokio::task::spawn_blocking(move || verificar(&caminhos, catalogo, &com_historico)).await?)
}

impl Verificacao {
    /// Reassocia os itens (movidos e edições renomeadas) e zera a retomada do que teve o conteúdo trocado.
    pub(super) async fn mover(
        &self,
        pool: &DbPool,
        bibliotecas: &HashMap<String, Option<String>>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        if self.movimentos.is_empty() && self.edicoes.is_empty() && self.trocas.is_empty() {
            return Ok(());
        }
        for (_, origem, destino) in self.movimentos.iter().chain(&self.edicoes) {
            let assinatura = self
                .recalculadas
                .get(destino)
                .ok_or_else(|| io::Error::other(t!(
                    "Assinatura do destino ausente",
                    "Destination fingerprint missing",
                )))?;
            let metadados = tokio::fs::metadata(destino).await?;
            let (mtime, tamanho) = estado(&metadados)?;
            if mtime != assinatura.mtime
                || tamanho != assinatura.tamanho
                || tokio::fs::try_exists(origem).await?
            {
                return Err(io::Error::other(t!(
                    "Origem ou destino mudou durante a varredura",
                    "Source or destination changed during the scan"
                ))
                .into());
            }
        }
        let mut tx = pool.begin().await?;
        for (id, origem, destino) in self.movimentos.iter().chain(&self.edicoes) {
            sqlx::query(
                "UPDATE items SET path = ?, library_id = ?, poster_path = NULL, backdrop_path = NULL,                  subtitle_path = NULL, series_poster_path = NULL, series_backdrop_path = NULL,                  season_poster_path = NULL, probed = 0, content_mtime = NULL                  WHERE id = ? AND path = ?",
            )
            .bind(destino)
            .bind(bibliotecas.get(destino).and_then(Option::as_deref))
            .bind(id)
            .bind(origem)
            .execute(&mut *tx).await?;
        }
        // Outra edição ou outro conteúdo: o tempo de retomada guardado não vale mais. Assistido e favorito ficam.
        for (id, _, destino) in &self.edicoes {
            sqlx::query("UPDATE items SET content_sha256 = NULL WHERE id = ? AND path = ?")
                .bind(id)
                .bind(destino)
                .execute(&mut *tx).await?;
        }
        let zerar = self.edicoes.iter().map(|(id, _, _)| id).chain(&self.trocas);
        for id in zerar {
            sqlx::query("UPDATE playback_state SET position_ticks = 0 WHERE item_id = ? AND position_ticks > 0")
                .bind(id)
                .execute(&mut *tx).await?;
        }
        tx.commit().await?;
        for (_, origem, destino) in &self.movimentos {
            info!("{}", tf!(
                "Arquivo movido: {origem} → {destino}",
                "File moved: {origem} → {destino}",
            ));
        }
        for (_, origem, destino) in &self.edicoes {
            info!("{}", tf!(
                "Edição renomeada, histórico mantido (sem a posição): {origem} → {destino}",
                "Edition renamed, history kept (without the position): {origem} → {destino}"
            ));
        }
        for id in &self.trocas {
            info!("{}", tf!(
                "Conteúdo trocado no mesmo caminho: a posição de retomada de {id} foi zerada",
                "Content replaced at the same path: the resume position of {id} was reset"
            ));
        }
        Ok(())
    }

    pub(super) async fn salvar(self, pool: &DbPool) -> Result<(), sqlx::Error> {
        if self.recalculadas.is_empty() {
            return Ok(());
        }
        let mut tx = pool.begin().await?;
        for (caminho, assinatura) in self.recalculadas {
            sqlx::query(
                "UPDATE items SET content_sha256 = ?, content_mtime = ?                  WHERE path = ? AND size_bytes = ?",
            )
            .bind(assinatura.sha256).bind(assinatura.mtime).bind(caminho).bind(assinatura.tamanho)
            .execute(&mut *tx).await?;
        }
        tx.commit().await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arquivo_novo_sem_ausentes_nao_e_lido() {
        let dir = std::env::temp_dir().join(format!("rustyfin-identidade-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        let novo = dir.join("novo.mp4");
        std::fs::write(&novo, b"conteudo novo").unwrap();
        let resultado = verificar(&[novo.to_str().unwrap().into()], Vec::new(), &HashSet::new());
        std::fs::remove_dir_all(dir).unwrap();
        assert!(resultado.completa);
        assert!(resultado.recalculadas.is_empty(), "sem ausentes não há o que casar: nada é lido");
    }

    #[test]
    fn novo_com_o_tamanho_ou_o_nome_de_um_ausente_e_lido() {
        let dir = std::env::temp_dir().join(format!("rustyfin-identidade-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        let ausente = Catalogado {
            id: "a".into(),
            path: dir.join("Filme (2020).mp4").to_str().unwrap().into(),
            size_bytes: 13,
            content_sha256: Some(Sha256::digest(b"outro arquivo").to_vec()),
            content_mtime: None,
        };
        let mesmo_tamanho = dir.join("renomeado.mp4");
        let mesmo_nome = dir.join("sub").join("Filme (2020).mkv");
        let alheio = dir.join("alheio.mp4");
        std::fs::create_dir(dir.join("sub")).unwrap();
        std::fs::write(&mesmo_tamanho, b"outro arquivo").unwrap();
        std::fs::write(&mesmo_nome, b"re-encodado, tamanho diferente").unwrap();
        std::fs::write(&alheio, b"coisa sem relacao").unwrap();
        let caminhos: Vec<String> = [&mesmo_tamanho, &mesmo_nome, &alheio].iter().map(|p| p.to_str().unwrap().into()).collect();
        let resultado = verificar(&caminhos, vec![ausente], &HashSet::new());
        std::fs::remove_dir_all(dir).unwrap();
        assert_eq!(resultado.recalculadas.len(), 2, "só o de mesmo tamanho e o de mesmo nome são lidos");
        assert!(!resultado.recalculadas.contains_key(alheio.to_str().unwrap()));
        assert_eq!(resultado.movimentos.len(), 1);
    }

    #[test]
    fn video_trocado_antes_do_primeiro_hash_e_uma_troca_so_se_ha_historico() {
        let dir = std::env::temp_dir().join(format!("rustyfin-identidade-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        let caminho = dir.join("Filme (2020).mkv");
        std::fs::write(&caminho, b"edicao nova, bem maior que a antiga").unwrap();
        let item = || Catalogado {
            id: "item1".into(),
            path: caminho.to_str().unwrap().into(),
            size_bytes: 10, // o tamanho que a varredura anterior viu
            content_sha256: None,
            content_mtime: None,
        };
        let caminhos = [caminho.to_str().unwrap().to_owned()];

        // Alguém já assistiu: o conteúdo novo é lido e a troca é registrada (a retomada será zerada).
        let com = HashSet::from(["item1".to_owned()]);
        let resultado = verificar(&caminhos, vec![item()], &com);
        assert_eq!(resultado.trocas, ["item1"]);

        // Sem histórico, nada a proteger: o arquivo nem é lido e segue o fluxo normal.
        let resultado = verificar(&caminhos, vec![item()], &HashSet::new());
        std::fs::remove_dir_all(dir).unwrap();
        assert!(resultado.trocas.is_empty());
        assert!(resultado.recalculadas.is_empty());
    }

    #[tokio::test]
    async fn pendentes_sao_preenchidos_em_segundo_plano() {
        let pool = crate::db::init_db("sqlite::memory:").await.unwrap();
        let dir = std::env::temp_dir().join(format!("rustyfin-identidade-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        let arquivo = dir.join("filme.mp4");
        std::fs::write(&arquivo, b"conteudo do filme").unwrap();
        let caminho = arquivo.to_str().unwrap().to_string();
        sqlx::query("INSERT INTO items (id, name, path, media_type, size_bytes) VALUES ('i1', 'Filme', ?, 'Movie', 17)")
            .bind(&caminho)
            .execute(&pool)
            .await
            .unwrap();
        completar_pendentes(&pool, &Recursos::new(false)).await;
        let (hash, mtime): (Option<Vec<u8>>, Option<String>) =
            sqlx::query_as("SELECT content_sha256, content_mtime FROM items WHERE id = 'i1'").fetch_one(&pool).await.unwrap();
        std::fs::remove_dir_all(dir).unwrap();
        assert_eq!(hash.unwrap(), Sha256::digest(b"conteudo do filme").to_vec());
        assert!(mtime.is_some());
    }

    #[test]
    fn dois_destinos_com_o_mesmo_conteudo_sao_ambiguos() {
        let dir =
            std::env::temp_dir().join(format!("rustyfin-identidade-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        let antigo = dir.join("antigo.mp4");
        let a = dir.join("a.mp4");
        let b = dir.join("b.mp4");
        for caminho in [&a, &b] {
            std::fs::write(caminho, b"mesmo arquivo").unwrap();
        }
        let origem = Catalogado {
            id: "antigo".into(),
            path: antigo.to_str().unwrap().into(),
            size_bytes: 13,
            content_sha256: Some(Sha256::digest(b"mesmo arquivo").to_vec()),
            content_mtime: None,
        };
        let caminhos = [a.to_str().unwrap().into(), b.to_str().unwrap().into()];
        let resultado = verificar(&caminhos, vec![origem], &HashSet::new());
        std::fs::remove_dir_all(dir).unwrap();
        assert!(resultado.completa);
        assert_eq!(resultado.recalculadas.len(), 2);
        assert!(resultado.movimentos.is_empty());
    }

    /// Um ausente com histórico, com o hash antigo, e os arquivos novos criados no disco.
    fn cenario_de_edicao(
        novos: &[(&str, &[u8])],
    ) -> (std::path::PathBuf, Catalogado, Vec<String>) {
        let dir = std::env::temp_dir().join(format!("rustyfin-identidade-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        let ausente = Catalogado {
            id: "antigo".into(),
            path: dir.join("Filme (2020).mkv").to_str().unwrap().into(),
            size_bytes: 20,
            content_sha256: Some(Sha256::digest(b"edicao original antiga").to_vec()),
            content_mtime: None,
        };
        let caminhos = novos
            .iter()
            .map(|(nome, conteudo)| {
                let c = dir.join(nome);
                std::fs::write(&c, conteudo).unwrap();
                c.to_str().unwrap().to_owned()
            })
            .collect();
        (dir, ausente, caminhos)
    }

    #[test]
    fn edicao_renomeada_com_um_unico_candidato_leva_o_historico() {
        let (dir, ausente, caminhos) = cenario_de_edicao(&[("Filme (2020) Diretor.mkv", b"outra edicao, remontada")]);
        let com = HashSet::from(["antigo".to_owned()]);
        let r = verificar(&caminhos, vec![ausente], &com);
        std::fs::remove_dir_all(dir).unwrap();
        assert!(r.movimentos.is_empty());
        assert_eq!(r.edicoes.len(), 1);
        assert_eq!(r.edicoes[0].0, "antigo");
        assert_eq!(r.edicoes[0].2, caminhos[0]);
    }

    #[test]
    fn edicao_sem_historico_ou_ambigua_nao_move_nada() {
        // Sem histórico, não há o que proteger.
        let (dir, ausente, caminhos) = cenario_de_edicao(&[("Filme (2020) Diretor.mkv", b"outra edicao, remontada")]);
        let r = verificar(&caminhos, vec![ausente], &HashSet::new());
        std::fs::remove_dir_all(dir).unwrap();
        assert!(r.edicoes.is_empty());

        // Dois candidatos para o mesmo título: ambíguo.
        let (dir, ausente, caminhos) = cenario_de_edicao(&[
            ("Filme (2020) Diretor.mkv", b"edicao remontada um"),
            ("Filme (2020) Estendida.mkv", b"edicao remontada dois"),
        ]);
        let com = HashSet::from(["antigo".to_owned()]);
        let r = verificar(&caminhos, vec![ausente], &com);
        std::fs::remove_dir_all(dir).unwrap();
        assert!(r.edicoes.is_empty());

        // Candidato de outro ano: não é o mesmo filme.
        let (dir, ausente, caminhos) = cenario_de_edicao(&[("Filme (1999).mkv", b"outro filme com o mesmo nome")]);
        let com = HashSet::from(["antigo".to_owned()]);
        let r = verificar(&caminhos, vec![ausente], &com);
        std::fs::remove_dir_all(dir).unwrap();
        assert!(r.edicoes.is_empty());
    }

    #[tokio::test]
    async fn mover_leva_a_edicao_sem_a_posicao_e_zera_a_retomada_de_uma_troca() {
        let pool = crate::db::init_db("sqlite::memory:").await.unwrap();
        let dir = std::env::temp_dir().join(format!("rustyfin-identidade-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        let novo = dir.join("Filme (2020) Diretor.mkv");
        std::fs::write(&novo, b"outra edicao, remontada").unwrap();
        let novo_s = novo.to_str().unwrap().to_owned();
        let antigo_s = dir.join("Filme (2020).mkv").to_str().unwrap().to_owned();
        sqlx::query("INSERT INTO users (id, name) VALUES ('u1', 'Ana')").execute(&pool).await.unwrap();
        for (id, caminho) in [("antigo", antigo_s.as_str()), ("troca", "/m/troca.mkv")] {
            sqlx::query("INSERT INTO items (id, name, path, media_type, size_bytes) VALUES (?, 'Filme', ?, 'Movie', 20)")
                .bind(id)
                .bind(caminho)
                .execute(&pool)
                .await
                .unwrap();
            sqlx::query("INSERT INTO playback_state (user_id, item_id, is_played, is_favorite, position_ticks) VALUES ('u1', ?, 1, 1, 5000)")
                .bind(id)
                .execute(&pool)
                .await
                .unwrap();
        }
        let (mtime, tamanho) = estado(&std::fs::metadata(&novo).unwrap()).unwrap();
        let mut recalculadas = HashMap::new();
        recalculadas.insert(novo_s.clone(), Assinatura { sha256: vec![1], mtime, tamanho });
        let v = Verificacao {
            recalculadas,
            movimentos: Vec::new(),
            edicoes: vec![("antigo".into(), antigo_s, novo_s.clone())],
            trocas: vec!["troca".into()],
            completa: true,
        };
        v.mover(&pool, &HashMap::new()).await.unwrap();
        std::fs::remove_dir_all(dir).unwrap();

        let (caminho, hash): (String, Option<Vec<u8>>) =
            sqlx::query_as("SELECT path, content_sha256 FROM items WHERE id = 'antigo'").fetch_one(&pool).await.unwrap();
        assert_eq!(caminho, novo_s);
        assert!(hash.is_none(), "o hash antigo não vale para a outra edição");
        for id in ["antigo", "troca"] {
            let (visto, favorito, posicao): (bool, bool, i64) = sqlx::query_as(
                "SELECT is_played, is_favorite, position_ticks FROM playback_state WHERE item_id = ?",
            )
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap();
            assert!(visto && favorito, "assistido e favorito ficam ({id})");
            assert_eq!(posicao, 0, "a posição não vale para outro conteúdo ({id})");
        }
    }
}
