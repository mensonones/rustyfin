use crate::{
    api::{
        auth::{CurrentCreds, CurrentUser},
        items::{build_streams, sql_legendas_manuais},
        preparos::{self, Preparos},
        reproducao_admin::{self, Perfis},
        monitor_reproducao::Monitor,
        shows::normalize_id,
    },
    db::DbPool,
    models::{MediaSourceInfo, MediaStream, PlaybackInfoRequest, PlaybackInfoResponse, PlaybackProgressReport},
    transcode, users,
};
use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::IntoResponse,
    Extension, Json,
};
use uuid::Uuid;

#[derive(sqlx::FromRow)]
pub(super) struct FonteReproducao {
    pub(super) id: String,
    pub(super) name: String,
    pub(super) container: Option<String>,
    pub(super) duration_ticks: Option<i64>,
    size_bytes: Option<i64>,
    pub(super) video_codec: Option<String>,
    pub(super) audio_codec: Option<String>,
    width: Option<i32>,
    height: Option<i32>,
    streams_json: Option<String>,
    subtitle_path: Option<String>,
    legendas_manuais: Option<String>,
    series_id: Option<String>,
    /// O título está numa biblioteca de anime.
    anime: bool,
}

pub(super) struct Avaliacao {
    pub(super) plano: transcode::Plan,
    pub(super) motivos: Vec<transcode::MotivoReproducao>,
    pub(super) audio_codec: Option<String>,
    legenda_queimada: Option<i32>,
}

fn legenda_estilizada_solicitada(
    req: &PlaybackInfoRequest, faixas: &[MediaStream],
) -> Option<i32> {
    let indice = req.subtitle_stream_index?;
    let faixa = faixas.iter().find(|s| {
        s.index == indice && s.r#type == "Subtitle" && !s.is_external
            && transcode::is_styled_subtitle(&s.codec)
    })?;
    req.device_profile.as_ref()?.subtitle_profiles.iter().any(|p| {
        p.method.as_deref().is_some_and(|m| m.eq_ignore_ascii_case("Encode"))
            && p.format.as_deref().is_some_and(|f| f.eq_ignore_ascii_case(&faixa.codec))
    }).then_some(indice)
}

impl FonteReproducao {
    pub(super) async fn buscar(pool: &DbPool, item_id: &str) -> Result<Self, StatusCode> {
        sqlx::query_as(concat!(
            "SELECT id, name, container, duration_ticks, size_bytes, video_codec, audio_codec, \
             width, height, streams_json, subtitle_path, series_id, \
             COALESCE((SELECT l.collection_type = 'anime' FROM libraries l WHERE l.id = items.library_id), 0) AS anime, ",
            sql_legendas_manuais!("items.id"),
            " FROM items WHERE id = ?",
        ))
        .bind(normalize_id(item_id))
        .fetch_optional(pool)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .ok_or(StatusCode::NOT_FOUND)
    }

    pub(super) fn faixas(&self) -> Vec<MediaStream> {
        let mut faixas = build_streams(
            self.streams_json.as_deref(), self.video_codec.as_deref(),
            self.audio_codec.as_deref(), self.width, self.height, self.subtitle_path.as_deref(),
            self.legendas_manuais.as_deref(),
        );
        crate::api::items::decorate_subtitles(&self.id, &mut faixas);
        faixas
    }

    pub(super) fn bitrate(&self) -> Option<i64> {
        match (self.size_bytes, self.duration_ticks) {
            (Some(size), Some(ticks)) if size > 0 && ticks > 0 => {
                Some((size as f64 * 8.0 / (ticks as f64 / 10_000_000.0)) as i64)
            }
            _ => None,
        }
    }

    pub(super) fn avaliar(
        &self, req: &PlaybackInfoRequest, faixas: &[MediaStream], ffmpeg_ok: bool,
    ) -> Avaliacao {
        let faixa_audio = req.audio_stream_index
            .and_then(|i| faixas.iter().find(|s| s.index == i && s.r#type == "Audio"));
        let audio_codec = faixa_audio
            .map(|s| s.codec.clone())
            .or_else(|| self.audio_codec.clone());
        let legenda_imagem = req.subtitle_stream_index.filter(|i| {
            faixas.iter().any(|s| {
                s.index == *i && s.r#type == "Subtitle" && !transcode::is_text_subtitle(&s.codec)
            })
        });
        let legenda_estilizada = legenda_estilizada_solicitada(req, faixas);
        let conversao = req.enable_transcoding.unwrap_or(true);
        let legenda_queimada = legenda_imagem.filter(|_| conversao && ffmpeg_ok).or(
            legenda_estilizada.filter(|_| {
                conversao && ffmpeg_ok && transcode::can_burn_styled_subtitles()
            })
        );
        let bitrate = self.bitrate();
        let (mut plano, mut motivos) = transcode::decidir_com_motivos(
            &transcode::SourceInfo {
                container: self.container.as_deref(),
                video_codec: self.video_codec.as_deref(),
                audio_codec: audio_codec.as_deref(),
                bitrate,
                video: faixas.iter().find(|s| s.r#type == "Video"),
                audio: faixa_audio.or_else(|| faixas.iter().find(|s| s.r#type == "Audio")),
            },
            req.device_profile.as_ref(),
            &transcode::RequestOptions {
                enable_direct_play: req.enable_direct_play.unwrap_or(true),
                enable_transcoding: conversao,
                max_bitrate: req.max_streaming_bitrate,
            },
            ffmpeg_ok,
        );
        if legenda_queimada.is_some() {
            motivos.push(if legenda_estilizada.is_some() {
                transcode::MotivoReproducao::LegendaEstilizada
            } else {
                transcode::MotivoReproducao::LegendaDeImagem
            });
            match &mut plano {
                transcode::Plan::Direct => {
                    plano = transcode::Plan::Transcode(transcode::TranscodePlan {
                        video_copy: false, audio_copy: false, container: transcode::Container::Mkv,
                        hls: false, video_bitrate: None, abr: false,
                        audio_channels: None,
                    });
                }
                transcode::Plan::Transcode(t) => t.video_copy = false,
            }
        } else if legenda_imagem.is_some() {
            motivos.push(transcode::MotivoReproducao::LegendaDeImagemSemConversao);
        } else if legenda_estilizada.is_some() {
            motivos.push(transcode::MotivoReproducao::LegendaEstilizadaSemConversao);
        }
        if let transcode::Plan::Transcode(t) = &mut plano {
            t.enable_abr(self.height, bitrate);
        }
        Avaliacao { plano, motivos, audio_codec, legenda_queimada }
    }
}

pub(super) async fn get_playback_info(
    State((config, pool)): State<(std::sync::Arc<crate::config::AppConfig>, DbPool)>,
    Extension(preparos): Extension<Preparos>,
    CurrentUser(user): CurrentUser,
    CurrentCreds(creds): CurrentCreds,
    (Extension(perfis), Extension(monitor)): (Extension<Perfis>, Extension<Monitor>),
    Path(item_id): Path<String>,
    payload: Option<Json<PlaybackInfoRequest>>,
) -> Result<impl IntoResponse, StatusCode> {
    if !users::item_allowed(&pool, &user, &normalize_id(&item_id)).await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
    {
        return Err(StatusCode::NOT_FOUND);
    }
    let fonte = FonteReproducao::buscar(&pool, &item_id).await?;
    let mut streams = fonte.faixas();
    let req = payload.map(|Json(r)| r).unwrap_or_default();
    let ffmpeg_ok = transcode::can_transcode();
    let avaliacao = fonte.avaliar(&req, &streams, ffmpeg_ok);
    perfis.registrar(&creds.device, &req, &fonte, &avaliacao).await;
    let diagnostico = reproducao_admin::resultado(&avaliacao);
    let Avaliacao { plano, motivos, legenda_queimada, .. } = avaliacao;
    tracing::debug!(item = fonte.id, ?motivos, ?plano, "{}", t!(
        "Decisão de reprodução",
        "Playback decision",
    ));

    if let Some(i) = legenda_queimada
        && let Some(s) = streams.iter_mut().find(|s| s.index == i) {
            s.delivery_method = Some("Encode".to_string());
        s.delivery_url = None;
        }
    let play_session_id = Uuid::new_v4().simple().to_string();
    monitor.negociar(&creds, &fonte.id, &play_session_id, diagnostico).await;
    let bitrate = fonte.bitrate();
    // Se o cliente informou faixas explícitas num episódio, lembra a escolha para os próximos episódios da série.
    if req.audio_stream_index.is_some() || req.subtitle_stream_index.is_some() {
        salvar_escolha_faixas(&pool, &user.id, &fonte, &streams, req.audio_stream_index, req.subtitle_stream_index).await;
    }
    // Preferências do usuário; sem nenhuma escolha dele, os títulos de anime usam áudio japonês e legenda em português.
    let mut prefs = users::preferencias(&pool, &user.id).await.map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if fonte.anime && prefs.e_padrao() {
        prefs = crate::preferencias::Preferencias::padrao_de_anime();
    }
    let memoria = match fonte.series_id.as_deref() {
        Some(sid) => buscar_memoria_serie(&pool, &user.id, sid).await.ok().flatten(),
        None => None,
    };
    let (audio_padrao, legenda_padrao) =
        crate::preferencias::escolher_faixas_com_memoria(&streams, &prefs, memoria.as_ref());
    let mut source = MediaSourceInfo {
        id: fonte.id.clone(),
        path: None,
        protocol: "File".to_string(),
        video_type: "VideoFile".to_string(),
        media_streams: streams,
        container: crate::api::stream::jellyfin_container(fonte.container.as_deref()),
        size: fonte.size_bytes,
        name: fonte.name,
        is_remote: false,
        run_time_ticks: fonte.duration_ticks,
        supports_transcoding: ffmpeg_ok,
        bitrate,
        supports_direct_stream: !transcode::direct_play_only(),
        supports_direct_play: true,
        // O cliente monta a URL de Direct Play para garantir Range na TV Samsung.
        direct_stream_url: None,
        transcoding_url: None,
        transcoding_sub_protocol: None,
        transcoding_container: None,
        default_audio_stream_index: audio_padrao,
        default_subtitle_stream_index: legenda_padrao,
    };
    let favorita = if let transcode::Plan::Transcode(t) = &plano {
        if !t.hls && t.container == transcode::Container::Mp4 && !t.video_copy && !t.audio_copy
            && t.audio_channels.is_none()
            && legenda_queimada.is_none() && req.audio_stream_index.is_none()
            && transcode::tone_map_hdr(fonte.streams_json.as_deref()).is_none()
        {
            let taxa = t.video_bitrate.unwrap_or(4_000_000).clamp(500_000, 30_000_000);
            preparos.observar(&pool, &play_session_id, &user.id, &fonte.id, &source.name, taxa).await
        } else { None }
    } else { None };
    if let transcode::Plan::Transcode(t) = plano {
        source.supports_direct_play = false;
        source.supports_direct_stream = false;
        source.supports_transcoding = true;
        source.transcoding_url = Some(transcode::transcode_url(
            &fonte.id, &t, &play_session_id, req.audio_stream_index,
            req.start_time_ticks, legenda_queimada,
        ));
        source.transcoding_sub_protocol = Some(if t.hls { "hls" } else { "http" }.to_string());
        source.transcoding_container = Some(t.container.ext().to_string());
    }
    if req.start_time_ticks.unwrap_or(0) == 0
        && let Some(chave) = favorita
            && preparos::pronta(&pool, &config, &fonte.id, &chave).await {
                source.transcoding_url = Some(format!("/Videos/{}/preparado/{chave}", fonte.id));
            }
    Ok(Json(PlaybackInfoResponse {
        media_sources: vec![source],
        play_session_id,
    }))
}

pub(super) async fn report_playing(
    State(pool): State<DbPool>,
    CurrentUser(user): CurrentUser,
    Extension(preparos): Extension<Preparos>,
    CurrentCreds(creds): CurrentCreds,
    Extension(monitor): Extension<Monitor>,
    payload: Option<Json<PlaybackProgressReport>>,
) -> impl IntoResponse {
    if let Some(Json(p)) = payload {
        preparos.relatar(&user.id, &p, false).await;
        monitor.relatar(&pool, &user, &creds, &p).await;
        if let Some(item_id) = p.item_id.as_deref()
            && (p.audio_stream_index.is_some() || p.subtitle_stream_index.is_some()) {
                registrar_faixas_por_item(&pool, &user.id, item_id, p.audio_stream_index, p.subtitle_stream_index).await;
            }
    }
    StatusCode::NO_CONTENT
}

pub async fn ping_session() -> impl IntoResponse {
    StatusCode::NO_CONTENT
}

/// Capabilities: aceitas e ignoradas (localhost, sem controle remoto).
pub async fn post_capabilities() -> impl IntoResponse {
    StatusCode::NO_CONTENT
}

pub(super) async fn report_progress(
    State(pool): State<DbPool>,
    CurrentUser(user): CurrentUser,
    Extension(preparos): Extension<Preparos>,
    CurrentCreds(creds): CurrentCreds,
    Extension(monitor): Extension<Monitor>,
    Json(payload): Json<PlaybackProgressReport>,
) -> impl IntoResponse {
    preparos.relatar(&user.id, &payload, false).await;
    monitor.relatar(&pool, &user, &creds, &payload).await;
    let audio_idx = payload.audio_stream_index;
    let sub_idx = payload.subtitle_stream_index;
    if let Some(item_id) = payload.item_id {
        let item_id = crate::api::shows::normalize_id(&item_id);
        if audio_idx.is_some() || sub_idx.is_some() {
            registrar_faixas_por_item(&pool, &user.id, &item_id, audio_idx, sub_idx).await;
        }
        if let Some(position_ticks) = payload.position_ticks
            && let Err(e) = save_position(&pool, &user.id, &item_id, position_ticks, false).await {
                tracing::warn!("{}", tf!(
                    "Falha ao salvar progresso de {}: {}",
                    "Failed to save progress for {}: {}",
                    item_id,
                    e,
                ));
            }
    }
    StatusCode::NO_CONTENT
}

pub(super) async fn report_stopped(
    State(pool): State<DbPool>,
    CurrentUser(user): CurrentUser,
    Extension(preparos): Extension<Preparos>,
    CurrentCreds(creds): CurrentCreds,
    Extension(monitor): Extension<Monitor>,
    Json(payload): Json<PlaybackProgressReport>,
) -> impl IntoResponse {
    preparos.relatar(&user.id, &payload, true).await;
    monitor.parar(&creds, &payload).await;
    // Parou de assistir: libera o ffmpeg e a vaga de transcodificação na hora (em vez de esperar os 90 s ociosos).
    if let Some(play_session) = payload.play_session_id.as_deref() {
        crate::transcode::stop_play_session(play_session).await;
    }
    let audio_idx = payload.audio_stream_index;
    let sub_idx = payload.subtitle_stream_index;
    if let Some(item_id) = payload.item_id {
        let item_id = crate::api::shows::normalize_id(&item_id);
        if audio_idx.is_some() || sub_idx.is_some() {
            registrar_faixas_por_item(&pool, &user.id, &item_id, audio_idx, sub_idx).await;
        }
        if let Some(position_ticks) = payload.position_ticks
            && let Err(e) = save_position(&pool, &user.id, &item_id, position_ticks, true).await {
                tracing::warn!("{}", tf!(
                    "Falha ao salvar fim de reprodução de {}: {}",
                    "Failed to save end of playback for {}: {}",
                    item_id,
                    e,
                ));
            }
    }
    StatusCode::NO_CONTENT
}

async fn buscar_memoria_serie(
    pool: &DbPool,
    user_id: &str,
    series_id: &str,
) -> Result<Option<crate::preferencias::MemoriaSerie>, sqlx::Error> {
    type Row = (Option<String>, bool, Option<String>, bool);
    let row: Option<Row> = sqlx::query_as(
        "SELECT audio_language, subtitle_disabled, subtitle_language, subtitle_forced \
         FROM user_series_tracks WHERE user_id = ? AND series_id = ?",
    )
    .bind(user_id)
    .bind(series_id)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|(idioma_audio, legenda_desligada, idioma_legenda, legenda_forcada)| {
        crate::preferencias::MemoriaSerie {
            idioma_audio,
            legenda_desligada,
            idioma_legenda,
            legenda_forcada,
        }
    }))
}

async fn registrar_faixas_por_item(
    pool: &DbPool,
    user_id: &str,
    item_id: &str,
    audio_idx: Option<i32>,
    sub_idx: Option<i32>,
) {
    let Ok(fonte) = FonteReproducao::buscar(pool, item_id).await else {
        return;
    };
    if fonte.series_id.is_none() {
        return;
    }
    let streams = fonte.faixas();
    salvar_escolha_faixas(pool, user_id, &fonte, &streams, audio_idx, sub_idx).await;
}

async fn salvar_escolha_faixas(
    pool: &DbPool,
    user_id: &str,
    fonte: &FonteReproducao,
    streams: &[MediaStream],
    audio_idx: Option<i32>,
    sub_idx: Option<i32>,
) {
    let Some(series_id) = fonte.series_id.as_deref() else {
        return;
    };
    let mut mem = buscar_memoria_serie(pool, user_id, series_id)
        .await
        .ok()
        .flatten()
        .unwrap_or_default();
    let mut mudou = false;

    if let Some(idx) = audio_idx
        && let Some(faixa) = streams.iter().find(|s| s.index == idx && s.r#type == "Audio")
            && let Some(lang) = faixa.language.as_deref().map(str::trim).filter(|l| !l.is_empty()) {
                mem.idioma_audio = Some(lang.to_lowercase());
                mudou = true;
            }

    if let Some(idx) = sub_idx {
        if idx < 0 {
            mem.legenda_desligada = true;
            mem.idioma_legenda = None;
            mem.legenda_forcada = false;
            mudou = true;
        } else if let Some(faixa) = streams.iter().find(|s| s.index == idx && s.r#type == "Subtitle")
            && let Some(lang) = faixa.language.as_deref().map(str::trim).filter(|l| !l.is_empty()) {
                mem.legenda_desligada = false;
                mem.idioma_legenda = Some(lang.to_lowercase());
                mem.legenda_forcada = faixa.is_forced;
                mudou = true;
            }
    }

    if !mudou {
        return;
    }

    if let Err(e) = sqlx::query(
        r"
        INSERT INTO user_series_tracks (user_id, series_id, audio_language, subtitle_disabled, subtitle_language, subtitle_forced, updated_at)
        VALUES (?, ?, ?, ?, ?, ?, CURRENT_TIMESTAMP)
        ON CONFLICT(user_id, series_id) DO UPDATE SET
            audio_language = excluded.audio_language,
            subtitle_disabled = excluded.subtitle_disabled,
            subtitle_language = excluded.subtitle_language,
            subtitle_forced = excluded.subtitle_forced,
            updated_at = CURRENT_TIMESTAMP
        ",
    )
    .bind(user_id)
    .bind(series_id)
    .bind(&mem.idioma_audio)
    .bind(mem.legenda_desligada)
    .bind(&mem.idioma_legenda)
    .bind(mem.legenda_forcada)
    .execute(pool)
    .await
    {
        tracing::warn!("{}", tf!(
            "Falha ao salvar memória de faixas da série {}: {}",
            "Failed to save series track memory for {}: {}",
            series_id,
            e,
        ));
    }
}

/// Fração da duração a partir da qual um item é considerado assistido.
const PLAYED_THRESHOLD: f64 = 0.90;

pub fn is_completed(position_ticks: i64, duration_ticks: i64) -> bool {
    duration_ticks > 0 && position_ticks as f64 >= duration_ticks as f64 * PLAYED_THRESHOLD
}

async fn save_position(
    pool: &DbPool,
    user_id: &str,
    item_id: &str,
    position_ticks: i64,
    stopped: bool,
) -> Result<(), sqlx::Error> {
    let duration: Option<(Option<i64>,)> =
        sqlx::query_as("SELECT duration_ticks FROM items WHERE id = ?")
            .bind(item_id)
            .fetch_optional(pool)
            .await?;
    // Item inexistente: não cria linha órfã.
    let Some((duration,)) = duration else {
        return Ok(());
    };

    let completed = stopped && is_completed(position_ticks, duration.unwrap_or(0));
    // Ao completar, zera a posição (some de "Continuar Assistindo") e conta a reprodução.
    let stored_position = if completed { 0 } else { position_ticks.max(0) };

    sqlx::query(
        r"
        INSERT INTO playback_state (user_id, item_id, position_ticks, is_played, play_count, last_updated)
        VALUES (?, ?, ?, ?, ?, CURRENT_TIMESTAMP)
        ON CONFLICT(user_id, item_id) DO UPDATE SET
            position_ticks = excluded.position_ticks,
            is_played = CASE WHEN excluded.is_played = 1 THEN 1 ELSE playback_state.is_played END,
            play_count = playback_state.play_count + excluded.play_count,
            last_updated = CURRENT_TIMESTAMP
        ",
    )
    .bind(user_id)
    .bind(item_id)
    .bind(stored_position)
    .bind(completed)
    .bind(i32::from(completed))
    .execute(pool)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::is_completed;

    #[test]
    fn completion_threshold() {
        assert!(is_completed(95, 100));
        assert!(!is_completed(50, 100));
        assert!(!is_completed(100, 0));
    }
}

#[cfg(test)]
mod testes_legenda_estilizada {
    use super::*;

    #[test]
    fn exige_perfil_encode_e_faixa_ass_embutida() {
        let req: PlaybackInfoRequest = serde_json::from_value(serde_json::json!({
            "SubtitleStreamIndex": 4,
            "DeviceProfile": {"SubtitleProfiles": [{"Format": "ass", "Method": "Encode"}]}
        })).unwrap();
        let faixa = MediaStream::basic("ass", "Subtitle", 4);
        assert_eq!(legenda_estilizada_solicitada(&req, std::slice::from_ref(&faixa)), Some(4));
        let mut externa = faixa.clone();
        externa.is_external = true;
        assert_eq!(legenda_estilizada_solicitada(&req, &[externa]), None);
        let mut sem_encode = req;
        sem_encode.device_profile = None;
        assert_eq!(legenda_estilizada_solicitada(&sem_encode, &[faixa]), None);
    }
}
