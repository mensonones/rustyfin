//! Prioridade cooperativa da reprodução sobre operações de manutenção do servidor.
use axum::body::{Body, Bytes};
use hyper::body::{Body as HttpBody, Frame, SizeHint};
use std::{
    pin::Pin,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    task::{Context, Poll},
    time::{Duration, Instant},
};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

const INTERVALO: Duration = Duration::from_millis(500);

#[derive(Debug, Clone)]
pub struct Recursos {
    enabled: bool,
    estado: Arc<Estado>,
}

#[derive(Debug)]
struct Estado {
    fluxos: AtomicUsize,
    ativo_ate: Mutex<Option<Instant>>,
    fundo: Arc<Semaphore>,
}

impl Default for Recursos {
    fn default() -> Self {
        Self::new(true)
    }
}

impl Recursos {
    pub fn new(enabled: bool) -> Self {
        Self {
            enabled,
            estado: Arc::new(Estado {
                fluxos: AtomicUsize::new(0),
                ativo_ate: Mutex::new(None),
                fundo: Arc::new(Semaphore::new(1)),
            }),
        }
    }

    /// O monitor publica a maior validade das reproduções recentes, sem expor credenciais.
    pub(crate) fn atualizar(&self, ate: Option<Instant>) {
        let mut estado = self.estado.ativo_ate.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        *estado = ate;
    }

    /// Verificação leve, inclusive entre blocos de uma leitura em `spawn_blocking`.
    pub fn ocupado_local(&self) -> bool {
        self.enabled
            && (self.estado.fluxos.load(Ordering::Acquire) > 0
                || self.estado.ativo_ate.lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .is_some_and(|ate| ate > Instant::now()))
    }

    pub async fn ocupado(&self) -> bool {
        self.ocupado_local()
            || (self.enabled && crate::transcode::sessoes_hls_ativas().await > 0)
    }

    pub async fn esperar_ocioso(&self) {
        while self.ocupado().await {
            tokio::time::sleep(INTERVALO).await;
        }
    }

    pub async fn esperar_ocupado(&self) {
        while !self.ocupado().await {
            tokio::time::sleep(INTERVALO).await;
        }
    }

    /// Só um trabalho pesado de manutenção por vez, sem disputar os slots da reprodução.
    /// A varredura tem seu próprio limite. O chamador libera a vaga entre unidades de trabalho.
    pub async fn vaga_fundo(&self) -> Option<OwnedSemaphorePermit> {
        loop {
            self.esperar_ocioso().await;
            let permit = self.estado.fundo.clone().acquire_owned().await.ok()?;
            if !self.ocupado().await {
                return Some(permit);
            }
            drop(permit);
        }
    }

    /// Mantém a prioridade até o fim ou descarte do corpo HTTP, mesmo sem relatos do cliente.
    /// Não altera frames, `size_hint`, headers nem carrega o vídeo em memória.
    pub(crate) fn acompanhar(&self, corpo: Body) -> Body {
        if !self.enabled || corpo.is_end_stream() {
            return corpo;
        }
        self.estado.fluxos.fetch_add(1, Ordering::AcqRel);
        Body::new(CorpoAtivo {
            corpo,
            guarda: Some(Guarda(self.estado.clone())),
        })
    }
}

struct Guarda(Arc<Estado>);

impl Drop for Guarda {
    fn drop(&mut self) {
        self.0.fluxos.fetch_sub(1, Ordering::AcqRel);
    }
}

struct CorpoAtivo {
    corpo: Body,
    guarda: Option<Guarda>,
}

impl HttpBody for CorpoAtivo {
    type Data = Bytes;
    type Error = axum::Error;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Self::Data>, Self::Error>>> {
        let frame = Pin::new(&mut self.corpo).poll_frame(cx);
        if matches!(&frame, Poll::Ready(None | Some(Err(_)))) || self.corpo.is_end_stream() {
            self.guarda = None;
        }
        frame
    }

    fn size_hint(&self) -> SizeHint {
        self.corpo.size_hint()
    }

    fn is_end_stream(&self) -> bool {
        self.corpo.is_end_stream()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn preserva_o_corpo_e_libera_prioridade_no_fim_ou_desconexao() {
        let r = Recursos::default();
        let corpo = r.acompanhar(Body::from("abc"));
        let outro = r.acompanhar(Body::from("def"));
        assert!(r.ocupado_local());
        assert_eq!(corpo.size_hint().exact(), Some(3));
        assert_eq!(axum::body::to_bytes(corpo, 3).await.unwrap().as_ref(), b"abc");
        assert!(r.ocupado_local());
        drop(outro);
        assert!(!r.ocupado_local());
        let desligado = Recursos::new(false);
        let corpo = desligado.acompanhar(Body::from("abc"));
        assert!(!desligado.ocupado_local());
        drop(corpo);
    }

    #[tokio::test]
    async fn aguarda_reproducao_e_serializa_manutencao() {
        let r = Recursos::default();
        r.atualizar(Some(Instant::now() + Duration::from_secs(120)));
        assert!(r.ocupado_local());
        let tarefa = tokio::spawn({
            let r = r.clone();
            async move { r.vaga_fundo().await.unwrap() }
        });
        tokio::task::yield_now().await;
        assert!(!tarefa.is_finished());
        r.atualizar(None);
        let permit = tokio::time::timeout(Duration::from_secs(3), tarefa).await.unwrap().unwrap();
        assert!(r.estado.fundo.try_acquire().is_err());
        drop(permit);
        assert!(r.estado.fundo.try_acquire().is_ok());
        r.atualizar(Some(Instant::now().checked_sub(Duration::from_secs(1)).unwrap()));
        assert!(!r.ocupado_local());
    }
}
