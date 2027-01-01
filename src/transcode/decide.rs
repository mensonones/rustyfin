use crate::models::{CodecProfile, DeviceProfile, MediaStream, ProfileCondition};

use super::{AUDIO_BITRATE, ABR_MAX_VIDEO_BITRATE, ABR_MIN_VIDEO_BITRATE};


#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Container {
    Mkv,
    Mp4,
    Ts,
}

impl Container {
    pub fn from_name(name: &str) -> Option<Self> {
        match name.trim().to_lowercase().as_str() {
            "mkv" | "matroska" => Some(Self::Mkv),
            "mp4" | "m4v" => Some(Self::Mp4),
            "ts" | "mpegts" => Some(Self::Ts),
            _ => None,
        }
    }
    pub fn ext(self) -> &'static str {
        match self {
            Self::Mkv => "mkv",
            Self::Mp4 => "mp4",
            Self::Ts => "ts",
        }
    }
    pub fn mime(self) -> &'static str {
        match self {
            Self::Mkv => "video/x-matroska",
            Self::Mp4 => "video/mp4",
            Self::Ts => "video/mp2t",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranscodePlan {
    pub video_copy: bool,
    pub audio_copy: bool,
    pub container: Container,
    pub hls: bool,
    pub video_bitrate: Option<i64>,
    pub abr: bool,
    /// Canais do áudio recodificado quando o cliente aceita surround; `None` = estéreo.
    pub audio_channels: Option<i32>,
}

impl TranscodePlan {
    pub fn enable_abr(&mut self, height: Option<i32>, source_bitrate: Option<i64>) {
        if !self.hls || self.video_copy || height.is_none_or(|h| h < 360) {
            return;
        }
        let budget = self.video_bitrate.or_else(|| source_bitrate.map(|b| b - audio_bitrate(self.audio_channels)));
        if let Some(ladder) = budget.and_then(AbrLadder::new) {
            self.video_bitrate = Some(ladder.high);
            self.abr = true;
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AbrLadder {
    pub high: i64,
    pub low: i64,
}

impl AbrLadder {
    pub(super) fn new(video_bitrate: i64) -> Option<Self> {
        let high = video_bitrate.min(ABR_MAX_VIDEO_BITRATE);
        (high >= ABR_MIN_VIDEO_BITRATE).then_some(Self { high, low: high / 2 })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Plan {
    Direct,
    Transcode(TranscodePlan),
}

pub struct SourceInfo<'a> {
    pub container: Option<&'a str>,
    pub video_codec: Option<&'a str>,
    pub audio_codec: Option<&'a str>,
    pub bitrate: Option<i64>,
    /// Faixas com os detalhes usados pelos `CodecProfiles`.
    pub video: Option<&'a MediaStream>,
    pub audio: Option<&'a MediaStream>,
}

pub struct RequestOptions {
    pub enable_direct_play: bool,
    pub enable_transcoding: bool,
    pub max_bitrate: Option<i64>,
}

fn norm_codec(c: &str) -> String {
    match c.trim().to_lowercase().as_str() {
        "h265" | "hevc" => "hevc".into(),
        "avc" | "h264" => "h264".into(),
        "dca" => "dts".into(),
        "ac-3" => "ac3".into(),
        "e-ac-3" | "eac-3" => "eac3".into(),
        other => other.into(),
    }
}

fn norm_container(c: &str) -> String {
    match c.trim().to_lowercase().as_str() {
        "m4v" | "mov" => "mp4".into(),
        "matroska" => "mkv".into(),
        "mpegts" => "ts".into(),
        other => other.into(),
    }
}

/// Bitrate do AAC: 64 kbps por canal no surround, o padrão no estéreo.
pub(super) fn audio_bitrate(channels: Option<i32>) -> i64 {
    channels.map_or(AUDIO_BITRATE, |c| i64::from(c) * 64_000)
}

/// Lista de perfil ("h264,hevc"): vazia/ausente = qualquer valor.
fn list_allows(list: Option<&str>, value: &str, norm: fn(&str) -> String) -> bool {
    match list.map(str::trim) {
        None | Some("") => true,
        Some(l) => {
            let v = norm(value);
            l.split(',').any(|item| norm(item) == v)
        }
    }
}

fn is_video(kind: Option<&str>) -> bool {
    kind.is_none_or(|k| k.eq_ignore_ascii_case("Video"))
}

/// Valor da faixa para uma propriedade de condição. `None` = desconhecido.
/// `Width`/`Height` ficam de fora: o transcode ainda não redimensiona.
fn property(stream: &MediaStream, name: &str) -> Option<String> {
    match name {
        "VideoBitDepth" => stream.bit_depth.map(|v| v.to_string()),
        "VideoLevel" => stream.level.map(|v| v.to_string()),
        "VideoProfile" => stream.profile.clone(),
        "VideoRangeType" => stream.bit_depth.map(|_| {
            match stream.color_transfer.as_deref() {
                Some("smpte2084") => "HDR10",
                Some("arib-std-b67") => "HLG",
                _ => "SDR",
            }
            .to_string()
        }),
        "AudioChannels" => stream.channels.map(|v| v.to_string()),
        _ => None,
    }
}

fn supported(name: &str) -> bool {
    matches!(
        name,
        "VideoBitDepth" | "VideoLevel" | "VideoProfile" | "VideoRangeType" | "AudioChannels"
    )
}

fn holds(condition: &ProfileCondition, stream: &MediaStream) -> bool {
    let name = condition.property.as_deref().unwrap_or("");
    if !supported(name) {
        return true;
    }
    let Some(actual) = property(stream, name) else {
        return !condition.is_required.unwrap_or(false);
    };
    let expected = condition.value.as_deref().unwrap_or("");
    let equals = |v: &str| v.trim().eq_ignore_ascii_case(actual.trim());
    let numbers = || Some((actual.parse::<f64>().ok()?, expected.trim().parse::<f64>().ok()?));
    match condition.condition.as_deref().unwrap_or("") {
        "Equals" => equals(expected),
        "NotEquals" => !equals(expected),
        "EqualsAny" => expected.split('|').any(equals),
        "LessThanEqual" => numbers().is_none_or(|(a, e)| a <= e),
        "GreaterThanEqual" => numbers().is_none_or(|(a, e)| a >= e),
        _ => true,
    }
}

/// A faixa respeita os `CodecProfiles` do tipo pedido?
fn within_limits(
    profile: &DeviceProfile,
    kind: &str,
    codec: &str,
    container: &str,
    stream: Option<&MediaStream>,
) -> bool {
    let Some(stream) = stream else { return true };
    let applies = |p: &&CodecProfile| {
        p.r#type.as_deref().is_some_and(|t| t.eq_ignore_ascii_case(kind))
            && list_allows(p.codec.as_deref(), codec, norm_codec)
            && (container.is_empty()
                || list_allows(p.container.as_deref(), container, norm_container))
            && p.apply_conditions.iter().flatten().all(|c| holds(c, stream))
    };
    profile
        .codec_profiles
        .iter()
        .flatten()
        .filter(applies)
        .all(|p| p.conditions.iter().flatten().all(|c| holds(c, stream)))
}

/// Canais do AAC recodificado: surround só quando o perfil de transcodificação declara.
fn surround_channels(profile: &DeviceProfile, source: Option<&MediaStream>) -> Option<i32> {
    let source = source?;
    let max = profile
        .transcoding_profiles
        .iter()
        .find(|t| is_video(t.r#type.as_deref()))?
        .max_audio_channels
        .as_ref()
        .and_then(|v| v.as_i64().or_else(|| v.as_str()?.trim().parse().ok()))?;
    let channels = i64::from(source.channels?).min(max).min(6) as i32;
    if channels <= 2 {
        return None;
    }
    let output = MediaStream { channels: Some(channels), ..MediaStream::basic("aac", "Audio", 0) };
    within_limits(profile, "VideoAudio", "aac", "", Some(&output)).then_some(channels)
}

/// Codecs que podem ser copiados para o contêiner de saída.
fn can_copy_video(container: Container, codec: &str) -> bool {
    let codec = norm_codec(codec);
    match container {
        Container::Mkv => true,
        Container::Mp4 => matches!(codec.as_str(), "h264" | "hevc" | "av1"),
        Container::Ts => matches!(codec.as_str(), "h264" | "hevc" | "mpeg2video"),
    }
}

fn can_copy_audio(container: Container, codec: &str) -> bool {
    container == Container::Mkv
        || matches!(norm_codec(codec).as_str(), "aac" | "ac3" | "eac3" | "mp3")
}

/// Contêiner/protocolo de saída segundo os perfis de transcodificação do cliente.
fn pick_output(profile: &DeviceProfile) -> (Container, bool) {
    for tp in profile.transcoding_profiles.iter().filter(|t| is_video(t.r#type.as_deref())) {
        let proto = tp.protocol.as_deref().unwrap_or("").to_lowercase();
        let cont = tp.container.as_deref().unwrap_or("").to_lowercase();
        if proto == "hls" || cont == "m3u8" {
            let container = match cont.trim() {
                "mp4" | "fmp4" => Container::Mp4,
                _ => Container::Ts,
            };
            return (container, true);
        }
        if let Some(c) = Container::from_name(&cont) {
            return (c, false);
        }
    }
    (Container::Mkv, false)
}

#[derive(Clone, Copy, Debug, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MotivoReproducao {
    SemPerfil,
    SemDadosDeVideo,
    FfmpegIndisponivel,
    ConversaoDesabilitada,
    DirectPlayDesabilitado,
    ContainerIncompativel,
    VideoIncompativel,
    AudioIncompativel,
    LimiteDeBitrate,
    CombinacaoIncompativel,
    LegendaDeImagem,
    LegendaDeImagemSemConversao,
    LegendaEstilizada,
    LegendaEstilizadaSemConversao,
}

pub fn decide(
    src: &SourceInfo,
    profile: Option<&DeviceProfile>,
    opts: &RequestOptions,
    ffmpeg_ok: bool,
) -> Plan {
    decidir_com_motivos(src, profile, opts, ffmpeg_ok).0
}

pub fn decidir_com_motivos(
    src: &SourceInfo,
    profile: Option<&DeviceProfile>,
    opts: &RequestOptions,
    ffmpeg_ok: bool,
) -> (Plan, Vec<MotivoReproducao>) {
    use MotivoReproducao as Motivo;
    let Some(profile) = profile else {
        return (Plan::Direct, vec![Motivo::SemPerfil]);
    };
    let video_profiles: Vec<_> = profile
        .direct_play_profiles
        .iter()
        .filter(|p| is_video(p.r#type.as_deref()))
        .collect();
    // Sem informação suficiente (perfil vazio, ffprobe ausente) ou sem como transcodificar.
    let Some(video) = src.video_codec else {
        return (Plan::Direct, vec![Motivo::SemDadosDeVideo]);
    };
    if video_profiles.is_empty() {
        return (Plan::Direct, vec![Motivo::SemPerfil]);
    }

    let max_bitrate = [profile.max_streaming_bitrate, opts.max_bitrate]
        .into_iter()
        .flatten()
        .filter(|b| *b > 0)
        .min();
    let bitrate_ok = match (max_bitrate, src.bitrate) {
        (Some(max), Some(actual)) => actual <= max,
        _ => true,
    };

    let audio = src.audio_codec;
    let container = src.container.unwrap_or("");
    let video_limits = within_limits(profile, "Video", video, container, src.video);
    let audio_limits = audio
        .is_none_or(|a| within_limits(profile, "VideoAudio", a, container, src.audio));
    let direct_ok = video_limits && audio_limits && video_profiles.iter().any(|p| {
        (container.is_empty() || list_allows(p.container.as_deref(), container, norm_container))
            && list_allows(p.video_codec.as_deref(), video, norm_codec)
            && audio.is_none_or(|a| list_allows(p.audio_codec.as_deref(), a, norm_codec))
    });

    if opts.enable_direct_play && direct_ok && bitrate_ok {
        return (Plan::Direct, Vec::new());
    }

    let video_ok = video_limits
        && video_profiles.iter().any(|p| list_allows(p.video_codec.as_deref(), video, norm_codec));
    let audio_ok = audio_limits
        && audio.is_none_or(|a| {
            video_profiles.iter().any(|p| list_allows(p.audio_codec.as_deref(), a, norm_codec))
        });

    let container_ok = container.is_empty() || video_profiles.iter().any(|p| {
        list_allows(p.container.as_deref(), container, norm_container)
    });
    let mut motivos = Vec::new();
    for (ativo, motivo) in [
        (!opts.enable_direct_play, Motivo::DirectPlayDesabilitado),
        (!container_ok, Motivo::ContainerIncompativel),
        (!video_ok, Motivo::VideoIncompativel),
        (!audio_ok, Motivo::AudioIncompativel),
        (!bitrate_ok, Motivo::LimiteDeBitrate),
        (!direct_ok && container_ok && video_ok && audio_ok, Motivo::CombinacaoIncompativel),
        (!ffmpeg_ok, Motivo::FfmpegIndisponivel),
        (!opts.enable_transcoding, Motivo::ConversaoDesabilitada),
    ] {
        if ativo {
            motivos.push(motivo);
        }
    }
    if !ffmpeg_ok || !opts.enable_transcoding {
        return (Plan::Direct, motivos);
    }
    let (container, hls) = pick_output(profile);
    let video_copy = video_ok && bitrate_ok && can_copy_video(container, video);
    let audio_copy = audio_ok && audio.is_none_or(|a| can_copy_audio(container, a));
    let audio_channels = if audio_copy { None } else { surround_channels(profile, src.audio) };
    let video_bitrate = if video_copy {
        None
    } else {
        max_bitrate.map(|m| (m - audio_bitrate(audio_channels)).max(500_000))
    };

    (Plan::Transcode(TranscodePlan {
        video_copy,
        audio_copy,
        container,
        hls,
        video_bitrate,
        abr: false,
        audio_channels,
    }), motivos)
}
