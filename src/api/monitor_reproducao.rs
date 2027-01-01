//! Atividade recente de reprodução, independente das sessões de autenticação.
use super::{auth::ClientCreds, playback::FonteReproducao, shows::normalize_id};
use crate::{db::DbPool, models::PlaybackProgressReport, recursos::Recursos, users::{self, AuthUser}};
use axum::{
    extract::{Request, State},
    http::{Method, StatusCode},
    middleware::Next,
    response::Response,
};
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{collections::{HashMap, VecDeque}, sync::Arc, time::{Duration, Instant}};
use tokio::sync::Mutex;

const MAX_REGISTROS: usize = 128;
const VALIDADE: Duration = Duration::from_secs(120);
type Chave = [u8; 32];

fn chave(token: &str) -> Chave {
    Sha256::digest(token.as_bytes()).into()
}

#[derive(Clone)]
pub(super) struct Monitor(Arc<Mutex<Registros>>, Recursos);

#[derive(Default)]
struct Registros {
    ativos: VecDeque<Ativo>,
    planos: VecDeque<Plano>,
    observacoes: VecDeque<Observacao>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Modo {
    DirectPlay,
    Remux,
    Transcode,
    Preparado,
}

impl Modo {
    fn cliente(metodo: &str) -> Option<Self> {
        match metodo {
            "DirectPlay" => Some(Self::DirectPlay),
            "DirectStream" => Some(Self::Remux),
            "Transcode" => Some(Self::Transcode),
            _ => None,
        }
    }
}

struct Plano {
    chave: Chave,
    item: String,
    sessao: String,
    dados: Value,
    instante: Instant,
}

struct Observacao {
    chave: Chave,
    item: String,
    sessao: Option<String>,
    modo: Modo,
    protocolo: &'static str,
    instante: Instant,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Reproducao {
    titulo: String,
    item_id: String,
    position_ticks: Option<i64>,
    duration_ticks: Option<i64>,
    is_paused: Option<bool>,
    video_codec: Option<String>,
    audio_codec: Option<String>,
    source_bitrate: Option<i64>,
    modo: Option<Modo>,
    protocolo: Option<&'static str>,
    origem_modo: Option<&'static str>,
    plano: Option<Value>,
}

struct Ativo {
    chave: Chave,
    sessao: Option<String>,
    dados: Reproducao,
    audios: Vec<(i32, String)>,
    instante: Instant,
}

fn sessao_valida(sessao: Option<&str>) -> Option<String> {
    sessao.filter(|s| !s.is_empty() && s.len() <= 128).map(str::to_owned)
}

fn mesma_sessao(a: Option<&str>, b: Option<&str>) -> bool {
    a.is_none() || b.is_none() || a == b
}

impl Registros {
    fn limpar(&mut self) {
        self.ativos.retain(|a| a.instante.elapsed() < VALIDADE);
        self.planos.retain(|p| p.instante.elapsed() < VALIDADE);
        self.observacoes.retain(|o| o.instante.elapsed() < VALIDADE);
    }

    fn atualizar_prioridade(&self, recursos: &Recursos) {
        let ativos = self.ativos.iter()
            .filter(|a| a.dados.is_paused != Some(true))
            .map(|a| a.instante + VALIDADE);
        let observados = self.observacoes.iter()
            .filter(|o| !self.ativos.iter().any(|a| corresponde(a, o)
                && a.dados.is_paused == Some(true)))
            .map(|o| o.instante + VALIDADE);
        recursos.atualizar(ativos.chain(observados).max());
    }

    fn inserir_ativo(&mut self, ativo: Ativo) {
        self.ativos.push_front(ativo);
        self.ativos.truncate(MAX_REGISTROS);
    }
}

impl Monitor {
    pub(super) fn new(recursos: Recursos) -> Self {
        Self(Arc::new(Mutex::new(Registros::default())), recursos)
    }

    pub(super) async fn negociar(
        &self, creds: &ClientCreds, item: &str, sessao: &str, dados: Value,
    ) {
        let Some(token) = creds.token.as_deref() else { return };
        let mut registros = self.0.lock().await;
        registros.limpar();
        registros.planos.push_front(Plano {
            chave: chave(token), item: item.to_owned(), sessao: sessao.to_owned(),
            dados, instante: Instant::now(),
        });
        registros.planos.truncate(MAX_REGISTROS);
    }

    pub(super) async fn relatar(
        &self, pool: &DbPool, user: &AuthUser, creds: &ClientCreds, p: &PlaybackProgressReport,
    ) {
        let (Some(token), Some(item)) = (creds.token.as_deref(), p.item_id.as_deref()) else {
            return;
        };
        let item = normalize_id(item);
        if item.len() > 128 {
            return;
        }
        let chave = chave(token);
        let sessao = sessao_valida(p.play_session_id.as_deref());
        if !users::item_allowed(pool, user, &item).await.unwrap_or(false) {
            return;
        }

        // O caminho de progresso normalmente não precisa reler os metadados do título.
        let mut registros = self.0.lock().await;
        registros.limpar();
        if let Some(i) = registros.ativos.iter().position(|a| {
            a.chave == chave && a.dados.item_id == item
                && mesma_sessao(a.sessao.as_deref(), sessao.as_deref())
        }) {
            if let Some(mut ativo) = registros.ativos.remove(i) {
                atualizar(&mut ativo.dados, &ativo.audios, p);
                if ativo.sessao.is_none() {
                    ativo.sessao = sessao;
                }
                aplicar_observacao(&registros, &mut ativo);
                ativo.instante = Instant::now();
                registros.inserir_ativo(ativo);
            }
            registros.atualizar_prioridade(&self.1);
            return;
        }
        drop(registros);

        let Ok(fonte) = FonteReproducao::buscar(pool, &item).await else { return };
        let audios: Vec<_> = fonte.faixas().into_iter().filter(|s| s.r#type == "Audio")
            .take(64).map(|s| (s.index, s.codec)).collect();
        let audio_codec = fonte.audio_codec.clone();
        let mut registros = self.0.lock().await;
        registros.limpar();
        let plano = sessao.as_deref().and_then(|id| {
            registros.planos.iter().find(|p| {
                p.chave == chave && p.item == item && p.sessao == id
            }).map(|p| p.dados.clone())
        });
        let source_bitrate = fonte.bitrate();
        let mut dados = Reproducao {
            titulo: fonte.name, item_id: item, position_ticks: None,
            duration_ticks: fonte.duration_ticks, is_paused: None,
            video_codec: fonte.video_codec, audio_codec, source_bitrate,
            modo: None, protocolo: None, origem_modo: None, plano,
        };
        atualizar(&mut dados, &audios, p);
        let mut ativo = Ativo { chave, sessao, dados, audios, instante: Instant::now() };
        aplicar_observacao(&registros, &mut ativo);
        // Uma reprodução atual por token/dispositivo. Um Stopped atrasado não apaga outro título.
        registros.ativos.retain(|a| a.chave != chave);
        registros.inserir_ativo(ativo);
        registros.atualizar_prioridade(&self.1);
    }

    pub(super) async fn parar(&self, creds: &ClientCreds, p: &PlaybackProgressReport) {
        let Some(token) = creds.token.as_deref() else { return };
        let chave = chave(token);
        let item = p.item_id.as_deref().map(normalize_id);
        let sessao = sessao_valida(p.play_session_id.as_deref());
        if item.is_none() && sessao.is_none() {
            return;
        }
        let mut registros = self.0.lock().await;
        registros.ativos.retain(|a| {
            !(a.chave == chave && item.as_ref().is_none_or(|i| i == &a.dados.item_id)
                && sessao.as_ref().is_none_or(|s| a.sessao.as_ref() == Some(s)))
        });
        registros.planos.retain(|plano| {
            !(plano.chave == chave && item.as_ref().is_none_or(|i| i == &plano.item)
                && sessao.as_ref().is_none_or(|s| s == &plano.sessao))
        });
        registros.observacoes.retain(|o| {
            !(o.chave == chave && item.as_ref().is_none_or(|i| i == &o.item)
                && mesma_sessao(o.sessao.as_deref(), sessao.as_deref()))
        });
        registros.atualizar_prioridade(&self.1);
    }

    async fn observar(&self, observacao: Observacao) {
        let mut registros = self.0.lock().await;
        registros.limpar();
        registros.observacoes.retain(|o| {
            !(o.chave == observacao.chave && o.item == observacao.item
                && o.sessao == observacao.sessao)
        });
        for a in &mut registros.ativos {
            if corresponde(a, &observacao) {
                marcar_observado(&mut a.dados, &observacao);
            }
        }
        registros.observacoes.push_front(observacao);
        registros.observacoes.truncate(MAX_REGISTROS);
        registros.atualizar_prioridade(&self.1);
    }

    pub(super) async fn contagens(&self) -> (usize, usize) {
        let mut registros = self.0.lock().await;
        registros.limpar();
        let pausados = registros.ativos.iter().filter(|a| a.dados.is_paused == Some(true)).count();
        (registros.ativos.len() - pausados, pausados)
    }

    pub(super) async fn listar(&self) -> HashMap<Chave, Reproducao> {
        let mut registros = self.0.lock().await;
        registros.limpar();
        registros.ativos.iter().map(|a| (a.chave, a.dados.clone())).collect()
    }

    pub(super) fn para_token<'a>(
        lista: &'a HashMap<Chave, Reproducao>, token: &str,
    ) -> Option<&'a Reproducao> {
        lista.get(&chave(token))
    }
}

fn atualizar(dados: &mut Reproducao, audios: &[(i32, String)], p: &PlaybackProgressReport) {
    if let Some(indice) = p.audio_stream_index
        && let Some((_, codec)) = audios.iter().find(|(i, _)| *i == indice) {
            dados.audio_codec = Some(codec.clone());
        }
    if let Some(posicao) = p.position_ticks {
        dados.position_ticks = Some(posicao.max(0));
    }
    if p.is_paused.is_some() {
        dados.is_paused = p.is_paused;
    }
    if dados.origem_modo != Some("servidor")
        && let Some(modo) = p.play_method.as_ref()
            .and_then(Value::as_str).and_then(Modo::cliente)
        {
            dados.modo = Some(modo);
            dados.origem_modo = Some("cliente");
        }
}

fn corresponde(a: &Ativo, o: &Observacao) -> bool {
    a.chave == o.chave && a.dados.item_id == o.item
        && mesma_sessao(a.sessao.as_deref(), o.sessao.as_deref())
}

fn marcar_observado(dados: &mut Reproducao, o: &Observacao) {
    dados.modo = Some(o.modo);
    dados.protocolo = Some(o.protocolo);
    dados.origem_modo = Some("servidor");
}

fn aplicar_observacao(registros: &Registros, ativo: &mut Ativo) {
    if let Some(o) = registros.observacoes.iter().find(|o| corresponde(ativo, o)) {
        marcar_observado(&mut ativo.dados, o);
    }
}

// Só observa os caminhos que entregam mídia, não PlaybackInfo, capas, testes de bitrate ou HEAD.
fn observacao_http(req: &Request) -> Option<Observacao> {
    if req.method() != Method::GET {
        return None;
    }
    let mut partes = req.uri().path().trim_start_matches('/').split('/');
    let categoria = partes.next()?;
    let item = partes.next()?;
    let rota = partes.next()?;
    if !categoria.eq_ignore_ascii_case("Videos") || item.len() > 128 {
        return None;
    }
    let quarto = partes.next();
    let preparado = rota == "preparado" && quarto.is_some_and(|s| !s.is_empty());
    if partes.next().is_some() || (quarto.is_some() && !preparado) {
        return None;
    }
    let token = req.extensions().get::<ClientCreds>()?.token.as_deref()?;
    let q = serde_urlencoded::from_str::<HashMap<String, String>>(
        req.uri().query().unwrap_or(""),
    ).ok()?;
    let get = |nome: &str| q.iter().find(|(k, _)| k.eq_ignore_ascii_case(nome))
        .map(|(_, v)| v.as_str());
    let hls = matches!(rota, "main.m3u8" | "low.m3u8");
    let direto = rota == "stream" || rota.starts_with("stream.");
    if !hls && !direto && !preparado {
        return None;
    }
    let modo = match (preparado, get("transcode")) {
        (true, _) => Modo::Preparado,
        (false, Some(m)) if m.eq_ignore_ascii_case("remux") => Modo::Remux,
        (false, Some(_)) => Modo::Transcode,
        (false, None) if direto => Modo::DirectPlay,
        _ => return None,
    };
    Some(Observacao {
        chave: chave(token), item: normalize_id(item),
        sessao: sessao_valida(get("PlaySessionId")), modo,
        protocolo: if hls { "HLS" } else { "HTTP" },
        instante: Instant::now(),
    })
}

pub(super) async fn observar_http(
    State(monitor): State<Monitor>, req: Request, next: Next,
) -> Response {
    let observacao = observacao_http(&req);
    let mut resposta = next.run(req).await;
    if matches!(resposta.status(), StatusCode::OK | StatusCode::PARTIAL_CONTENT)
        && let Some(mut o) = observacao {
            o.instante = Instant::now();
            if o.protocolo == "HTTP" {
                let corpo = std::mem::replace(resposta.body_mut(), axum::body::Body::empty());
                *resposta.body_mut() = monitor.1.acompanhar(corpo);
            }
            monitor.observar(o).await;
        }
    resposta
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;

    fn pedido(rota: &str) -> Request {
        let mut req = Request::builder().uri(rota).body(Body::empty()).unwrap();
        req.extensions_mut().insert(ClientCreds {
            token: Some("token".into()),
            ..ClientCreds::default()
        });
        req
    }

    #[test]
    fn identifica_somente_rotas_de_midia() {
        for (rota, modo, protocolo) in [
            ("/Videos/a/stream.mkv", Modo::DirectPlay, "HTTP"),
            ("/Videos/a/main.m3u8?transcode=remux", Modo::Remux, "HLS"),
            ("/Videos/a/low.m3u8?transcode=full", Modo::Transcode, "HLS"),
            ("/Videos/a/stream.mp4?transcode=full", Modo::Transcode, "HTTP"),
            ("/Videos/a/preparado/chave", Modo::Preparado, "HTTP"),
        ] {
            let o = observacao_http(&pedido(rota)).unwrap();
            assert_eq!(o.modo, modo);
            assert_eq!(o.protocolo, protocolo);
        }
        for rota in [
            "/Items/a/PlaybackInfo", "/Videos/a/master.m3u8?transcode=remux",
            "/Videos/a/hls/chave/segmento.ts", "/Items/a/Download",
        ] {
            assert!(observacao_http(&pedido(rota)).is_none());
        }
    }

    #[test]
    fn registros_antigos_expiram_e_chaves_nao_sao_tokens() {
        let mut r = Registros::default();
        let agora = Instant::now();
        r.observacoes.push_back(Observacao {
            chave: chave("token"), item: "a".into(), sessao: None, modo: Modo::Remux,
            protocolo: "HLS",
            instante: agora.checked_sub(VALIDADE + Duration::from_secs(1)).unwrap(),
        });
        r.limpar();
        assert!(r.observacoes.is_empty());
        assert_ne!(chave("token"), chave("outro"));
    }
}
