use serde::{Deserialize, Serialize};

use super::modes::{GoalResult, GoalStats, SessionModeConfig, SessionModeType};
use super::session::{format_duration, ShotPlayer};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RecordDirection {
    Max,
    Min,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SessionRecord {
    pub id: String,
    pub at: String,
    pub mode: SessionModeType,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<i64>,
    pub attempts: usize,
    pub makes: usize,
    #[serde(rename = "bestStreak")]
    pub best_streak: i64,
    #[serde(rename = "durationMs")]
    pub duration_ms: f64,
    pub points: f64,
    #[serde(rename = "distinctZonesMade")]
    pub distinct_zones_made: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub winner: Option<ShotPlayer>,
    pub reached: bool,
    pub counted: bool,
    pub metric: f64,
    pub direction: RecordDirection,
}

pub const STORAGE_KEY: &str = "shotcoach-records-v1";
const MAX_RECORDS: usize = 100;


pub trait StorageLike {
    fn get_item(&self, key: &str) -> Option<String>;
    fn set_item(&mut self, key: &str, value: &str);
}

pub fn load_records(storage: Option<&dyn StorageLike>) -> Vec<SessionRecord> {
    let Some(storage) = storage else {
        return Vec::new();
    };
    let Some(raw) = storage.get_item(STORAGE_KEY) else {
        return Vec::new();
    };
    serde_json::from_str::<Vec<SessionRecord>>(&raw).unwrap_or_default()
}

pub fn save_records(records: &[SessionRecord], storage: Option<&mut dyn StorageLike>) {
    let Some(storage) = storage else {
        return;
    };
    let start = records.len().saturating_sub(MAX_RECORDS);
    if let Ok(json) = serde_json::to_string(&records[start..]) {
        storage.set_item(STORAGE_KEY, &json);
    }
}

fn metric_for(
    config: &SessionModeConfig,
    result: &GoalResult,
) -> (f64, RecordDirection, bool) {
    let s = &result.stats;
    match config.mode_type {
        SessionModeType::Libre => (s.makes as f64, RecordDirection::Max, false),
        SessionModeType::Intentos => (s.makes as f64, RecordDirection::Max, true),
        SessionModeType::Aciertos | SessionModeType::Contrarreloj => (
            s.completion_ms.unwrap_or(s.duration_ms),
            RecordDirection::Min,
            result.reached,
        ),
        SessionModeType::Racha => (s.best_streak as f64, RecordDirection::Max, result.reached),
        SessionModeType::Tiempo => (s.makes as f64, RecordDirection::Max, true),
        SessionModeType::HastaFallar => (
            s.run_before_first_miss as f64,
            RecordDirection::Max,
            true,
        ),
        SessionModeType::Puntos => (s.points, RecordDirection::Max, result.reached),
        SessionModeType::Zonas => (
            s.distinct_zones_made as f64,
            RecordDirection::Max,
            result.reached,
        ),
        SessionModeType::Duelo => {
            let metric = match s.winner {
                Some(w) => *s.player_makes.get(&w).unwrap_or(&0) as f64,
                None => {
                    let a = *s.player_makes.get(&ShotPlayer::A).unwrap_or(&0);
                    let b = *s.player_makes.get(&ShotPlayer::B).unwrap_or(&0);
                    a.max(b) as f64
                }
            };
            (metric, RecordDirection::Max, result.reached)
        }
    }
}

pub fn build_record(
    config: &SessionModeConfig,
    reached: bool,
    stats: &GoalStats,
    at_iso: &str,
    id: &str,
) -> SessionRecord {
    let result = GoalResult {
        finished: reached,
        reached,
        progress: super::modes::GoalProgress {
            current: 0.0,
            target: None,
            text: String::new(),
        },
        stats: stats.clone(),
    };
    let (metric, direction, counted) = metric_for(config, &result);
    SessionRecord {
        id: id.to_string(),
        at: at_iso.to_string(),
        mode: config.mode_type,
        target: config.target,
        attempts: stats.attempts,
        makes: stats.makes,
        best_streak: stats.best_streak,
        duration_ms: stats.duration_ms,
        points: stats.points,
        distinct_zones_made: stats.distinct_zones_made,
        winner: stats.winner,
        reached,
        counted,
        metric,
        direction,
    }
}

pub fn best_for_mode(records: &[SessionRecord], mode_type: SessionModeType) -> Option<&SessionRecord> {
    let mut best: Option<&SessionRecord> = None;
    for r in records {
        if r.mode != mode_type || !r.counted {
            continue;
        }
        let better = match best {
            None => true,
            Some(b) => match r.direction {
                RecordDirection::Max => r.metric > b.metric,
                RecordDirection::Min => r.metric < b.metric,
            },
        };
        if better {
            best = Some(r);
        }
    }
    best
}

pub fn is_record(candidate: &SessionRecord, existing: &[SessionRecord]) -> bool {
    if !candidate.counted {
        return false;
    }
    let Some(best) = best_for_mode(existing, candidate.mode) else {
        return true;
    };
    match candidate.direction {
        RecordDirection::Max => candidate.metric > best.metric,
        RecordDirection::Min => candidate.metric < best.metric,
    }
}

pub fn format_metric(record: &SessionRecord) -> String {
    match record.mode {
        SessionModeType::Contrarreloj | SessionModeType::Aciertos => format!(
            "{} per a {} encerts",
            format_duration(record.metric),
            record
                .target
                .map(|t| t.to_string())
                .unwrap_or_else(|| "?".to_string())
        ),
        SessionModeType::Racha => format!("{} seguits", record.metric),
        SessionModeType::HastaFallar => format!("{} seguits abans de fallar", record.metric),
        SessionModeType::Puntos => format!("{} punts", record.metric),
        SessionModeType::Zonas => format!("{} zones", record.metric),
        SessionModeType::Duelo => format!("{} encerts del guanyador", record.metric),
        SessionModeType::Tiempo => format!("{} encerts", record.metric),
        SessionModeType::Intentos => format!("{}/{} encerts", record.metric, record.attempts),
        SessionModeType::Libre => format!("{} encerts", record.makes),
    }
}
