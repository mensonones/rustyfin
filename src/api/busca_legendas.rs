//! Busca manual de legendas pelos apps:
//! `GET /Items/{id}/RemoteSearch/Subtitles/{idioma}` e
//! `POST /Items/{id}/RemoteSearch/Subtitles/{legenda}`.
//!
//! Só administradores: cada download gasta a cota da conta do servidor, e é a eles que os apps
//! mostram a opção. O `404` fica reservado para título inexistente, porque os apps o traduzem como
//! "nenhum provedor de legendas configurado".

use crate::{
    api::{auth::CurrentUser, shows::normalize_id},
    config::AppConfig,
    db::DbPool,
    opensubtitles::manual::{self, Falha},
    users::{self, AuthUser},
};
use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::json;
use std::{collections::HashMap, sync::Arc};
use tracing::warn;

type St = State<(Arc<AppConfig>, DbPool)>;

fn erro(status: StatusCode, mensagem: &str) -> Response {
    (status, Json(json!({ "Message": mensagem }))).into_response()
}

fn resposta(falha: Falha) -> Response {
    match falha {
        Falha::Desligado => erro(
            StatusCode::BAD_REQUEST,
            t!(
                "Configure a chave do OpenSubtitles no painel do Rustyfin",
                "Set up the OpenSubtitles key in the Rustyfin panel",
            ),
        ),
        Falha::Item => StatusCode::NOT_FOUND.into_response(),
        Falha::Idioma => erro(
            StatusCode::BAD_REQUEST,
            t!("Idioma não reconhecido", "Unknown language"),
        ),
        Falha::Id => erro(
            StatusCode::BAD_REQUEST,
            t!("Legenda inválida", "Invalid subtitle"),
        ),
        Falha::Cota => erro(
            StatusCode::TOO_MANY_REQUESTS,
            t!(
                "A cota diária de downloads do OpenSubtitles acabou",
                "The OpenSubtitles daily download quota is used up",
            ),
        ),
        Falha::Limite => erro(
            StatusCode::TOO_MANY_REQUESTS,
            t!(
                "Pedidos demais ao OpenSubtitles; tente em alguns segundos",
                "Too many OpenSubtitles requests; try again in a few seconds",
            ),
        ),
        Falha::Recusado => erro(
            StatusCode::BAD_GATEWAY,
            t!(
                "O OpenSubtitles recusou a chave ou a conta",
                "OpenSubtitles rejected the key or the account",
            ),
        ),
        Falha::Provedor(detalhe) => {
            warn!("OpenSubtitles: {detalhe}");
            erro(
                StatusCode::BAD_GATEWAY,
                t!(
                    "O OpenSubtitles não entregou a legenda",
                    "OpenSubtitles did not deliver the subtitle",
                ),
            )
        }
        Falha::Interno(detalhe) => {
            warn!("OpenSubtitles: {detalhe}");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

/// Devolve o ID normalizado se o usuário pode gerenciar legendas deste título.
async fn autorizar(pool: &DbPool, user: &AuthUser, id: &str) -> Result<String, StatusCode> {
    if !user.is_admin {
        return Err(StatusCode::FORBIDDEN);
    }
    let id = normalize_id(id);
    match users::item_allowed(pool, user, &id).await {
        Ok(true) => Ok(id),
        Ok(false) => Err(StatusCode::NOT_FOUND),
        Err(e) => {
            warn!("OpenSubtitles: {e}");
            Err(StatusCode::INTERNAL_SERVER_ERROR)
        }
    }
}

pub async fn buscar(
    State((_, pool)): St,
    CurrentUser(user): CurrentUser,
    Path((id, idioma)): Path<(String, String)>,
    Query(consulta): Query<HashMap<String, String>>,
) -> Response {
    let id = match autorizar(&pool, &user, &id).await {
        Ok(id) => id,
        Err(s) => return s.into_response(),
    };
    let so_exatas = consulta
        .iter()
        .any(|(k, v)| k.eq_ignore_ascii_case("IsPerfectMatch") && v.eq_ignore_ascii_case("true"));
    match manual::buscar(&pool, &id, &idioma, so_exatas).await {
        Ok(achadas) => Json(achadas).into_response(),
        Err(f) => resposta(f),
    }
}

pub async fn baixar(
    State((config, pool)): St,
    CurrentUser(user): CurrentUser,
    Path((id, legenda)): Path<(String, String)>,
) -> Response {
    let id = match autorizar(&pool, &user, &id).await {
        Ok(id) => id,
        Err(s) => return s.into_response(),
    };
    match manual::baixar(&pool, &config.user_data_dir, &id, &legenda).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(f) => resposta(f),
    }
}
