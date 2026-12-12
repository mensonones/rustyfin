//! Idioma das mensagens do servidor (logs, erros da API, ícone da bandeja): português ou inglês.
//!
//! O idioma é escolhido uma vez, na primeira mensagem: inglês, salvo `RUSTYFIN_LANG=pt-BR` (ou `pt`). O idioma do
//! sistema não conta, para o comportamento ser o mesmo no Docker, no Windows e no Linux.
//!
//! O painel pede o idioma dele no cabeçalho `X-Rustyfin-Lang`: as mensagens das respostas dessa requisição seguem
//! esse idioma (veja [`com_idioma`]); os logs continuam no idioma do servidor, salvo os emitidos durante ela.
//!
//! No código, cada texto é escrito nos dois idiomas: `t!("português", "English")`, ou `tf!` com os argumentos de
//! `format!` (`tf!("{n} arquivos", "{n} files")`).

use std::future::Future;
use std::sync::atomic::{AtomicU8, Ordering};

/// Os idiomas das mensagens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Idioma {
    Pt,
    En,
}

const INDEFINIDO: u8 = 0;
static GLOBAL: AtomicU8 = AtomicU8::new(INDEFINIDO);

tokio::task_local! {
    static DA_REQUISICAO: Idioma;
}

impl Idioma {
    /// Interpreta um código de idioma (`pt`, `pt-BR`, `pt_BR.UTF-8`, `en-US`, `EN`...). Só português e inglês.
    pub fn de_codigo(codigo: &str) -> Option<Idioma> {
        let base = codigo.trim().split(['-', '_', '.', '@']).next()?.to_ascii_lowercase();
        match base.as_str() {
            "pt" => Some(Idioma::Pt),
            "en" => Some(Idioma::En),
            _ => None,
        }
    }

    /// Código BCP 47 do idioma.
    pub fn codigo(self) -> &'static str {
        match self {
            Idioma::Pt => "pt-BR",
            Idioma::En => "en",
        }
    }

    fn de_u8(valor: u8) -> Option<Idioma> {
        match valor {
            1 => Some(Idioma::Pt),
            2 => Some(Idioma::En),
            _ => None,
        }
    }

    fn para_u8(self) -> u8 {
        match self {
            Idioma::Pt => 1,
            Idioma::En => 2,
        }
    }
}

/// Idioma pelo valor de `RUSTYFIN_LANG`: português só se pedido; vazio, ausente ou desconhecido vira inglês.
fn escolher(rustyfin_lang: Option<&str>) -> Idioma {
    rustyfin_lang.and_then(Idioma::de_codigo).unwrap_or(Idioma::En)
}

/// Idioma da subida: o de `RUSTYFIN_LANG`, ou inglês.
pub fn detectar() -> Idioma {
    escolher(std::env::var("RUSTYFIN_LANG").ok().as_deref())
}

/// Fixa o idioma do servidor (a bandeja usa o `rustyfin.env`; os testes, português).
pub fn definir(idioma: Idioma) {
    GLOBAL.store(idioma.para_u8(), Ordering::Relaxed);
}

/// Idioma do servidor: o dos logs e o padrão das respostas. Nos testes de unidade, português.
pub fn do_servidor() -> Idioma {
    if let Some(idioma) = Idioma::de_u8(GLOBAL.load(Ordering::Relaxed)) {
        return idioma;
    }
    let idioma = if cfg!(test) { Idioma::Pt } else { detectar() };
    // Outra thread pode ter definido antes: vale o que já estiver gravado.
    match GLOBAL.compare_exchange(INDEFINIDO, idioma.para_u8(), Ordering::Relaxed, Ordering::Relaxed) {
        Ok(_) => idioma,
        Err(atual) => Idioma::de_u8(atual).unwrap_or(idioma),
    }
}

/// Idioma da mensagem que está sendo montada: o da requisição em curso, se ela pediu um, senão o do servidor.
pub fn atual() -> Idioma {
    DA_REQUISICAO.try_with(|idioma| *idioma).unwrap_or_else(|_| do_servidor())
}

/// Roda `tarefa` com as mensagens em `idioma` (as tarefas criadas com `tokio::spawn` dentro dela não herdam).
pub async fn com_idioma<F: Future>(idioma: Idioma, tarefa: F) -> F::Output {
    DA_REQUISICAO.scope(idioma, tarefa).await
}

/// Escolhe o texto pelo idioma atual: `t!("português", "English")`.
#[macro_export]
macro_rules! t {
    ($pt:expr, $en:expr $(,)?) => {
        match $crate::i18n::atual() {
            $crate::i18n::Idioma::Pt => $pt,
            $crate::i18n::Idioma::En => $en,
        }
    };
}

/// Como [`t!`], com os argumentos de `format!`: `tf!("{n} arquivos", "{n} files")` ou `tf!("{} itens", "{} items", n)`.
#[macro_export]
macro_rules! tf {
    ($pt:literal, $en:literal $(, $($arg:tt)*)?) => {
        match $crate::i18n::atual() {
            $crate::i18n::Idioma::Pt => format!($pt $(, $($arg)*)?),
            $crate::i18n::Idioma::En => format!($en $(, $($arg)*)?),
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codigos() {
        assert_eq!(Idioma::de_codigo("pt-BR"), Some(Idioma::Pt));
        assert_eq!(Idioma::de_codigo("pt_BR.UTF-8"), Some(Idioma::Pt));
        assert_eq!(Idioma::de_codigo("PT"), Some(Idioma::Pt));
        assert_eq!(Idioma::de_codigo(" en-US "), Some(Idioma::En));
        assert_eq!(Idioma::de_codigo("es-ES"), None);
        assert_eq!(Idioma::de_codigo(""), None);
    }

    #[test]
    fn escolha() {
        assert_eq!(escolher(Some("en")), Idioma::En);
        assert_eq!(escolher(Some("pt-BR")), Idioma::Pt);
        assert_eq!(escolher(Some("pt_BR.UTF-8")), Idioma::Pt);
        assert_eq!(escolher(Some("de-DE")), Idioma::En);
        assert_eq!(escolher(Some("")), Idioma::En);
        assert_eq!(escolher(None), Idioma::En);
    }

    #[tokio::test]
    async fn idioma_da_requisicao() {
        let fora = atual();
        let dentro = com_idioma(Idioma::En, async { tf!("{} arquivos", "{} files", 3) }).await;
        assert_eq!(dentro, "3 files");
        assert_eq!(com_idioma(Idioma::Pt, async { t!("olá", "hello") }).await, "olá");
        assert_eq!(atual(), fora);
    }
}
