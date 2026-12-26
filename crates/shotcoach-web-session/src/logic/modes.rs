use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use super::guidance::RimEllipse;
use super::session::{format_duration, ShotEvent, ShotOutcome, ShotPlayer};
use super::shotmap::{build_shot_map, ShotMapCalibration};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SessionModeType {
    Libre,
    Intentos,
    Aciertos,
    Racha,
    Tiempo,
    HastaFallar,
    Contrarreloj,
    Puntos,
    Zonas,
    Duelo,
}

impl SessionModeType {
    pub fn as_str(&self) -> &'static str {
        match self {
            SessionModeType::Libre => "libre",
            SessionModeType::Intentos => "intentos",
            SessionModeType::Aciertos => "aciertos",
            SessionModeType::Racha => "racha",
            SessionModeType::Tiempo => "tiempo",
            SessionModeType::HastaFallar => "hastaFallar",
            SessionModeType::Contrarreloj => "contrarreloj",
            SessionModeType::Puntos => "puntos",
            SessionModeType::Zonas => "zonas",
            SessionModeType::Duelo => "duelo",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        Some(match s {
            "libre" => SessionModeType::Libre,
            "intentos" => SessionModeType::Intentos,
            "aciertos" => SessionModeType::Aciertos,
            "racha" => SessionModeType::Racha,
            "tiempo" => SessionModeType::Tiempo,
            "hastaFallar" => SessionModeType::HastaFallar,
            "contrarreloj" => SessionModeType::Contrarreloj,
            "puntos" => SessionModeType::Puntos,
            "zonas" => SessionModeType::Zonas,
            "duelo" => SessionModeType::Duelo,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SessionModeConfig {
    #[serde(rename = "type")]
    pub mode_type: SessionModeType,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<i64>,
    #[serde(rename = "durationMs", skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<f64>,
}

impl SessionModeConfig {
    pub fn new(mode_type: SessionModeType) -> Self {
        SessionModeConfig {
            mode_type,
            target: None,
            duration_ms: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParamKind {
    None,
    Target,
    Minutes,
}

#[derive(Clone, Copy, Debug)]
pub struct SessionModeOption {
    pub mode_type: SessionModeType,
    pub label: &'static str,
    pub description: &'static str,
    pub param_kind: ParamKind,
    pub param_label: Option<&'static str>,
    pub default_target: Option<i64>,
    pub min: Option<i64>,
    pub max: Option<i64>,
    pub step: Option<i64>,
}

pub const SESSION_MODE_OPTIONS: [SessionModeOption; 10] = [
    SessionModeOption {
        mode_type: SessionModeType::Libre,
        label: "Lliure",
        description: "Sense objectiu: grava i compta sense límit, com fins ara.",
        param_kind: ParamKind::None,
        param_label: None,
        default_target: None,
        min: None,
        max: None,
        step: None,
    },
    SessionModeOption {
        mode_type: SessionModeType::Intentos,
        label: "Intentos fixes",
        description: "La sessió acaba en arribar al nombre de tirs triat.",
        param_kind: ParamKind::Target,
        param_label: Some("Nombre de tirs"),
        default_target: Some(50),
        min: Some(5),
        max: Some(500),
        step: Some(5),
    },
    SessionModeOption {
        mode_type: SessionModeType::Aciertos,
        label: "Objectiu d’encerts",
        description: "La sessió acaba quan encertes el nombre de tirs triat.",
        param_kind: ParamKind::Target,
        param_label: Some("Encerts objectiu"),
        default_target: Some(25),
        min: Some(1),
        max: Some(500),
        step: Some(1),
    },
    SessionModeOption {
        mode_type: SessionModeType::Racha,
        label: "Ratxa",
        description: "Aconsegueix una ratxa d’encerts seguits; un tir fallat la reinicia.",
        param_kind: ParamKind::Target,
        param_label: Some("Ratxa objectiu"),
        default_target: Some(10),
        min: Some(2),
        max: Some(100),
        step: Some(1),
    },
    SessionModeOption {
        mode_type: SessionModeType::Tiempo,
        label: "Per temps",
        description: "La sessió acaba quan s’acaba el temps; compta el màxim possible.",
        param_kind: ParamKind::Minutes,
        param_label: Some("Minuts"),
        default_target: Some(5),
        min: Some(1),
        max: Some(60),
        step: Some(1),
    },
    SessionModeOption {
        mode_type: SessionModeType::HastaFallar,
        label: "Fins a fallar",
        description: "La sessió acaba al primer tir fallat; compten els encerts previs.",
        param_kind: ParamKind::None,
        param_label: None,
        default_target: None,
        min: None,
        max: None,
        step: None,
    },
    SessionModeOption {
        mode_type: SessionModeType::Contrarreloj,
        label: "Contrarellotge",
        description: "Encerta el nombre de tirs triat en el menor temps possible.",
        param_kind: ParamKind::Target,
        param_label: Some("Encerts objectiu"),
        default_target: Some(10),
        min: Some(1),
        max: Some(200),
        step: Some(1),
    },
    SessionModeOption {
        mode_type: SessionModeType::Puntos,
        label: "Objectiu de punts",
        description: "Arriba als punts triats: 2 per tir interior i 3 més enllà de la línia de 3 (estimació del mapa).",
        param_kind: ParamKind::Target,
        param_label: Some("Punts objectiu"),
        default_target: Some(100),
        min: Some(10),
        max: Some(1000),
        step: Some(10),
    },
    SessionModeOption {
        mode_type: SessionModeType::Zonas,
        label: "Circuit de zones",
        description: "Encera almenys en el nombre de zones diferents del mapa que tries.",
        param_kind: ParamKind::Target,
        param_label: Some("Zones diferents"),
        default_target: Some(5),
        min: Some(1),
        max: Some(11),
        step: Some(1),
    },
    SessionModeOption {
        mode_type: SessionModeType::Duelo,
        label: "Duel A contra B",
        description: "Per torns: guanya qui arriba primer al nombre d’encerts triat.",
        param_kind: ParamKind::Target,
        param_label: Some("Encerts per guanyar"),
        default_target: Some(10),
        min: Some(1),
        max: Some(100),
        step: Some(1),
    },
];

pub fn mode_option(mode_type: SessionModeType) -> &'static SessionModeOption {
    SESSION_MODE_OPTIONS
        .iter()
        .find(|o| o.mode_type == mode_type)
        .unwrap_or(&SESSION_MODE_OPTIONS[0])
}

pub fn default_mode_config(mode_type: SessionModeType) -> SessionModeConfig {
    let option = mode_option(mode_type);
    match option.param_kind {
        ParamKind::Minutes => SessionModeConfig {
            mode_type,
            target: None,
            duration_ms: Some((option.default_target.unwrap_or(5) * 60_000) as f64),
        },
        ParamKind::Target => SessionModeConfig {
            mode_type,
            target: option.default_target,
            duration_ms: None,
        },
        ParamKind::None => SessionModeConfig::new(mode_type),
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GoalStats {
    pub attempts: usize,
    pub makes: usize,
    pub misses: usize,
    pub best_streak: i64,
    pub current_streak: i64,
    pub run_before_first_miss: i64,
    pub points: f64,
    pub distinct_zones_made: usize,
    pub duration_ms: f64,
    pub completion_ms: Option<f64>,
    pub player_makes: HashMap<ShotPlayer, i64>,
    pub winner: Option<ShotPlayer>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GoalProgress {
    pub current: f64,
    pub target: Option<f64>,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GoalResult {
    pub finished: bool,
    pub reached: bool,
    pub progress: GoalProgress,
    pub stats: GoalStats,
}

#[derive(Clone, Debug, Default)]
pub struct GoalContext {
    pub now_ms: f64,
    pub started_at_ms: f64,
    pub zones_by_id: HashMap<String, String>,
    pub points_by_id: HashMap<String, f64>,
}

pub fn zones_and_points_for_events(
    events: &[ShotEvent],
    rim: Option<&RimEllipse>,
    frame_aspect: f64,
) -> (HashMap<String, String>, HashMap<String, f64>) {
    let mut zones_by_id = HashMap::new();
    let mut points_by_id = HashMap::new();
    let mapped = build_shot_map(
        events,
        rim,
        frame_aspect,
        &ShotMapCalibration::default(),
        &HashMap::new(),
    );
    let by_id: HashMap<&str, &super::shotmap::MappedShot> =
        mapped.iter().map(|m| (m.event.id.as_str(), m)).collect();
    for event in events {
        if let Some(m) = by_id.get(event.id.as_str()) {
            zones_by_id.insert(event.id.clone(), m.zone_id.to_string());
            let pts = if event.outcome == ShotOutcome::Made {
                if m.distance_m >= 6.75 {
                    3.0
                } else {
                    2.0
                }
            } else {
                0.0
            };
            points_by_id.insert(event.id.clone(), pts);
        } else {
            points_by_id.insert(
                event.id.clone(),
                if event.outcome == ShotOutcome::Made {
                    2.0
                } else {
                    0.0
                },
            );
        }
    }
    (zones_by_id, points_by_id)
}

pub fn evaluate_goal(
    config: &SessionModeConfig,
    events: &[ShotEvent],
    ctx: &GoalContext,
) -> GoalResult {
    let mut ordered: Vec<&ShotEvent> = events.iter().collect();
    ordered.sort_by(|a, b| {
        a.elapsed_ms
            .partial_cmp(&b.elapsed_ms)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let makes = ordered
        .iter()
        .filter(|e| e.outcome == ShotOutcome::Made)
        .count();
    let mut best_streak = 0i64;
    let mut current_streak = 0i64;
    let mut run_before_first_miss = 0i64;
    let mut seen_miss = false;
    let mut player_makes: HashMap<ShotPlayer, i64> =
        [(ShotPlayer::A, 0), (ShotPlayer::B, 0)].into_iter().collect();
    let mut winner: Option<ShotPlayer> = None;
    for e in &ordered {
        if e.outcome == ShotOutcome::Made {
            current_streak += 1;
            best_streak = best_streak.max(current_streak);
            if !seen_miss {
                run_before_first_miss += 1;
            }
            if let Some(player) = e.player {
                let entry = player_makes.entry(player).or_insert(0);
                *entry += 1;
                if config.mode_type == SessionModeType::Duelo
                    && winner.is_none()
                    && config.target.unwrap_or(0) > 0
                    && *entry >= config.target.unwrap_or(0)
                {
                    winner = Some(player);
                }
            }
        } else {
            current_streak = 0;
            seen_miss = true;
        }
    }
    let points: f64 = ordered
        .iter()
        .map(|e| {
            ctx.points_by_id
                .get(&e.id)
                .copied()
                .unwrap_or(if e.outcome == ShotOutcome::Made { 2.0 } else { 0.0 })
        })
        .sum();
    let mut zones: HashSet<&str> = HashSet::new();
    for e in &ordered {
        if e.outcome == ShotOutcome::Made {
            if let Some(z) = ctx.zones_by_id.get(&e.id) {
                zones.insert(z.as_str());
            }
        }
    }
    let last_elapsed = ordered.last().map(|e| e.elapsed_ms).unwrap_or(0.0);
    let duration_ms = (ctx.now_ms - ctx.started_at_ms).max(0.0).max(last_elapsed);
    let mut completion_ms: Option<f64> = None;
    if matches!(
        config.mode_type,
        SessionModeType::Aciertos | SessionModeType::Contrarreloj
    ) {
        if let Some(target) = config.target {
            let mut count = 0i64;
            for e in &ordered {
                if e.outcome == ShotOutcome::Made {
                    count += 1;
                    if count >= target {
                        completion_ms = Some(e.elapsed_ms);
                        break;
                    }
                }
            }
        }
    }
    let stats = GoalStats {
        attempts: ordered.len(),
        makes,
        misses: ordered.len() - makes,
        best_streak,
        current_streak,
        run_before_first_miss,
        points,
        distinct_zones_made: zones.len(),
        duration_ms,
        completion_ms,
        player_makes: player_makes.clone(),
        winner,
    };

    let target = config.target;
    let (finished, reached, progress) = match config.mode_type {
        SessionModeType::Libre => (
            false,
            false,
            GoalProgress {
                current: ordered.len() as f64,
                target: None,
                text: format!("{} tirs", ordered.len()),
            },
        ),
        SessionModeType::Intentos => {
            let t = target.unwrap_or(50);
            let done = ordered.len() as i64 >= t;
            (
                done,
                done,
                GoalProgress {
                    current: ordered.len() as f64,
                    target: Some(t as f64),
                    text: format!("{}/{} tirs", ordered.len(), t),
                },
            )
        }
        SessionModeType::Aciertos | SessionModeType::Contrarreloj => {
            let t = target.unwrap_or(25);
            let done = makes as i64 >= t;
            (
                done,
                done,
                GoalProgress {
                    current: makes as f64,
                    target: Some(t as f64),
                    text: format!("{}/{} encerts", makes, t),
                },
            )
        }
        SessionModeType::Racha => {
            let t = target.unwrap_or(10);
            let done = best_streak >= t;
            (
                done,
                done,
                GoalProgress {
                    current: current_streak as f64,
                    target: Some(t as f64),
                    text: format!("Ratxa {}/{}", current_streak, t),
                },
            )
        }
        SessionModeType::Tiempo => {
            let dur = config.duration_ms.unwrap_or(5.0 * 60_000.0);
            let elapsed = (ctx.now_ms - ctx.started_at_ms).max(0.0);
            let remaining = (dur - elapsed).max(0.0);
            let done = elapsed >= dur;
            (
                done,
                done,
                GoalProgress {
                    current: (elapsed / 1000.0).floor(),
                    target: Some((dur / 1000.0).floor()),
                    text: format_duration(remaining),
                },
            )
        }
        SessionModeType::HastaFallar => (
            seen_miss,
            false,
            GoalProgress {
                current: run_before_first_miss as f64,
                target: None,
                text: format!("{} seguits", run_before_first_miss),
            },
        ),
        SessionModeType::Puntos => {
            let t = target.unwrap_or(100);
            let done = points >= t as f64;
            (
                done,
                done,
                GoalProgress {
                    current: points,
                    target: Some(t as f64),
                    text: format!("{}/{} punts", points, t),
                },
            )
        }
        SessionModeType::Zonas => {
            let t = target.unwrap_or(5);
            let done = zones.len() as i64 >= t;
            (
                done,
                done,
                GoalProgress {
                    current: zones.len() as f64,
                    target: Some(t as f64),
                    text: format!("{}/{} zones", zones.len(), t),
                },
            )
        }
        SessionModeType::Duelo => {
            let t = target.unwrap_or(10);
            let done = winner.is_some();
            let a = *player_makes.get(&ShotPlayer::A).unwrap_or(&0);
            let b = *player_makes.get(&ShotPlayer::B).unwrap_or(&0);
            (
                done,
                done,
                GoalProgress {
                    current: a.max(b) as f64,
                    target: Some(t as f64),
                    text: format!("A {} · B {}", a, b),
                },
            )
        }
    };
    GoalResult {
        finished,
        reached,
        progress,
        stats,
    }
}
