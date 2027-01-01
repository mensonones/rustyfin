pub mod admin;
pub mod auth;
pub mod avatars;
pub mod colecoes;
pub mod compat;
mod acervo_admin;
mod busca_legendas;
mod preparos;
mod quick_connect;
mod segmentos;
mod trickplay_rota;
pub mod facets;
pub mod images;
pub mod items;
mod legendas_admin;
pub mod playback;
mod reproducao_admin;
mod monitor_reproducao;
pub mod shows;
pub mod stream;
pub mod subtitles;
pub mod system;
pub mod transcoding;
pub mod views;

use crate::{config::AppConfig, db::DbPool};
use axum::{
    body::Body,
    middleware::from_fn_with_state,
    response::Redirect,
    routing::{get, post},
    Router,
};
use std::sync::Arc;
use tower::ServiceExt;
use tower_http::{cors::CorsLayer, services::ServeDir, trace::TraceLayer};

// O caminho sem query evita registrar credenciais como `api_key`.
fn dados_log_requisicao(req: &axum::http::Request<Body>) -> (&str, &str) {
    let range = req
        .headers()
        .get(axum::http::header::RANGE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("-");
    (req.uri().path(), range)
}

pub fn build_router(config: Arc<AppConfig>, pool: DbPool, scan: crate::library::ScanTrigger) -> Router {
    let app_state_tuple = (config.clone(), pool.clone());
    let monitor = monitor_reproducao::Monitor::new(config.recursos.clone());

    let app = Router::new()
        .route("/assets/fontes/geist-latin.woff2", get(admin::fonte_geist))
        .route("/assets/fontes/geist-mono-latin.woff2", get(admin::fonte_geist_mono))
        // 1. System & Discovery
        .route("/System/Info/Public", get(system::get_system_info_public).with_state(config.clone()))
        .route("/System/Info", get(system::get_system_info).with_state(config.clone()))
        .route("/System/Ping", get(system::ping).post(system::ping))
        .route("/Library/Refresh", post(system::refresh_library).with_state(scan.clone()))
        .route("/Items/:id/Refresh", post(system::refresh_library).with_state(scan.clone()))
        .route("/Branding/Configuration", get(system::branding_configuration))
        .route(
            "/DisplayPreferences/:id",
            get(system::get_display_preferences).post(system::save_display_preferences),
        )
        // 2. Authentication (Localhost auto-auth)
        .route("/Users/Public", get(auth::get_public_users).with_state(app_state_tuple.clone()))
        .route("/Users/AuthenticateByName", post(auth::authenticate_by_name).with_state(app_state_tuple.clone()))
        .route("/Users", get(auth::list_users).with_state(app_state_tuple.clone()))
        .route("/Users/New", post(auth::create_user).with_state(app_state_tuple.clone()))
        .route(
            "/Users/:user_id",
            get(auth::get_user_by_id).delete(auth::delete_user).with_state(app_state_tuple.clone()),
        )
        .route(
            "/Users/:user_id/Images/:image_type",
            get(avatars::get_avatar)
                .post(avatars::post_avatar)
                .delete(avatars::delete_avatar)
                .layer(axum::extract::DefaultBodyLimit::max(avatars::MAX_BYTES))
                .with_state(app_state_tuple.clone()),
        )
        .route("/Users/:user_id/Password", post(auth::change_password).with_state(app_state_tuple.clone()))
        .route("/Users/:user_id/Policy", post(auth::update_policy).with_state(app_state_tuple.clone()))
        .route("/Users/Configuration", post(auth::update_configuration_me).with_state(app_state_tuple.clone()))
        .route("/Users/:user_id/Configuration", post(auth::update_configuration).with_state(app_state_tuple.clone()))
        .route("/Users/Me", get(auth::get_current_user).with_state(app_state_tuple.clone()))
        // 3. Views & Libraries
        .route("/Users/:user_id/Views", get(views::get_user_views).with_state(app_state_tuple.clone()))
        // 4. Items & Navigation
        .route("/Users/:user_id/Items", get(items::get_user_items).with_state(app_state_tuple.clone()))
        .route("/Users/:user_id/Items/Resume", get(items::get_resume_items).with_state(app_state_tuple.clone()))
        .route("/Users/:user_id/Items/Latest", get(items::get_latest_items).with_state(app_state_tuple.clone()))
        .route("/Users/:user_id/Items/:id", get(items::get_user_item_by_id).with_state(app_state_tuple.clone()))
        .route("/UserItems/Resume", get(items::get_resume_items_no_user).with_state(app_state_tuple.clone()))
        .route("/Items", get(items::get_items).with_state(app_state_tuple.clone()))
        .route("/Items/:id", get(items::get_item_by_id).with_state(app_state_tuple.clone()))
        // 4a. Séries (itens virtuais agrupados a partir dos episódios)
        .route("/Shows/NextUp", get(shows::get_next_up).with_state(app_state_tuple.clone()))
        .route("/Shows/:id/Seasons", get(shows::get_seasons).with_state(app_state_tuple.clone()))
        .route("/Shows/:id/Episodes", get(shows::get_episodes).with_state(app_state_tuple.clone()))
        // 4b. Imagens (posters locais, backdrops e miniaturas)
        .route("/Items/:id/Images/Primary", get(images::get_primary_image).with_state(app_state_tuple.clone()))
        .route("/Items/:id/Images/Primary/:index", get(images::get_primary_image_indexed).with_state(app_state_tuple.clone()))
        .route("/Items/:id/Images/Backdrop", get(images::get_backdrop_image).with_state(app_state_tuple.clone()))
        .route("/Items/:id/Images/Backdrop/:index", get(images::get_backdrop_image_indexed).with_state(app_state_tuple.clone()))
        .route(
            "/Items/:id/RemoteSearch/Subtitles/:legenda",
            get(busca_legendas::buscar)
                .post(busca_legendas::baixar)
                .with_state(app_state_tuple.clone()),
        )
        // 5. Playback Handshake & Scrobbling
        .route("/Items/:id/PlaybackInfo", get(playback::get_playback_info).post(playback::get_playback_info).with_state(app_state_tuple.clone()))
        .route("/Sessions/Capabilities", post(playback::post_capabilities))
        .route("/Sessions/Capabilities/Full", post(playback::post_capabilities))
        .route("/Sessions/Playing", post(playback::report_playing).with_state(pool.clone()))
        .route("/Sessions/Playing/Ping", post(playback::ping_session))
        .route("/Sessions/Playing/Progress", post(playback::report_progress).with_state(pool.clone()))
        .route("/Sessions/Playing/Stopped", post(playback::report_stopped).with_state(pool.clone()))
        // 5b. Compatibilidade com clientes 10.9+
        .route("/QuickConnect/Enabled", get(quick_connect::ativado).with_state(app_state_tuple.clone()))
        .route("/QuickConnect/Initiate", post(quick_connect::iniciar).with_state(app_state_tuple.clone()))
        .route("/QuickConnect/Connect", get(quick_connect::conectar).with_state(app_state_tuple.clone()))
        .route("/QuickConnect/Authorize", post(quick_connect::autorizar).with_state(app_state_tuple.clone()))
        .route(
            "/Users/AuthenticateWithQuickConnect",
            post(quick_connect::autenticar).with_state(app_state_tuple.clone()),
        )
        .route("/socket", get(compat::socket))
        .route("/System/Configuration/encoding", get(compat::encoding_configuration))
        .route("/Items/:id/Ancestors", get(compat::empty_array))
        .route("/Items/:id/SpecialFeatures", get(compat::empty_array))
        .route("/Items/:id/LocalTrailers", get(compat::empty_array))
        .route("/Users/:user_id/Items/:id/LocalTrailers", get(compat::empty_array))
        .route("/Users/:user_id/Items/:id/SpecialFeatures", get(compat::empty_array))
        .route("/Users/:user_id/Items/:id/Intros", get(compat::empty_query))
        .route("/Branding/Css", get(compat::branding_css))
        .route("/System/Endpoint", get(compat::system_endpoint))
        .route("/UserViews", get(views::get_user_views_all).with_state(app_state_tuple.clone()))
        .route("/Library/MediaFolders", get(views::get_user_views_all).with_state(app_state_tuple.clone()))
        .route("/Items/Latest", get(items::get_latest_items_no_user).with_state(app_state_tuple.clone()))
        .route("/Items/Filters", get(facets::filters).with_state(app_state_tuple.clone()))
        .route("/Items/Filters2", get(facets::filters).with_state(app_state_tuple.clone()))
        .route("/Genres", get(facets::genres).with_state(app_state_tuple.clone()))
        .route("/Studios", get(facets::studios).with_state(app_state_tuple.clone()))
        .route("/Persons", get(facets::persons).with_state(app_state_tuple.clone()))
        .route("/Artists", get(compat::artistas))
        .route("/SyncPlay/List", get(compat::syncplay_list))
        .route("/Search/Hints", get(compat::search_hints))
        .route("/Items/:id/Similar", get(compat::empty_query))
        .route("/Items/:id/Intros", get(compat::empty_query))
        .route("/Items/:id/ThemeMedia", get(compat::theme_media))
        .route("/MediaSegments/:id", get(segmentos::segmentos_do_item).with_state(pool.clone()))
        .route("/Playback/BitrateTest", get(compat::bitrate_test))
        .route("/Sessions", get(compat::sessions_list))
        .route("/Sessions/Logout", post(auth::logout).with_state(app_state_tuple.clone()))
        .route(
            "/UserPlayedItems/:id",
            post(compat::mark_played).delete(compat::mark_unplayed).with_state(pool.clone()),
        )
        .route(
            "/Users/:user_id/PlayedItems/:id",
            post(compat::mark_played_user).delete(compat::mark_unplayed_user).with_state(pool.clone()),
        )
        .route(
            "/UserFavoriteItems/:id",
            post(compat::mark_favorite).delete(compat::unmark_favorite).with_state(pool.clone()),
        )
        .route(
            "/Users/:user_id/FavoriteItems/:id",
            post(compat::mark_favorite_user).delete(compat::unmark_favorite_user).with_state(pool.clone()),
        )
        .route("/Videos/:id/preparado/:chave", get(preparos::servir).with_state(app_state_tuple.clone()))
        .route("/Videos/:id/master.m3u8", get(transcoding::hls_master).with_state(pool.clone()))
        .route("/Videos/:id/main.m3u8", get(transcoding::hls_main).with_state(pool.clone()))
        .route("/Videos/:id/low.m3u8", get(transcoding::hls_low).with_state(pool.clone()))
        .route("/Videos/:id/hls/:key/:file", get(transcoding::hls_segment).with_state(pool.clone()))
        .route("/Items/:id/Download", get(stream::stream_video).with_state(pool.clone()))
        // 6. Direct Play Streaming with Range Requests
        .route("/Videos/:id/stream", get(stream::stream_video).with_state(pool.clone()))
        .route("/Videos/:id/stream.:ext", get(stream::stream_video_with_ext).with_state(pool.clone()))
        .route("/Audio/:id/stream", get(stream::stream_audio).with_state(pool.clone()))
        .route("/Videos/:id/Trickplay/:largura/:arquivo", get(trickplay_rota::folha).with_state(app_state_tuple.clone()))
        .route("/Videos/:id/:source/Subtitles/:index/Stream.:ext", get(subtitles::get_subtitle).with_state(app_state_tuple.clone()))
        .route("/Videos/:id/:source/Subtitles/:index/:start/Stream.:ext", get(subtitles::get_subtitle_from).with_state(app_state_tuple.clone()))
        // Administração (painel /admin e /Library/VirtualFolders*): só rede local
        .merge(admin::router(config.clone(), pool.clone(), scan))
        .layer(axum::Extension(monitor.clone()))
        .layer(from_fn_with_state(monitor, monitor_reproducao::observar_http))
        .layer(axum::Extension(reproducao_admin::Perfis::default()))
        .layer(axum::Extension(preparos::Preparos::default()))
        .layer(axum::Extension(quick_connect::QuickConnect::default()))
        // Toda rota (exceto as públicas) exige token válido; o CORS fica por fora para o preflight passar
        .layer(from_fn_with_state(
            auth::AuthState {
                pool: pool.clone(),
                anonymous_images: config.anonymous_images,
                web_enabled: config.web_dir.is_some(),
            },
            auth::require_user,
        ))
        // O painel pede o idioma das mensagens (X-Rustyfin-Lang); fica por fora da autenticação para valer
        // também nas recusas.
        .layer(axum::middleware::from_fn(idioma_pedido))
        // Allow permissive CORS for web clients and cross-origin mobile apps
        .layer(CorsLayer::permissive())
        .layer(axum::middleware::from_fn(crate::observabilidade::observar_http))
        // Span e eventos em INFO, inclusive com RUST_LOG=rustyfin=info.
        // Nunca registrar query string nem cabeçalhos de autenticação.
        .layer(
            TraceLayer::new_for_http()
                .make_span_with(|req: &axum::http::Request<Body>| {
                    let (path, range) = dados_log_requisicao(req);
                    tracing::info_span!("request", method = %req.method(), path, range)
                })
                .on_request(|_: &axum::http::Request<Body>, _: &tracing::Span| {
                    tracing::info!(
                        "{}",
                        crate::t!("Requisição HTTP recebida", "HTTP request started"),
                    );
                })
                .on_response(
                    |res: &axum::http::Response<Body>,
                     latencia: std::time::Duration,
                     _: &tracing::Span| {
                        tracing::info!(
                            status = res.status().as_u16(),
                            latency_ms = %latencia.as_millis(),
                            "{}",
                            crate::t!("Resposta HTTP iniciada", "HTTP response started"),
                        );
                    },
                ),
        )
        // A camada mais externa: antes de qualquer regra de "rede local", troca o endereço da conexão pelo do cliente real
        // (atrás de um proxy reverso a conexão sempre vem do proxy).
        .layer(from_fn_with_state(Arc::<[crate::proxy::Rede]>::from(config.trusted_proxies.clone()), crate::proxy::resolver_cliente));

    let app = if let Some(web_dir) = &config.web_dir {
        app.route("/", get(|| async { Redirect::temporary("/web/index.html") }))
            .nest_service(
                "/web",
                ServeDir::new(web_dir).append_index_html_on_directories(true),
            )
    } else {
        app
    };

    let roteador = app;
    Router::new().fallback_service(tower::service_fn(move |req: axum::extract::Request| {
        let roteador = roteador.clone();
        async move { roteador.oneshot(normalizar_caminho(req)).await }
    }))
}

/// Templates registrados no router. Os segmentos `:param` são preservados como enviados.
const ROTAS_CANONICAS: &[&str] = &[
    "/assets/fontes/geist-latin.woff2", "/assets/fontes/geist-mono-latin.woff2",
    "/System/Info/Public", "/System/Info", "/System/Ping", "/Library/Refresh",
    "/Items/:id/Refresh", "/Branding/Configuration", "/DisplayPreferences/:id",
    "/Users/Public", "/Users/AuthenticateByName", "/Users", "/Users/New", "/Users/:user_id",
    "/Users/:user_id/Images/:image_type", "/Users/:user_id/Password", "/Users/:user_id/Policy",
    "/Users/Configuration", "/Users/:user_id/Configuration", "/Users/Me", "/Users/:user_id/Views",
    "/Users/:user_id/Items", "/Users/:user_id/Items/Resume", "/Users/:user_id/Items/Latest",
    "/Users/:user_id/Items/:id", "/UserItems/Resume", "/Items", "/Items/:id", "/Shows/NextUp",
    "/Shows/:id/Seasons", "/Shows/:id/Episodes", "/Items/:id/Images/Primary",
    "/Items/:id/Images/Primary/:index", "/Items/:id/Images/Backdrop",
    "/Items/:id/Images/Backdrop/:index", "/Items/:id/RemoteSearch/Subtitles/:legenda",
    "/Items/:id/PlaybackInfo", "/Sessions/Capabilities",
    "/Sessions/Capabilities/Full", "/Sessions/Playing", "/Sessions/Playing/Ping",
    "/Sessions/Playing/Progress", "/Sessions/Playing/Stopped", "/QuickConnect/Enabled",
    "/QuickConnect/Initiate", "/QuickConnect/Connect", "/QuickConnect/Authorize",
    "/Users/AuthenticateWithQuickConnect", "/socket", "/System/Configuration/encoding",
    "/Items/:id/Ancestors", "/Items/:id/SpecialFeatures", "/Items/:id/LocalTrailers",
    "/Users/:user_id/Items/:id/LocalTrailers", "/Users/:user_id/Items/:id/SpecialFeatures",
    "/Users/:user_id/Items/:id/Intros", "/Branding/Css", "/System/Endpoint", "/UserViews",
    "/Library/MediaFolders", "/Items/Latest", "/Items/Filters", "/Items/Filters2", "/Genres",
    "/Studios", "/Persons", "/Artists", "/SyncPlay/List", "/Search/Hints", "/Items/:id/Similar",
    "/Items/:id/Intros", "/Items/:id/ThemeMedia", "/MediaSegments/:id", "/Playback/BitrateTest",
    "/Sessions", "/Sessions/Logout",
    "/UserPlayedItems/:id", "/Users/:user_id/PlayedItems/:id",
    "/UserFavoriteItems/:id", "/Users/:user_id/FavoriteItems/:id",
    "/Videos/:id/preparado/:chave", "/Videos/:id/master.m3u8",
    "/Videos/:id/main.m3u8", "/Videos/:id/low.m3u8", "/Videos/:id/hls/:key/:file",
    "/Items/:id/Download", "/Videos/:id/stream", "/Videos/:id/stream.:ext", "/Audio/:id/stream",
    "/Videos/:id/Trickplay/:largura/:arquivo", "/Videos/:id/:source/Subtitles/:index/Stream.:ext",
    "/Videos/:id/:source/Subtitles/:index/:start/Stream.:ext", "/admin", "/admin/",
    "/admin/favicon.png", "/admin/favicon-dark.png", "/admin/logo.png", "/admin/logo-dark.png",
    "/admin/api/status", "/admin/api/reproducao/perfis", "/admin/api/reproducao/titulos",
    "/admin/api/reproducao/simular", "/admin/api/legendas/:id", "/admin/api/legendas/:id/video",
    "/admin/api/legendas/:id/:indice/previa", "/admin/api/legendas/:id/:indice",
    "/admin/api/acervo", "/admin/api/acervo/:id/capa", "/admin/api/preparos",
    "/admin/api/preparos/:chave", "/admin/api/settings", "/admin/api/browse", "/admin/api/scan",
    "/admin/api/desligar", "/Library/VirtualFolders", "/Library/VirtualFolders/Paths",
    "/Library/VirtualFolders/Name", "/admin/api/folders", "/admin/api/folders/paths",
    "/admin/api/folders/name", "/admin/api/sessions", "/admin/api/sessions/:id",
    "/admin/api/users", "/admin/api/users/:id", "/admin/api/users/:id/avatar",
    "/admin/api/users/:id/password", "/admin/api/users/:id/policy", "/admin/api/users/:id/playback",
    "/admin/api/quickconnect/authorize", "/admin/api/users/:id/rename",
];

/// Restaura o casing dos segmentos literais das rotas sem tocar em IDs, valores dinâmicos ou query.
fn normalizar_caminho(mut req: axum::extract::Request<Body>) -> axum::extract::Request<Body> {
    if let Some(path) = canonicalizar_path(req.uri().path()) {
        let query = req.uri().query().map_or(String::new(), |q| format!("?{q}"));
        if let Ok(uri) = format!("{path}{query}").parse() {
            *req.uri_mut() = uri;
        }
    }
    req
}

fn canonicalizar_path(path: &str) -> Option<String> {
    let mut melhor: Option<(usize, String)> = None;
    // The Roku app asks for `/items/`.
    let sem_barra_final = path.strip_suffix('/').unwrap_or(path);
    let enviados: Vec<_> = sem_barra_final.split('/').collect();
    for rota in ROTAS_CANONICAS {
        let esperados: Vec<_> = rota.split('/').collect();
        if enviados.len() != esperados.len() {
            continue;
        }
        let mut saida: Vec<String> = Vec::with_capacity(enviados.len());
        let mut corresponde = true;
        let mut dinamicos = 0;
        for (enviado, esperado) in enviados.iter().zip(&esperados) {
            if esperado.starts_with(':') {
                dinamicos += 1;
                saida.push((*enviado).to_string());
            } else if let Some((prefixo, _)) = esperado.split_once(':') {
                dinamicos += 1;
                if !enviado.get(..prefixo.len()).is_some_and(|s| s.eq_ignore_ascii_case(prefixo)) {
                    corresponde = false;
                    break;
                }
                saida.push(format!("{prefixo}{}", &enviado[prefixo.len()..]));
            } else if enviado.eq_ignore_ascii_case(esperado) {
                saida.push((*esperado).to_string());
            } else {
                corresponde = false;
                break;
            }
        }
        if corresponde && melhor.as_ref().is_none_or(|(atual, _)| dinamicos < *atual) {
            melhor = Some((dinamicos, saida.join("/")));
        }
    }
    if let Some((_, path)) = melhor {
        return Some(path);
    }
    if path.eq_ignore_ascii_case("/web") || path.eq_ignore_ascii_case("/web/") {
        return Some(path.to_ascii_lowercase());
    }
    if path.get(..5).is_some_and(|prefixo| prefixo.eq_ignore_ascii_case("/web/")) {
        let restante = &path[5..];
        return Some(format!("/web/{restante}"));
    }
    None
}

/// Cabeçalho com que o painel pede o idioma das mensagens de resposta (`en` ou `pt-BR`).
pub const CABECALHO_IDIOMA: &str = "x-rustyfin-lang";

/// Responde à requisição no idioma pedido em [`CABECALHO_IDIOMA`]; sem ele, vale o do servidor.
async fn idioma_pedido(
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    let pedido = req
        .headers()
        .get(CABECALHO_IDIOMA)
        .and_then(|v| v.to_str().ok())
        .and_then(crate::i18n::Idioma::de_codigo);
    match pedido {
        Some(idioma) => crate::i18n::com_idioma(idioma, next.run(req)).await,
        None => next.run(req).await,
    }
}

#[cfg(test)]
mod tests {
    use super::{Body, canonicalizar_path, dados_log_requisicao};
    use axum::http::{HeaderValue, Request, header::RANGE};

    #[test]
    fn log_requisicao_omite_query_e_registra_range() {
        let mut req = Request::builder()
            .uri("/Videos/abc/stream?api_key=segredo")
            .body(Body::empty())
            .unwrap();
        assert_eq!(dados_log_requisicao(&req), ("/Videos/abc/stream", "-"));

        req.headers_mut().insert(RANGE, HeaderValue::from_static("bytes=100-200"));
        assert_eq!(dados_log_requisicao(&req), ("/Videos/abc/stream", "bytes=100-200"));

        req.headers_mut()
            .insert(RANGE, HeaderValue::from_bytes(b"\xff").unwrap());
        assert_eq!(dados_log_requisicao(&req), ("/Videos/abc/stream", "-"));
    }

    #[test]
    fn canonicalizacao_preserva_parametros_dinamicos_e_query_nao_participa() {
        assert_eq!(
            canonicalizar_path("/users/AbCd/ITEMS/latest"),
            Some("/Users/AbCd/Items/Latest".to_string()),
        );
        assert_eq!(
            canonicalizar_path("/users/AbCd/ITEMS/ef01"),
            Some("/Users/AbCd/Items/ef01".to_string()),
        );
        assert_eq!(
            canonicalizar_path("/videos/AaBb/STREAM.MKV"),
            Some("/Videos/AaBb/stream.MKV".to_string()),
        );
        assert_eq!(
            canonicalizar_path("/users/AbCd/favoriteitems/Ef01"),
            Some("/Users/AbCd/FavoriteItems/Ef01".to_string()),
        );
        assert_eq!(canonicalizar_path("/users/ME"), Some("/Users/Me".to_string()));
        assert_eq!(canonicalizar_path("/items/FILTERS"), Some("/Items/Filters".to_string()));
        assert_eq!(canonicalizar_path("/items/"), Some("/Items".to_string()));
        assert_eq!(canonicalizar_path("/web/"), Some("/web/".to_string()));
    }
}
