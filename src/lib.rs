//! Rustyfin: servidor de mídia leve compatível com a API de clientes Jellyfin.
//!
//! A biblioteca concentra toda a lógica (rotas, banco, scanner, transcodificação); o binário
//! (`src/main.rs`) só inicializa o registro de logs, carrega a configuração e sobe o servidor.
//! Isso permite testes de integração em `tests/` e `cargo doc`.

// Primeiro: as macros t!/tf! do i18n valem nos módulos declarados depois dele.
#[macro_use]
pub mod i18n;
pub mod acesso;
mod linha_do_tempo;
pub mod anilist;
pub mod api;
pub mod capitulos;
pub mod cache;
pub mod colecoes;
pub mod config;
pub mod db;
pub mod discovery;
pub mod libraries;
pub mod library;
pub mod metadata;
pub mod models;
pub mod opensubtitles;
pub mod observabilidade;
pub mod parser;
pub mod preferencias;
pub mod proxy;
pub mod recursos;
pub mod scanner;
pub mod settings;
pub mod shutdown;
pub mod transcode;
pub mod trickplay;
pub mod user_data;
pub mod users;
