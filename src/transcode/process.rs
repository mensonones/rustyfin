use axum::body::Bytes;
use futures_core::Stream;
use std::{
    ffi::OsString,
    future::Future,
    io,
    path::Path,
    pin::Pin,
    process::{ExitStatus, Stdio},
    task::{Context, Poll},
    time::Duration,
};
use tokio::{
    io::AsyncReadExt,
    process::{Child, ChildStdout, Command},
    sync::OwnedSemaphorePermit,
    time::timeout,
};
use tokio_util::io::ReaderStream;
use tracing::warn;

use super::{Hw, Settings, SETTINGS, SLOTS, TranscodeParams, build_args};

const START_TIMEOUT: Duration = Duration::from_secs(20);
const STOP_TIMEOUT: Duration = Duration::from_secs(3);
// Um cabeçalho de contêiner pode sair antes de o encoder de hardware falhar.
const START_BUFFER: usize = 16 * 1024;

#[derive(Debug)]
pub enum SpawnError {
    Unavailable,
    Busy,
    Io(String),
}

pub(super) fn settings() -> Result<&'static Settings, SpawnError> {
    match SETTINGS.get() {
        Some(s) if s.available => Ok(s),
        _ => Err(SpawnError::Unavailable),
    }
}

pub(super) fn acquire_slot() -> Result<OwnedSemaphorePermit, SpawnError> {
    SLOTS
        .get()
        .ok_or(SpawnError::Unavailable)?
        .clone()
        .try_acquire_owned()
        .map_err(|_| SpawnError::Busy)
}

/// Aguarda a saída antes de reutilizar a vaga ou o diretório de uma sessão.
pub(super) async fn encerrar(child: &mut Child) -> io::Result<()> {
    if child.try_wait()?.is_some() {
        return Ok(());
    }
    timeout(STOP_TIMEOUT, child.kill()).await.map_err(|_| {
        io::Error::new(io::ErrorKind::TimedOut, t!(
            "Timeout ao encerrar ffmpeg", "Timeout stopping ffmpeg"
        ))
    })?
}

fn validar_saida(status: ExitStatus) -> io::Result<()> {
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(tf!(
            "ffmpeg terminou com erro: {status}", "ffmpeg exited with error: {status}"
        )))
    }
}

type EsperaSaida = Pin<Box<dyn Future<Output = io::Result<()>> + Send>>;

/// Saída do ffmpeg como stream HTTP. A vaga acompanha a conexão, inclusive durante o fallback.
pub struct ProcessStream {
    inicio: Option<Bytes>,
    inner: ReaderStream<ChildStdout>,
    child: Option<Child>,
    espera: Option<EsperaSaida>,
    _permit: OwnedSemaphorePermit,
}

impl Stream for ProcessStream {
    type Item = io::Result<Bytes>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        if let Some(inicio) = self.inicio.take() {
            return Poll::Ready(Some(Ok(inicio)));
        }
        if self.espera.is_none() {
            match Pin::new(&mut self.inner).poll_next(cx) {
                Poll::Ready(None) => {
                    let Some(mut child) = self.child.take() else { return Poll::Ready(None) };
                    // EOF no pipe não garante sucesso do ffmpeg. Não deixe uma resposta truncada
                    // parecer um fim normal, nem segure a conexão se o processo não sair.
                    self.espera = Some(Box::pin(async move {
                        let status = timeout(STOP_TIMEOUT, child.wait()).await.map_err(|_| {
                            io::Error::new(io::ErrorKind::TimedOut, t!(
                                "ffmpeg não terminou após EOF", "ffmpeg did not exit after EOF"
                            ))
                        })??;
                        validar_saida(status)
                    }));
                }
                other => return other,
            }
        }
        let Some(espera) = self.espera.as_mut() else { return Poll::Ready(None) };
        match espera.as_mut().poll(cx) {
            Poll::Pending => Poll::Pending,
            Poll::Ready(resultado) => {
                self.espera = None;
                if let Err(erro) = resultado {
                    warn!("{}", tf!(
                        "Stream progressivo interrompido: {erro}",
                        "Progressive stream interrupted: {erro}"
                    ));
                    Poll::Ready(Some(Err(erro)))
                } else {
                    Poll::Ready(None)
                }
            }
        }
    }
}

struct ProcessoPreparado {
    child: Child,
    stdout: ChildStdout,
    inicio: Bytes,
}

// Confirma uma saída inicial sem carregar o vídeo inteiro. Para hardware, espera até 16 KiB
// (ou EOF bem-sucedido de um arquivo curto), permitindo descartar cabeçalhos de uma tentativa falha.
async fn ler_inicio(
    child: &mut Child, stdout: &mut ChildStdout, hardware: bool,
) -> io::Result<Bytes> {
    let mut buffer = vec![0; START_BUFFER];
    let mut lidos = 0;
    while lidos < buffer.len() {
        let n = stdout.read(&mut buffer[lidos..]).await?;
        if n == 0 {
            validar_saida(child.wait().await?)?;
            break;
        }
        lidos += n;
        if !hardware {
            break;
        }
    }
    if lidos == 0 {
        return Err(io::Error::other(t!("ffmpeg sem saída", "ffmpeg produced no output")));
    }
    buffer.truncate(lidos);
    Ok(Bytes::from(buffer))
}

struct FalhaInicio {
    erro: SpawnError,
    /// Não inicie outro processo se não foi possível confirmar a saída do anterior.
    encerrado: bool,
}

async fn iniciar(
    ffmpeg: &str, args: &[OsString], hardware: bool, prazo: Duration,
) -> Result<ProcessoPreparado, FalhaInicio> {
    let mut child = Command::new(ffmpeg)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| FalhaInicio { erro: SpawnError::Io(e.to_string()), encerrado: false })?;
    let mut stdout = child.stdout.take().ok_or_else(|| FalhaInicio {
        erro: SpawnError::Io(t!("sem stdout", "no stdout").into()),
        encerrado: false,
    })?;
    let resultado = timeout(prazo, ler_inicio(&mut child, &mut stdout, hardware)).await;
    let erro = match resultado {
        Ok(Ok(inicio)) => return Ok(ProcessoPreparado { child, stdout, inicio }),
        Ok(Err(erro)) => erro.to_string(),
        Err(_) => t!("Timeout na saída inicial do ffmpeg", "Timeout waiting for ffmpeg output").into(),
    };
    let encerrado = encerrar(&mut child).await.is_ok();
    Err(FalhaInicio { erro: SpawnError::Io(erro), encerrado })
}

async fn abrir_progressivo(
    ffmpeg: &str, encoder: &str, video_copy: bool, permit: OwnedSemaphorePermit,
    prazo: Duration, args: impl Fn(&str) -> Vec<OsString>,
) -> Result<ProcessStream, SpawnError> {
    let hardware = !video_copy && Hw::from_encoder(encoder).is_some();
    let resultado = iniciar(ffmpeg, &args(encoder), hardware, prazo).await;
    let processo = match resultado {
        Ok(processo) => processo,
        Err(falha) if hardware && falha.encerrado => {
            warn!("{}", tf!(
                "Falha inicial do encoder {encoder}; tentando libx264 no stream progressivo.",
                "Encoder {encoder} failed at startup; retrying progressive stream with libx264."
            ));
            iniciar(ffmpeg, &args("libx264"), false, prazo).await.map_err(|f| f.erro)?
        }
        Err(falha) => return Err(falha.erro),
    };
    // Nenhum byte da tentativa anterior chegou ao HTTP: não mistura contêineres.
    Ok(ProcessStream {
        inicio: Some(processo.inicio),
        inner: ReaderStream::with_capacity(processo.stdout, 256 * 1024),
        child: Some(processo.child),
        espera: None,
        _permit: permit,
    })
}

pub async fn spawn_progressive(input: &Path, p: &TranscodeParams) -> Result<ProcessStream, SpawnError> {
    let s = settings()?;
    let permit = acquire_slot()?;
    abrir_progressivo(&s.ffmpeg, &s.encoder, p.video_copy, permit, START_TIMEOUT, |encoder| {
        build_args(encoder, input, p, None)
    }).await
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::{future::poll_fn, sync::Arc};
    use tokio::sync::Semaphore;

    fn shell(script: &str) -> Vec<OsString> {
        ["-c", script].into_iter().map(OsString::from).collect()
    }

    async fn coletar(mut stream: ProcessStream) -> io::Result<Vec<u8>> {
        let mut bytes = Vec::new();
        while let Some(bloco) = poll_fn(|cx| Pin::new(&mut stream).poll_next(cx)).await {
            bytes.extend_from_slice(&bloco?);
        }
        Ok(bytes)
    }

    #[tokio::test]
    async fn falha_hardware_descarta_prefixo_e_reserva_a_mesma_vaga() {
        let sem = Arc::new(Semaphore::new(1));
        let stream = abrir_progressivo(
            "sh", "h264_vaapi", false, sem.clone().try_acquire_owned().unwrap(),
            Duration::from_secs(5), |encoder| {
                if encoder == "libx264" { shell("printf software") }
                else { shell("printf cabecalho; exit 1") }
            },
        ).await.unwrap();
        assert_eq!(sem.available_permits(), 0);
        assert_eq!(coletar(stream).await.unwrap(), b"software");
        assert_eq!(sem.available_permits(), 1);
    }

    #[tokio::test]
    async fn remux_e_software_nao_tentam_outro_encoder() {
        for (encoder, video_copy) in [("h264_qsv", true), ("libx264", false)] {
            let sem = Arc::new(Semaphore::new(1));
            let tentativas = std::cell::Cell::new(0);
            let resultado = abrir_progressivo(
                "sh", encoder, video_copy, sem.clone().try_acquire_owned().unwrap(),
                Duration::from_secs(5), |_| {
                    tentativas.set(tentativas.get() + 1);
                    shell("exit 1")
                },
            ).await;
            assert!(resultado.is_err());
            assert_eq!(tentativas.get(), 1);
            assert_eq!(sem.available_permits(), 1);
        }
    }

    #[tokio::test]
    async fn timeout_de_inicio_encerra_hardware_antes_do_fallback() {
        let sem = Arc::new(Semaphore::new(1));
        let stream = abrir_progressivo(
            "sh", "h264_qsv", false, sem.clone().try_acquire_owned().unwrap(),
            Duration::from_secs(1), |encoder| {
                if encoder == "libx264" { shell("printf ok") }
                else { shell("exec sleep 10") }
            },
        ).await.unwrap();
        assert_eq!(coletar(stream).await.unwrap(), b"ok");
        assert_eq!(sem.available_permits(), 1);
    }

    #[tokio::test]
    async fn falha_nas_duas_tentativas_nao_responde_com_stream_vazio() {
        let sem = Arc::new(Semaphore::new(1));
        let tentativas = std::cell::Cell::new(0);
        let resultado = abrir_progressivo(
            "sh", "h264_mediacodec", false, sem.clone().try_acquire_owned().unwrap(),
            Duration::from_secs(5), |_| {
                tentativas.set(tentativas.get() + 1);
                shell("exit 1")
            },
        ).await;
        assert!(resultado.is_err());
        assert_eq!(tentativas.get(), 2);
        assert_eq!(sem.available_permits(), 1);
    }

    #[tokio::test]
    async fn erro_depois_da_saida_inicial_nao_vira_eof_normal() {
        let sem = Arc::new(Semaphore::new(1));
        let stream = abrir_progressivo(
            "sh", "libx264", false, sem.clone().try_acquire_owned().unwrap(),
            Duration::from_secs(5), |_| shell("printf dados; exit 1"),
        ).await.unwrap();
        assert!(coletar(stream).await.is_err());
        assert_eq!(sem.available_permits(), 1);
    }

    #[tokio::test]
    async fn hardware_bem_sucedido_e_desconexao_liberam_a_vaga() {
        let sem = Arc::new(Semaphore::new(1));
        let stream = abrir_progressivo(
            "sh", "h264_qsv", false, sem.clone().try_acquire_owned().unwrap(),
            Duration::from_secs(5), |encoder| {
                assert_eq!(encoder, "h264_qsv");
                shell("printf ok")
            },
        ).await.unwrap();
        assert_eq!(coletar(stream).await.unwrap(), b"ok");
        let stream = abrir_progressivo(
            "sh", "libx264", false, sem.clone().try_acquire_owned().unwrap(),
            Duration::from_secs(5), |_| shell("printf ok; exec sleep 10"),
        ).await.unwrap();
        drop(stream);
        assert_eq!(sem.available_permits(), 1);
    }
}
