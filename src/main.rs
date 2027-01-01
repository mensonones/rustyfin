use rustyfin::{
    api, config::AppConfig, db, discovery, libraries, library, settings, t, tf, transcode, user_data, users,
};
use std::sync::Arc;
use tracing::info;
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    rustyfin::observabilidade::iniciar();
    // Initialize logging
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "rustyfin=info,tower_http=debug".into()),
        )
        .with(tracing_subscriber::fmt::layer())
        .with(rustyfin::observabilidade::Camada)
        .init();

    info!("{}", t!(
        "Iniciando Rustyfin (Jellyfin compatível em Rust)...",
        "Starting Rustyfin (Jellyfin-compatible, in Rust)...",
    ));
    info!("{}", tf!(
        "Idioma das mensagens: {} (RUSTYFIN_LANG muda).",
        "Message language: {} (RUSTYFIN_LANG changes it).",
        rustyfin::i18n::do_servidor().codigo()
    ));

    // Load configuration
    let config = Arc::new(AppConfig::load());
    info!("{}", tf!("ID do Servidor: {}", "Server ID: {}", config.server_id));
    info!("{}", tf!("Pastas monitoradas: {:?}", "Watched folders: {:?}", config.media_directories));

    // Initialize database
    let pool = db::init_db(&config.database_url).await?;
    info!("{}", t!(
        "Banco de dados SQLite inicializado com sucesso (modo WAL).",
        "SQLite database initialized (WAL mode).",
    ));

    user_data::migrar(&pool, &config.cache_dir, &config.user_data_dir).await?;

    // Bibliotecas e configurações vivem no banco; o ambiente só define os valores iniciais.
    libraries::seed_if_empty(&pool, &config).await?;
    settings::load(&pool, &config).await;
    users::ensure_seed_admin(&pool).await?;

    transcode::init(&config).await;
    discovery::spawn(config.clone());
    rustyfin::cache::iniciar(config.clone());

    // Scan inicial + periódico + sob demanda (/Library/Refresh), com metadados TMDB opcionais
    let scan_trigger: library::ScanTrigger = Arc::new(tokio::sync::Notify::new());
    library::spawn_autoscan(pool.clone(), config.clone(), scan_trigger.clone());
    if settings::tmdb_api_key().is_none() {
        info!("{}", t!(
            "TMDB_API_KEY não definida: metadados online desativados.",
            "TMDB_API_KEY not set: online metadata off.",
        ));
    }

    // Build API Router
    let app = api::build_router(config.clone(), pool.clone(), scan_trigger);

    // Bind server to port 8096
    let bind_addr = format!("{}:{}", config.host, config.port);
    let listener = tokio::net::TcpListener::bind(&bind_addr).await?;

    println!();
    println!("===========================================================");
    println!("{}", t!("  🦀 Rustyfin rodando com sucesso!", "  🦀 Rustyfin is running!"));
    println!("{}", tf!(
        "  URL Local:   http://localhost:{}",
        "  Local URL:   http://localhost:{}",
        config.port,
    ));
    println!("{}", tf!("  Escutando em: http://{bind_addr}", "  Listening on: http://{bind_addr}"));
    println!("{}", t!(
        "  Compatível com: Moonfin, Swiftfin, Findroid, Web",
        "  Works with:  Moonfin, Swiftfin, Findroid, Web",
    ));
    println!("{}", t!(
        "  Usuários:    gerencie em /admin (Admin criado sem senha)",
        "  Users:       manage them at /admin (Admin created without a password)"
    ));
    println!("{}", tf!(
        "  Painel:      http://localhost:{}/admin",
        "  Panel:       http://localhost:{}/admin",
        config.port,
    ));
    println!("===========================================================");
    println!();

    // `docker stop` e o systemd mandam SIGTERM: sem tratá-lo, o processo (PID 1 no container) o ignora e o
    // Docker só o encerra com SIGKILL depois do prazo, o que atrasa todo reinício.
    tokio::select! {
        resultado = serve(listener, app) => resultado,
        () = shutdown_signal() => {
            info!("{}", t!(
                "Sinal de encerramento recebido: parando as transcodificações e fechando o banco.",
                "Shutdown signal received: stopping transcodes and closing the database."
            ));
            transcode::shutdown().await;
            // Encerra o SQLite (checkpoint do WAL) sem esperar para sempre por uma conexão presa.
            let _ = tokio::time::timeout(std::time::Duration::from_secs(2), pool.close()).await;
            Ok(())
        }
    }
}

/// Espera o pedido de desligamento: SIGTERM, SIGINT (Ctrl+C) ou o pedido interno (`/admin/api/desligar`).
async fn shutdown_signal() {
    tokio::select! {
        () = sinal_do_sistema() => {}
        () = rustyfin::shutdown::DESLIGAR.notified() => {}
    }
}

/// Espera SIGTERM ou SIGINT (Ctrl+C); fora do Unix, só o Ctrl+C.
async fn sinal_do_sistema() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        match (signal(SignalKind::terminate()), signal(SignalKind::interrupt())) {
            (Ok(mut term), Ok(mut int)) => {
                tokio::select! {
                    _ = term.recv() => {}
                    _ = int.recv() => {}
                }
            }
            _ => std::future::pending::<()>().await,
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}

/// Servidor HTTP com nomes de cabeçalho em `Title-Case` (como o Kestrel do Jellyfin): o hyper os envia
/// em minúsculas, e players de TV com leitor de cabeçalhos simples podem não reconhecer `Accept-Ranges`.
async fn serve(listener: tokio::net::TcpListener, app: axum::Router) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    use hyper_util::{
        rt::{TokioExecutor, TokioIo},
        server::conn::auto::Builder,
    };
    use tower::Service;

    let mut make_service = app.into_make_service_with_connect_info::<std::net::SocketAddr>();
    loop {
        let (socket, remote) = match listener.accept().await {
            Ok(c) => c,
            Err(e) => {
                tracing::warn!("{}", tf!("accept falhou: {e}", "accept failed: {e}"));
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                continue;
            }
        };
        let _ = socket.set_nodelay(true);
        let svc = match make_service.call(remote).await {
            Ok(s) => s,
            Err(never) => match never {},
        };
        tokio::spawn(async move {
            let hyper_svc = hyper::service::service_fn(move |req: axum::extract::Request<hyper::body::Incoming>| {
                svc.clone().call(req)
            });
            let mut builder = Builder::new(TokioExecutor::new());
            builder.http1().title_case_headers(true);
            let _ = builder
                .serve_connection_with_upgrades(TokioIo::new(socket), hyper_svc)
                .await;
        });
    }
}
