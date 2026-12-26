use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ShotOutcome {
    Made,
    Miss,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ShotPlayer {
    A,
    B,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ShotEvent {
    pub id: String,
    pub outcome: ShotOutcome,
    #[serde(rename = "elapsedMs")]
    pub elapsed_ms: f64,
    #[serde(rename = "releaseX", skip_serializing_if = "Option::is_none")]
    pub release_x: Option<f64>,
    #[serde(rename = "releaseY", skip_serializing_if = "Option::is_none")]
    pub release_y: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub player: Option<ShotPlayer>,
}

impl ShotEvent {
    pub fn new(id: impl Into<String>, outcome: ShotOutcome, elapsed_ms: f64) -> Self {
        ShotEvent {
            id: id.into(),
            outcome,
            elapsed_ms,
            release_x: None,
            release_y: None,
            player: None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SessionTally {
    pub shots: usize,
    pub makes: usize,
    pub misses: usize,
    pub percentage: i64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DetectionStats {
    #[serde(rename = "processedFrames")]
    pub processed_frames: u32,
    #[serde(rename = "occludedFrames")]
    pub occluded_frames: u32,
    #[serde(rename = "ballSeenFrames")]
    pub ball_seen_frames: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SessionExport {
    #[serde(default)]
    pub schema: String,
    #[serde(default)]
    pub app: String,
    pub source: String,
    #[serde(rename = "startedAt")]
    pub started_at: String,
    #[serde(rename = "durationMs")]
    pub duration_ms: f64,
    #[serde(rename = "mimeType")]
    pub mime_type: String,
    pub tally: SessionTally,
    pub events: Vec<ShotEvent>,
}

pub fn tally_shots(events: &[ShotEvent]) -> SessionTally {
    let makes = events.iter().filter(|e| e.outcome == ShotOutcome::Made).count();
    let shots = events.len();
    SessionTally {
        shots,
        makes,
        misses: shots - makes,
        percentage: if shots == 0 {
            0
        } else {
            ((makes as f64 / shots as f64) * 100.0).round() as i64
        },
    }
}

pub fn remove_last_shot(events: &[ShotEvent]) -> Vec<ShotEvent> {
    if events.is_empty() {
        Vec::new()
    } else {
        events[..events.len() - 1].to_vec()
    }
}

pub fn format_duration(duration_ms: f64) -> String {
    let total_seconds = (duration_ms / 1000.0).floor().max(0.0) as i64;
    let seconds = total_seconds % 60;
    let minutes = (total_seconds / 60) % 60;
    let hours = total_seconds / 3600;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes:02}:{seconds:02}")
    }
}

pub const RECORDING_MIME_CANDIDATES: [&str; 6] = [
    "video/mp4;codecs=avc1,mp4a.40.2",
    "video/mp4;codecs=avc1",
    "video/mp4",
    "video/webm;codecs=vp9,opus",
    "video/webm;codecs=vp8,opus",
    "video/webm",
];

pub fn pick_recording_mime_type(mut is_supported: impl FnMut(&str) -> bool) -> String {
    RECORDING_MIME_CANDIDATES
        .iter()
        .find(|mime| is_supported(mime))
        .map(|mime| mime.to_string())
        .unwrap_or_default()
}

pub fn extension_for_mime_type(mime_type: &str) -> &'static str {
    if mime_type.contains("mp4") {
        "mp4"
    } else {
        "webm"
    }
}

pub fn build_session_export(
    started_at: &str,
    duration_ms: f64,
    mime_type: &str,
    events: &[ShotEvent],
) -> SessionExport {
    SessionExport {
        schema: shotcoach_version::SESSION_SCHEMA.to_string(),
        app: format!("{} {}", shotcoach_version::APP_NAME, shotcoach_version::APP_VERSION),
        source: "device-camera".to_string(),
        started_at: started_at.to_string(),
        duration_ms,
        mime_type: mime_type.to_string(),
        tally: tally_shots(events),
        events: events.to_vec(),
    }
}
