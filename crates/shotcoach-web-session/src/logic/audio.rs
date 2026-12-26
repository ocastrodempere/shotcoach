use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ShotSoundPreset {
    Swish,
    Chime,
    Beep,
    Thud,
    None,
}

impl ShotSoundPreset {
    pub fn as_str(&self) -> &'static str {
        match self {
            ShotSoundPreset::Swish => "swish",
            ShotSoundPreset::Chime => "chime",
            ShotSoundPreset::Beep => "beep",
            ShotSoundPreset::Thud => "thud",
            ShotSoundPreset::None => "none",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        Some(match s {
            "swish" => ShotSoundPreset::Swish,
            "chime" => ShotSoundPreset::Chime,
            "beep" => ShotSoundPreset::Beep,
            "thud" => ShotSoundPreset::Thud,
            "none" => ShotSoundPreset::None,
            _ => return None,
        })
    }

    pub fn label(&self) -> &'static str {
        match self {
            ShotSoundPreset::Swish => "Swish",
            ShotSoundPreset::Chime => "Campaneta",
            ShotSoundPreset::Beep => "Bip",
            ShotSoundPreset::Thud => "Cop sec",
            ShotSoundPreset::None => "Sense so",
        }
    }
}

pub const SOUND_PRESETS: [ShotSoundPreset; 5] = [
    ShotSoundPreset::Swish,
    ShotSoundPreset::Chime,
    ShotSoundPreset::Beep,
    ShotSoundPreset::Thud,
    ShotSoundPreset::None,
];

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct AudioAlertSettings {
    #[serde(rename = "perShotSound")]
    pub per_shot_sound: bool,
    #[serde(rename = "madeSound")]
    pub made_sound: ShotSoundPreset,
    #[serde(rename = "missSound")]
    pub miss_sound: ShotSoundPreset,
    #[serde(rename = "spokenReport")]
    pub spoken_report: bool,
    #[serde(rename = "reportEvery")]
    pub report_every: i64,
}

impl Default for AudioAlertSettings {
    fn default() -> Self {
        AudioAlertSettings {
            per_shot_sound: true,
            made_sound: ShotSoundPreset::Swish,
            miss_sound: ShotSoundPreset::Thud,
            spoken_report: true,
            report_every: 50,
        }
    }
}

pub fn report_text(makes: usize, total: usize) -> String {
    format!("{} de {} encistellats", makes, total)
}

pub fn should_report(total_shots: usize, report_every: i64) -> bool {
    report_every > 0 && total_shots > 0 && (total_shots as i64) % report_every == 0
}
