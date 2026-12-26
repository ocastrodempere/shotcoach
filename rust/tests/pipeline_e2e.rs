//! End-to-end: synthetic clip → ffmpeg H.264 → process_match → match JSON.

mod synth;

use std::path::PathBuf;

use shotcoach::config::MatchConfig;
use shotcoach::pipeline::{process_match, Observer};
use shotcoach::video::write_bgr_video;

struct ProgressLog(Vec<(String, f64)>);
impl Observer for ProgressLog {
    fn progress(&mut self, stage: &str, fraction: f64, _detail: &str) {
        self.0.push((stage.to_string(), fraction));
    }
}

#[test]
fn synthetic_match_end_to_end() {
    let clip = synth::make_clip();
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/e2e");
    std::fs::create_dir_all(&dir).unwrap();
    let video = dir.join("synthetic-match.mp4");
    write_bgr_video(&video, synth::FPS, synth::WIDTH, synth::HEIGHT, &clip.frames).unwrap();

    let cfg_json = serde_json::json!({
        "rim": {"u": clip.rim.0, "v": clip.rim.1, "radiusU": clip.rim.2},
        "paint": clip.paint.iter().map(|p| [p[0], p[1]]).collect::<Vec<_>>(),
        "detector": "hsv",
        "teams": {"home": {"name": "CB Prat", "short": "PRA"}, "away": {"name": "CB L'Hospitalet", "short": "HOS"}},
        "players": {"home": [{"number": 7, "name": "Jugador Prueba"}]},
        "competition": "Liga de prueba",
        "venue": "Pabellón de prueba",
        "date": "2026-12-25",
    });
    let config: MatchConfig = serde_json::from_value(cfg_json).unwrap();
    let out = dir.join("out");
    let _ = std::fs::remove_dir_all(&out);
    let mut obs = ProgressLog(Vec::new());
    let ds = process_match(&video, &out, &config, Some(&mut obs)).expect("process_match");

    let events = ds["events"].as_array().unwrap();
    let shots: Vec<_> = events.iter().filter(|e| e["type"] == "shot").collect();
    assert_eq!(shots.len(), clip.shots.len(), "shots: {}", shots.iter().map(|s| s["t"].as_f64().unwrap()).map(|t| format!("{t:.2}")).collect::<Vec<_>>().join(", "));
    assert_eq!(ds["meta"]["shots"], 8);
    assert_eq!(ds["meta"]["made"], 4);
    assert_eq!(ds["meta"]["miss"], 4);

    for (ev, gt) in shots.iter().zip(clip.shots.iter()) {
        let t = ev["t"].as_f64().unwrap();
        assert!((t - gt.start_sec).abs() < 0.3, "t={t} gt={}", gt.start_sec);
        assert_eq!(ev["outcome"], gt.outcome, "t={t}");
        assert_eq!(ev["shotType"], gt.shot_type, "t={t}");
        assert_eq!(ev["zone"], gt.zone, "t={t}");
        if gt.outcome == "miss" {
            assert_eq!(ev["missType"], gt.miss_type.unwrap(), "t={t}");
        }
        let (gx, gz) = gt.release;
        let cx = ev["courtX"].as_f64().unwrap();
        let cz = ev["courtZ"].as_f64().unwrap();
        assert!((cx - gx).abs() < 0.45, "t={t} courtX={cx} gt={gx}");
        assert!((cz - gz).abs() < 0.45, "t={t} courtZ={cz} gt={gz}");
        let dist = ev["distanceM"].as_f64().unwrap();
        assert!((dist - gt.distance_m).abs() < 0.35, "t={t} dist={dist} gt={}", gt.distance_m);
        let p = &ev["parabola"];
        assert!((p["apexHeightM"].as_f64().unwrap() - gt.apex).abs() < 0.35, "t={t} apex={}", p["apexHeightM"]);
        assert!((p["releaseHeightM"].as_f64().unwrap() - gt.h0).abs() < 0.35, "t={t}");
        let entry = p["entryAngleDeg"].as_f64().unwrap();
        assert!((30.0..=75.0).contains(&entry), "entry {entry}");
        assert_eq!(ev["points"].as_i64().unwrap(), if gt.shot_type == "3P" { 3 } else { 2 });
        assert!(ev["confidence"].as_f64().unwrap() >= 0.6, "t={t} conf={}", ev["confidence"]);
    }
    assert_eq!(ds["match"]["finalScore"], serde_json::json!({"home": 10, "away": 0}));
    assert_eq!(ds["meta"]["partial"], false);
    assert_eq!(ds["meta"]["progress"], 100.0);
    let stages: Vec<String> = obs.0.iter().map(|s| s.0.clone()).collect();
    for st in ["scan", "flights", "shots", "metrics", "write"] {
        assert!(stages.iter().any(|s| s == st), "missing stage {st}");
    }
    // a second run with 4 s chunks must produce the same dataset (partials included)
    let out2 = dir.join("out-chunked");
    let _ = std::fs::remove_dir_all(&out2);
    let mut cfg2 = config.clone();
    cfg2.chunk_seconds = Some(4.0);
    let ds2 = process_match(&video, &out2, &cfg2, None).expect("chunked process_match");
    assert_eq!(ds2["events"], ds["events"]);
    let saved: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(out2.join("match.json")).unwrap()).unwrap();
    assert_eq!(saved["meta"]["partial"], false);
}
