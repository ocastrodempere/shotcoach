//! Single source of truth for the ShotCoach version and dataset schema ids.
//!
//! The version comes from the workspace `Cargo.toml` (`[workspace.package] version`),
//! inherited by every crate. `build.rs` embeds the short git SHA and the UTC build
//! date so the server, the CLI and both web apps report the exact same build.

use serde::Serialize;

pub const APP_NAME: &str = "ShotCoach";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const MATCH_SCHEMA: &str = "shotcoach.match.v1";
pub const SESSION_SCHEMA: &str = "shotcoach.session.v1";
pub const GIT_SHA: &str = match option_env!("SHOTCOACH_GIT_SHA") {
    Some(v) => v,
    None => "unknown",
};
pub const BUILD_DATE: &str = match option_env!("SHOTCOACH_BUILD_DATE") {
    Some(v) => v,
    None => "unknown",
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct VersionInfo {
    pub name: &'static str,
    pub version: &'static str,
    pub schema: &'static str,
    #[serde(rename = "gitSha")]
    pub git_sha: &'static str,
    #[serde(rename = "buildDate")]
    pub build_date: &'static str,
}

pub fn info() -> VersionInfo {
    VersionInfo {
        name: APP_NAME,
        version: APP_VERSION,
        schema: MATCH_SCHEMA,
        git_sha: GIT_SHA,
        build_date: BUILD_DATE,
    }
}

pub fn version_string() -> String {
    format!("{} {} ({}, {})", APP_NAME, APP_VERSION, GIT_SHA, BUILD_DATE)
}

pub fn short() -> String {
    format!("v{}", APP_VERSION)
}

pub fn info_json() -> serde_json::Value {
    serde_json::to_value(info()).unwrap_or(serde_json::Value::Null)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_info_is_consistent() {
        let info = info();
        assert_eq!(info.name, APP_NAME);
        assert_eq!(info.version, APP_VERSION);
        assert_eq!(info.schema, MATCH_SCHEMA);
        assert!(!APP_VERSION.is_empty());
        assert!(short().starts_with('v'));
        assert!(version_string().contains(APP_VERSION));
        let json = info_json();
        assert_eq!(json["version"], APP_VERSION);
        assert_eq!(json["schema"], MATCH_SCHEMA);
        assert!(json.get("gitSha").is_some());
        assert!(json.get("buildDate").is_some());
    }
}
