//! Match analysis configuration (same JSON the web app posts to `/api/match/upload`).

use serde::Deserialize;

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct RimCfg {
    pub u: f64,
    pub v: f64,
    pub radius_u: Option<f64>,
    pub radius_px: Option<f64>,
}

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct TeamCfg {
    pub name: Option<String>,
    pub short: Option<String>,
    pub color: Option<String>,
    pub coach: Option<String>,
}

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct PlayerCfg {
    pub number: Option<i64>,
    pub name: Option<String>,
    pub position: Option<String>,
}

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct TeamsCfg {
    pub home: TeamCfg,
    pub away: TeamCfg,
}

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct RostersCfg {
    pub home: Vec<PlayerCfg>,
    pub away: Vec<PlayerCfg>,
}

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct MatchConfig {
    pub rim: Option<RimCfg>,
    pub paint: Vec<[f64; 2]>,
    pub teams: TeamsCfg,
    pub players: RostersCfg,
    pub competition: Option<String>,
    pub venue: Option<String>,
    pub date: Option<String>,
    pub match_id: Option<String>,
    pub quarter_seconds: Option<f64>,
    pub quarters: Option<i64>,
    pub attacking_team: Option<String>,
    pub switch_at_half: Option<bool>,
    pub detector: Option<String>,
    pub camera_mode: Option<String>,
    pub ref_frame: Option<i64>,
    pub ref_time: Option<f64>,
    pub stride: Option<i64>,
    pub scan_width: Option<i64>,
    pub max_scan_width: Option<i64>,
    pub chunk_seconds: Option<f64>,
    pub model_path: Option<String>,
    pub dfine_model_path: Option<String>,
    pub ballnet_model_path: Option<String>,
    pub dfine_conf: Option<f64>,
    pub ballnet_conf: Option<f64>,
    pub ballnet_imgsz: Option<i64>,
    pub rim_radius_frac: Option<f64>,
}

impl MatchConfig {
    pub fn attacking(&self) -> String {
        match self.attacking_team.as_deref().map(|s| s.to_lowercase()).as_deref() {
            Some("away") => "away".to_string(),
            _ => "home".to_string(),
        }
    }
    pub fn detector_choice(&self) -> String {
        self.detector.clone().unwrap_or_else(|| "auto".to_string()).to_lowercase()
    }
    pub fn camera_mode(&self) -> String {
        let m = self.camera_mode.clone().unwrap_or_else(|| "fixed".to_string()).to_lowercase();
        if m == "tracking" { "tracking".to_string() } else { "fixed".to_string() }
    }
    pub fn stride(&self) -> i64 {
        self.stride.unwrap_or(3).max(1)
    }
    pub fn scan_width(&self) -> i64 {
        self.scan_width.unwrap_or(960).max(16)
    }
    pub fn max_scan_width(&self) -> i64 {
        self.max_scan_width.unwrap_or(1280).max(2)
    }
    pub fn chunk_seconds(&self) -> f64 {
        match self.chunk_seconds {
            Some(v) if v > 0.0 => v,
            _ => 45.0,
        }
    }
    pub fn quarters(&self) -> i64 {
        self.quarters.unwrap_or(4).max(1)
    }
    pub fn switch_at_half(&self) -> bool {
        self.switch_at_half.unwrap_or(false)
    }
}
