use std::collections::HashMap;

use shotcoach_web_session::logic::audio::*;
use shotcoach_web_session::logic::guidance::*;
use shotcoach_web_session::logic::modes::*;
use shotcoach_web_session::logic::overlay::*;
use shotcoach_web_session::logic::records::*;
use shotcoach_web_session::logic::session::*;
use shotcoach_web_session::logic::shotmap::*;
use shotcoach_web_session::logic::trail::*;

fn shot(outcome: ShotOutcome, elapsed_ms: f64) -> ShotEvent {
    ShotEvent::new(format!("{:?}-{}", outcome, elapsed_ms), outcome, elapsed_ms)
}

#[test]
fn tally_shots_empty_and_counts() {
    assert_eq!(
        tally_shots(&[]),
        SessionTally {
            shots: 0,
            makes: 0,
            misses: 0,
            percentage: 0
        }
    );
    let events = vec![
        shot(ShotOutcome::Made, 1000.0),
        shot(ShotOutcome::Miss, 2000.0),
        shot(ShotOutcome::Made, 3000.0),
    ];
    assert_eq!(
        tally_shots(&events),
        SessionTally {
            shots: 3,
            makes: 2,
            misses: 1,
            percentage: 67
        }
    );
}

#[test]
fn remove_last_shot_does_not_mutate() {
    let events = vec![shot(ShotOutcome::Made, 1000.0), shot(ShotOutcome::Miss, 2000.0)];
    let removed = remove_last_shot(&events);
    assert_eq!(removed, vec![shot(ShotOutcome::Made, 1000.0)]);
    assert_eq!(events.len(), 2);
}

#[test]
fn format_duration_cases() {
    assert_eq!(format_duration(65_000.0), "01:05");
    assert_eq!(format_duration(3_661_000.0), "1:01:01");
}

#[test]
fn recording_helpers() {
    assert_eq!(
        pick_recording_mime_type(|m| m.contains("mp4")),
        "video/mp4;codecs=avc1,mp4a.40.2"
    );
    assert_eq!(pick_recording_mime_type(|_| false), "");
    assert_eq!(extension_for_mime_type("video/mp4;codecs=avc1"), "mp4");
    assert_eq!(extension_for_mime_type("video/webm;codecs=vp9"), "webm");
    let events = vec![shot(ShotOutcome::Made, 1000.0), shot(ShotOutcome::Miss, 2000.0)];
    let export = build_session_export("2026-12-15T10:00:00.000Z", 3000.0, "video/webm", &events);
    assert_eq!(export.source, "device-camera");
    assert_eq!(export.tally.shots, 2);
    assert_eq!(export.tally.percentage, 50);
    assert_eq!(export.events, events);
}

fn ev(outcome: ShotOutcome, extra: impl FnOnce(&mut ShotEvent)) -> ShotEvent {
    let mut e = ShotEvent::new("e", outcome, 1000.0);
    extra(&mut e);
    e
}

fn seq_of(outcomes: &[ShotOutcome]) -> Vec<ShotEvent> {
    outcomes
        .iter()
        .enumerate()
        .map(|(i, o)| ShotEvent::new(format!("e{}", i + 1), *o, (i as f64 + 1.0) * 1000.0))
        .collect()
}

fn ctx() -> GoalContext {
    GoalContext::default()
}

#[test]
fn evaluate_goal_modes() {
    let made = ShotOutcome::Made;
    let miss = ShotOutcome::Miss;

    let cfg = SessionModeConfig::new(SessionModeType::Libre);
    let r = evaluate_goal(&cfg, &seq_of(&[made, miss]), &ctx());
    assert!(!r.finished);
    assert_eq!(r.stats.attempts, 2);

    let cfg = SessionModeConfig {
        mode_type: SessionModeType::Intentos,
        target: Some(3),
        duration_ms: None,
    };
    assert!(!evaluate_goal(&cfg, &seq_of(&[made, miss]), &ctx()).finished);
    let r = evaluate_goal(&cfg, &seq_of(&[made, miss, made]), &ctx());
    assert!(r.finished && r.reached);
    assert_eq!(r.progress.current, 3.0);

    let cfg = SessionModeConfig {
        mode_type: SessionModeType::Aciertos,
        target: Some(2),
        duration_ms: None,
    };
    let r = evaluate_goal(&cfg, &seq_of(&[miss, made, miss, made]), &ctx());
    assert!(r.finished);
    assert_eq!(r.stats.makes, 2);

    let cfg = SessionModeConfig {
        mode_type: SessionModeType::Racha,
        target: Some(3),
        duration_ms: None,
    };
    let mid = evaluate_goal(&cfg, &seq_of(&[made, made, miss, made]), &ctx());
    assert!(!mid.finished);
    assert_eq!(mid.stats.current_streak, 1);
    assert_eq!(mid.stats.best_streak, 2);
    let done = evaluate_goal(&cfg, &seq_of(&[made, made, miss, made, made, made]), &ctx());
    assert!(done.finished);
    assert_eq!(done.stats.best_streak, 3);

    let cfg = SessionModeConfig {
        mode_type: SessionModeType::Tiempo,
        target: None,
        duration_ms: Some(60_000.0),
    };
    let mut c = ctx();
    c.now_ms = 59_000.0;
    assert!(!evaluate_goal(&cfg, &seq_of(&[made]), &c).finished);
    c.now_ms = 60_000.0;
    assert!(evaluate_goal(&cfg, &seq_of(&[made]), &c).finished);

    let cfg = SessionModeConfig::new(SessionModeType::HastaFallar);
    let r = evaluate_goal(&cfg, &seq_of(&[made, made, miss, made]), &ctx());
    assert!(r.finished);
    assert_eq!(r.stats.run_before_first_miss, 2);
    assert!(!evaluate_goal(&cfg, &seq_of(&[made, made]), &ctx()).finished);

    let cfg = SessionModeConfig {
        mode_type: SessionModeType::Contrarreloj,
        target: Some(2),
        duration_ms: None,
    };
    let events = vec![
        ShotEvent::new("e1", made, 1000.0),
        ShotEvent::new("e2", miss, 2000.0),
        ShotEvent::new("e3", made, 3000.0),
    ];
    let r = evaluate_goal(&cfg, &events, &ctx());
    assert!(r.finished);
    assert_eq!(r.stats.completion_ms, Some(3000.0));

    let cfg = SessionModeConfig {
        mode_type: SessionModeType::Puntos,
        target: Some(5),
        duration_ms: None,
    };
    let events = seq_of(&[made, miss, made]);
    let mut c = ctx();
    c.points_by_id.insert("e1".into(), 3.0);
    c.points_by_id.insert("e2".into(), 0.0);
    c.points_by_id.insert("e3".into(), 2.0);
    let r = evaluate_goal(&cfg, &events, &c);
    assert!(r.finished);
    assert_eq!(r.stats.points, 5.0);

    let cfg = SessionModeConfig {
        mode_type: SessionModeType::Zonas,
        target: Some(2),
        duration_ms: None,
    };
    let events = seq_of(&[made, made, miss]);
    let mut c = ctx();
    c.zones_by_id.insert("e1".into(), "zone-a".into());
    c.zones_by_id.insert("e2".into(), "zone-a".into());
    c.zones_by_id.insert("e3".into(), "zone-b".into());
    let r = evaluate_goal(&cfg, &events, &c);
    assert!(!r.finished);
    assert_eq!(r.stats.distinct_zones_made, 1);

    let cfg = SessionModeConfig {
        mode_type: SessionModeType::Duelo,
        target: Some(2),
        duration_ms: None,
    };
    let events = vec![
        ev(made, |e| e.player = Some(ShotPlayer::A)),
        ev(made, |e| e.player = Some(ShotPlayer::B)),
        ev(miss, |e| e.player = Some(ShotPlayer::A)),
        ev(made, |e| e.player = Some(ShotPlayer::A)),
    ];
    let r = evaluate_goal(&cfg, &events, &ctx());
    assert!(r.finished);
    assert_eq!(r.stats.winner, Some(ShotPlayer::A));
    assert_eq!(r.stats.player_makes[&ShotPlayer::A], 2);
    assert_eq!(r.stats.player_makes[&ShotPlayer::B], 1);
}

#[test]
fn zones_and_points_for_events_assigns() {
    let rim = RimEllipse {
        cx: 0.6,
        cy: 0.4,
        rx: 0.015,
        ry: 0.007,
    };
    let mut made = ShotEvent::new("made", ShotOutcome::Made, 1000.0);
    made.release_x = Some(0.35);
    made.release_y = Some(0.55);
    let mut miss = ShotEvent::new("miss", ShotOutcome::Miss, 2000.0);
    miss.release_x = Some(0.35);
    miss.release_y = Some(0.55);
    let manual = ShotEvent::new("manual", ShotOutcome::Made, 3000.0);
    let events = vec![made.clone(), miss.clone(), manual.clone()];
    let (zones, points) = zones_and_points_for_events(&events, Some(&rim), 16.0 / 9.0);
    assert!(zones.get(&made.id).is_some());
    let made_pts = points[&made.id];
    assert!(made_pts == 2.0 || made_pts == 3.0);
    assert_eq!(points[&miss.id], 0.0);
    assert_eq!(points[&manual.id], 2.0);
    assert!(!zones.contains_key(&manual.id));
}

struct MemoryStorage {
    map: HashMap<String, String>,
}

impl StorageLike for MemoryStorage {
    fn get_item(&self, key: &str) -> Option<String> {
        self.map.get(key).cloned()
    }
    fn set_item(&mut self, key: &str, value: &str) {
        self.map.insert(key.to_string(), value.to_string());
    }
}

fn stats(partial: impl FnOnce(&mut GoalStats)) -> GoalStats {
    let mut s = GoalStats {
        attempts: 10,
        makes: 6,
        misses: 4,
        best_streak: 3,
        current_streak: 0,
        run_before_first_miss: 2,
        points: 14.0,
        distinct_zones_made: 4,
        duration_ms: 120_000.0,
        completion_ms: None,
        player_makes: [(ShotPlayer::A, 0), (ShotPlayer::B, 0)].into_iter().collect(),
        winner: None,
    };
    partial(&mut s);
    s
}

#[test]
fn records_build_best_is_record() {
    let cfg = SessionModeConfig {
        mode_type: SessionModeType::Contrarreloj,
        target: Some(10),
        duration_ms: None,
    };
    let fast = build_record(
        &cfg,
        true,
        &stats(|s| s.completion_ms = Some(90_000.0)),
        "2026-12-15T00:00:00Z",
        "fast",
    );
    let slow = build_record(
        &cfg,
        true,
        &stats(|s| s.completion_ms = Some(150_000.0)),
        "2026-12-15T01:00:00Z",
        "slow",
    );
    assert_eq!(fast.metric, 90_000.0);
    assert_eq!(best_for_mode(&[slow.clone(), fast.clone()], SessionModeType::Contrarreloj).unwrap().id, "fast");
    assert!(is_record(&fast, &[]));
    assert!(!is_record(&slow, &[fast.clone()]));

    let cfg = SessionModeConfig {
        mode_type: SessionModeType::Racha,
        target: Some(8),
        duration_ms: None,
    };
    let reached = build_record(&cfg, true, &stats(|s| s.best_streak = 8), "t", "reached");
    let partial = build_record(&cfg, false, &stats(|s| s.best_streak = 5), "t2", "partial");
    assert_eq!(reached.metric, 8.0);
    assert!(!partial.counted);
    assert_eq!(best_for_mode(&[partial, reached.clone()], SessionModeType::Racha).unwrap().id, "reached");

    let cfg = SessionModeConfig {
        mode_type: SessionModeType::Intentos,
        target: Some(50),
        duration_ms: None,
    };
    let rec = build_record(&cfg, true, &stats(|s| s.makes = 31), "t", "r");
    assert!(rec.counted);
    assert_eq!(rec.metric, 31.0);

    let cfg = SessionModeConfig::new(SessionModeType::Libre);
    let rec = build_record(&cfg, false, &stats(|_| {}), "t", "l");
    assert!(!rec.counted);
    assert!(best_for_mode(&[rec], SessionModeType::Libre).is_none());
}

#[test]
fn records_persistence_roundtrip_and_corrupt() {
    let mut storage = MemoryStorage { map: HashMap::new() };
    let cfg = SessionModeConfig {
        mode_type: SessionModeType::Intentos,
        target: Some(50),
        duration_ms: None,
    };
    let rec = build_record(&cfg, true, &stats(|s| s.makes = 20), "t", "rec1");
    save_records(&[rec.clone()], Some(&mut storage));
    let loaded = load_records(Some(&storage));
    assert_eq!(loaded.len(), 1);
    assert_eq!(loaded[0].id, "rec1");
    assert_eq!(loaded[0].metric, 20.0);
    assert!(load_records(Some(&MemoryStorage { map: HashMap::new() })).is_empty());
    let mut corrupt = MemoryStorage { map: HashMap::new() };
    corrupt.set_item(STORAGE_KEY, "{broken");
    assert!(load_records(Some(&corrupt)).is_empty());
}

#[test]
fn audio_report_helpers() {
    assert_eq!(report_text(27, 50), "27 de 50 encistellats");
    assert_eq!(report_text(0, 50), "0 de 50 encistellats");
    assert!(should_report(50, 50));
    assert!(should_report(100, 50));
    assert!(!should_report(49, 50));
    assert!(!should_report(0, 50));
    assert!(!should_report(50, 0));
}

struct FakeHud {
    texts: Vec<(String, String)>,
    fill_style: String,
}

impl VideoHudContext for FakeHud {
    fn set_fill_style(&mut self, style: &str) {
        self.fill_style = style.to_string();
    }
    fn set_font(&mut self, _font: &str) {}
    fn set_text_align(&mut self, _align: &str) {}
    fn set_text_baseline(&mut self, _baseline: &str) {}
    fn fill_rect(&mut self, _x: f64, _y: f64, _w: f64, _h: f64) {}
    fn round_rect(&mut self, _x: f64, _y: f64, _w: f64, _h: f64, _r: f64) {}
    fn begin_path(&mut self) {}
    fn arc(&mut self, _x: f64, _y: f64, _radius: f64, _start: f64, _end: f64) {}
    fn fill(&mut self) {}
    fn fill_text(&mut self, text: &str, _x: f64, _y: f64) {
        self.texts.push((text.to_string(), self.fill_style.clone()));
    }
    fn measure_text_width(&mut self, text: &str) -> f64 {
        text.len() as f64 * 10.0
    }
}

#[test]
fn video_overlay_hud() {
    let events = vec![
        ShotEvent::new("a", ShotOutcome::Made, 1000.0),
        ShotEvent::new("b", ShotOutcome::Miss, 3000.0),
        ShotEvent::new("c", ShotOutcome::Made, 5000.0),
    ];
    assert_eq!(tally_at(&events, 0.0).shots, 0);
    assert_eq!(tally_at(&events, 3000.0).percentage, 50);
    assert_eq!(tally_at(&events, 60_000.0).percentage, 67);

    let mut hud = FakeHud {
        texts: Vec::new(),
        fill_style: String::new(),
    };
    draw_video_hud(&mut hud, 1280.0, 720.0, 5000.0, &events);
    let drawn: Vec<&str> = hud.texts.iter().map(|t| t.0.as_str()).collect();
    assert!(drawn.iter().any(|t| t.contains("REC")));
    assert!(drawn.contains(&"3 / 2"));
    assert!(drawn.contains(&"67%"));

    let mut hud = FakeHud {
        texts: Vec::new(),
        fill_style: String::new(),
    };
    draw_video_hud(&mut hud, 1280.0, 720.0, 0.0, &events);
    assert!(hud.texts.iter().any(|t| t.0 == "0 / 0"));
}

// ── shot map ────────────────────────────────────────────────────────────────

const RIM: RimEllipse = RimEllipse {
    cx: 0.5965,
    cy: 0.4183,
    rx: 0.015,
    ry: 0.0067,
};
const ASPECT: f64 = 16.0 / 9.0;

fn map_shot(id: &str, outcome: ShotOutcome, elapsed_ms: f64, release: Option<(f64, f64)>) -> ShotEvent {
    let mut e = ShotEvent::new(id, outcome, elapsed_ms);
    if let Some((x, y)) = release {
        e.release_x = Some(x);
        e.release_y = Some(y);
    }
    e
}

fn release_from_reference(
    reference: (f64, f64),
    reference_distance_m: f64,
    distance_m: f64,
    lateral_m: f64,
) -> (f64, f64) {
    let dx = reference.0 - RIM.cx;
    let dy_w = (reference.1 - RIM.cy) / ASPECT;
    let len = (dx * dx + dy_w * dy_w).sqrt();
    let ux = dx / len;
    let uy = dy_w / len;
    let scale = reference_distance_m / len;
    let dx_img = (distance_m * ux + lateral_m * uy) / scale;
    let dy_w_img = (distance_m * uy - lateral_m * ux) / scale;
    (RIM.cx + dx_img, RIM.cy + dy_w_img * ASPECT)
}

fn close(a: f64, b: f64, eps: f64) -> bool {
    (a - b).abs() <= eps
}

#[test]
fn shot_map_geometry() {
    let p = clamp_to_court_display(-1.0, -1.0);
    assert!(close(p.u, 0.061, 1e-9) && close(p.v, 0.14, 1e-9));
    let p = clamp_to_court_display(2.0, 2.0);
    assert!(close(p.u, 0.933, 1e-9) && close(p.v, 0.912, 1e-9));
    let p = clamp_to_court_display(0.5, 0.5);
    assert!(close(p.u, 0.5, 1e-9) && close(p.v, 0.5, 1e-9));

    assert_eq!(zone_id_at_court_display(0.5, 0.25), ShootingZoneId::PaintCenter);
    assert_eq!(zone_id_at_court_display(0.5, 0.53), ShootingZoneId::PaintCenter);
    assert_eq!(zone_id_at_court_display(0.5, 0.6), ShootingZoneId::MidCenter);
    assert_eq!(zone_id_at_court_display(0.5, 0.85), ShootingZoneId::ThreeC);
    assert_eq!(zone_id_at_court_display(0.1, 0.2), ShootingZoneId::CornerL);
    assert_eq!(zone_id_at_court_display(0.1, 0.6), ShootingZoneId::ThreeL);
    assert_eq!(zone_id_at_court_display(0.9, 0.2), ShootingZoneId::CornerR);
    assert_eq!(zone_id_at_court_display(0.9, 0.6), ShootingZoneId::ThreeR);
    assert_eq!(zone_id_at_court_display(0.25, 0.4), ShootingZoneId::WingLTop);
    assert_eq!(zone_id_at_court_display(0.25, 0.55), ShootingZoneId::WingLMid);
    assert_eq!(zone_id_at_court_display(0.75, 0.4), ShootingZoneId::WingRTop);
    assert_eq!(zone_id_at_court_display(0.75, 0.55), ShootingZoneId::WingRMid);
    assert_eq!(zone_id_at_court_display(0.2, 0.75), ShootingZoneId::ThreeL);
    assert_eq!(zone_id_at_court_display(0.8, 0.75), ShootingZoneId::ThreeR);

    let zones = shooting_zones();
    assert_eq!(zones.len(), 11);
    for zone in zones {
        assert_eq!(zone_id_at_court_display(zone.label_pos.u, zone.label_pos.v), zone.id);
    }

    assert_eq!(zone_fill_color(None), "#64748b");
    assert_eq!(zone_fill_color(Some(49.9)), "#ab261d");
    assert_eq!(zone_fill_color(Some(50.0)), "#f2bf56");
    assert_eq!(zone_fill_color(Some(70.0)), "#f2bf56");
    assert_eq!(zone_fill_color(Some(70.1)), "#56973b");
}

#[test]
fn shot_map_calibration() {
    let reference = (0.411, 0.57);
    let projected = project_to_court(
        ReleasePoint { x: reference.0, y: reference.1 },
        &RIM,
        ASPECT,
        None,
        0.0,
    );
    assert!(!projected.calibrated);
    assert_eq!(projected.lateral_m, 0.0);
    assert!(close(projected.u, MITJA_HOOP_U, 1e-5));
    assert!(projected.distance_m > 2.0 && projected.distance_m < 5.0);
    assert!(projected.v > MITJA_HOOP_V && projected.v < 0.7);
    let z = zone_id_at_court_display(projected.u, projected.v);
    assert!(z == ShootingZoneId::PaintCenter || z == ShootingZoneId::MidCenter);

    let projected = project_to_court(
        ReleasePoint { x: reference.0, y: reference.1 },
        &RIM,
        ASPECT,
        Some(ReleasePoint { x: reference.0, y: reference.1 }),
        4.6,
    );
    assert!(projected.calibrated);
    assert!(close(projected.distance_m, 4.6, 1e-6));
    assert!(close(projected.lateral_m, 0.0, 1e-6));
    assert!(close(projected.u, MITJA_HOOP_U, 1e-6));
    assert!(projected.v > 0.55 && projected.v < 0.7);
    assert_eq!(zone_id_at_court_display(projected.u, projected.v), ShootingZoneId::MidCenter);

    let three = release_from_reference(reference, 4.6, 6.75, 0.0);
    let at_arc = project_to_court(
        ReleasePoint { x: three.0, y: three.1 },
        &RIM,
        ASPECT,
        Some(ReleasePoint { x: reference.0, y: reference.1 }),
        4.6,
    );
    assert!(close(at_arc.distance_m, 6.75, 1e-5));
    assert!(close(at_arc.v, 0.783, 0.01));
    assert_eq!(zone_id_at_court_display(at_arc.u, at_arc.v), ShootingZoneId::ThreeC);

    let far = release_from_reference(reference, 4.6, 9.2, 0.0);
    let far_projected = project_to_court(
        ReleasePoint { x: far.0, y: far.1 },
        &RIM,
        ASPECT,
        Some(ReleasePoint { x: reference.0, y: reference.1 }),
        4.6,
    );
    assert!(close(far_projected.distance_m, 9.2, 1e-5));
    assert!(close(far_projected.lateral_m, 0.0, 1e-5));
    assert!(far_projected.v > at_arc.v);
    assert_eq!(zone_id_at_court_display(far_projected.u, far_projected.v), ShootingZoneId::ThreeC);

    let half = release_from_reference(reference, 4.6, 12.4, 0.0);
    let half_projected = project_to_court(
        ReleasePoint { x: half.0, y: half.1 },
        &RIM,
        ASPECT,
        Some(ReleasePoint { x: reference.0, y: reference.1 }),
        4.6,
    );
    assert!(close(half_projected.v, 0.912, 0.001));
    assert_eq!(zone_id_at_court_display(half_projected.u, half_projected.v), ShootingZoneId::ThreeC);

    let shifted = release_from_reference(reference, 4.6, 4.6, 1.5);
    let side = project_to_court(
        ReleasePoint { x: shifted.0, y: shifted.1 },
        &RIM,
        ASPECT,
        Some(ReleasePoint { x: reference.0, y: reference.1 }),
        4.6,
    );
    assert!(close(side.distance_m, 4.6, 1e-5));
    assert!(close(side.lateral_m, 1.5, 1e-5));
    assert!(side.u > MITJA_HOOP_U + 0.05);
    assert_eq!(zone_id_at_court_display(side.u, side.v), ShootingZoneId::MidCenter);

    let wing_three = release_from_reference(reference, 4.6, 6.75, 2.6);
    let wing = project_to_court(
        ReleasePoint { x: wing_three.0, y: wing_three.1 },
        &RIM,
        ASPECT,
        Some(ReleasePoint { x: reference.0, y: reference.1 }),
        4.6,
    );
    assert!(wing.u > MITJA_HOOP_U + 0.1);
    assert_eq!(zone_id_at_court_display(wing.u, wing.v), ShootingZoneId::ThreeR);

    let ids: Vec<&str> = DISTANCE_PRESETS.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, vec!["ft", "three", "half", "custom"]);
    assert_eq!(DISTANCE_PRESETS[0].distance_m, 4.6);
    assert_eq!(DISTANCE_PRESETS[2].distance_m, 12.4);

    let events = vec![
        map_shot("a", ShotOutcome::Made, 1000.0, Some(reference)),
        map_shot("b", ShotOutcome::Miss, 2000.0, None),
    ];
    let cal = ShotMapCalibration {
        reference_shot_id: Some("a".into()),
        reference_distance_m: 4.6,
    };
    assert_eq!(calibration_label(&cal, &events), "Calibrat amb el tir 1 a 4,6 m");
    assert_eq!(
        calibration_label(&ShotMapCalibration::default(), &events),
        "Calibratge orientatiu (mida del cèrcol)"
    );
}

#[test]
fn shot_map_model_and_stats() {
    assert!(release_point_from_event(&map_shot("manual", ShotOutcome::Made, 1000.0, None)).is_none());
    let rp = release_point_from_event(&map_shot("auto", ShotOutcome::Made, 1000.0, Some((0.4, 0.55)))).unwrap();
    assert_eq!((rp.x, rp.y), (0.4, 0.55));
    let mut bad = map_shot("bad", ShotOutcome::Made, 1000.0, Some((f64::NAN, 0.5)));
    bad.release_x = Some(f64::NAN);
    assert!(release_point_from_event(&bad).is_none());

    let reference = (0.411, 0.57);
    let far = release_from_reference(reference, 4.6, 7.2, 0.0);
    let events = vec![
        map_shot("ft1", ShotOutcome::Made, 1000.0, Some(reference)),
        map_shot("ft2", ShotOutcome::Miss, 2000.0, Some(reference)),
        map_shot("far", ShotOutcome::Made, 3000.0, Some(far)),
        map_shot("manual", ShotOutcome::Made, 4000.0, None),
    ];
    let cal = ShotMapCalibration {
        reference_shot_id: Some("ft1".into()),
        reference_distance_m: 4.6,
    };
    let mapped = build_shot_map(&events, Some(&RIM), ASPECT, &cal, &HashMap::new());
    let ids: Vec<&str> = mapped.iter().map(|m| m.event.id.as_str()).collect();
    assert_eq!(ids, vec!["ft1", "ft2", "far"]);
    assert_eq!(mapped[0].zone_id, ShootingZoneId::MidCenter);
    assert_eq!(mapped[2].zone_id, ShootingZoneId::ThreeC);

    let mut overrides = HashMap::new();
    overrides.insert("ft2".to_string(), CourtDisplayPoint { u: 0.1, v: 0.2 });
    let dragged = build_shot_map(&events, Some(&RIM), ASPECT, &cal, &overrides);
    let moved = dragged.iter().find(|m| m.event.id == "ft2").unwrap();
    assert_eq!(moved.zone_id, ShootingZoneId::CornerL);
    assert!(moved.manual_placement);
    assert!(close(moved.u, 0.1, 1e-6));

    assert!(build_shot_map(
        &[map_shot("a", ShotOutcome::Made, 1000.0, Some((0.4, 0.55)))],
        None,
        ASPECT,
        &ShotMapCalibration::default(),
        &HashMap::new()
    )
    .is_empty());

    let events = vec![
        map_shot("a", ShotOutcome::Made, 1000.0, Some(reference)),
        map_shot("b", ShotOutcome::Miss, 2000.0, Some(reference)),
        map_shot("c", ShotOutcome::Made, 3000.0, Some(far)),
    ];
    let cal = ShotMapCalibration {
        reference_shot_id: Some("a".into()),
        reference_distance_m: 4.6,
    };
    let mapped = build_shot_map(&events, Some(&RIM), ASPECT, &cal, &HashMap::new());
    let stats = compute_zone_stats(&mapped);
    assert_eq!(
        stats[&ShootingZoneId::MidCenter],
        ZoneStats {
            made: 1,
            attempted: 2,
            pct: Some(50.0)
        }
    );
    assert_eq!(
        stats[&ShootingZoneId::ThreeC],
        ZoneStats {
            made: 1,
            attempted: 1,
            pct: Some(100.0)
        }
    );
    assert_eq!(
        stats[&ShootingZoneId::CornerL],
        ZoneStats {
            made: 0,
            attempted: 0,
            pct: None
        }
    );
    assert_eq!(stats.len(), 11);
}

// ── trail ───────────────────────────────────────────────────────────────────

fn pts(list: &[(f64, f64, f64)]) -> Vec<shotcoach_web_session::logic::detection::TrackPoint> {
    list.iter()
        .map(|&(t, x, y)| shotcoach_web_session::logic::detection::TrackPoint::new(t, x, y))
        .collect()
}

fn detected(partial: impl FnOnce(&mut shotcoach_web_session::logic::detection::DetectedShot)) -> shotcoach_web_session::logic::detection::DetectedShot {
    let mut s = shotcoach_web_session::logic::detection::DetectedShot {
        outcome: ShotOutcome::Made,
        t_ms: 1000.0,
        rim_distance: 0.4,
        row_offset: 0.1,
        release_x: 0.4,
        release_y: 0.6,
        apex_x: 0.55,
        apex_y: 0.3,
    };
    partial(&mut s);
    s
}

#[test]
fn trail_live_and_frozen() {
    let mut store = ShotTrailStore::default();
    store.ingest(1, &pts(&[(0.0, 0.4, 0.6), (500.0, 0.5, 0.35), (1000.0, 0.58, 0.42)]), 1000.0);
    let items = store.draw_items(1000.0);
    assert_eq!(items.len(), 1);
    assert!(items[0].outcome.is_none());
    assert_eq!(items[0].points.len(), 3);
    assert!(items[0].points[0].alpha < items[0].points[2].alpha);

    let mut store = ShotTrailStore::default();
    store.ingest(1, &pts(&[(0.0, 0.4, 0.6), (1000.0, 0.58, 0.42)]), 1000.0);
    assert_eq!(store.draw_items(2500.0).len(), 0);

    let flight = pts(&[
        (0.0, 0.2, 0.7),
        (400.0, 0.3, 0.68),
        (600.0, 0.4, 0.6),
        (800.0, 0.55, 0.3),
        (1000.0, 0.6, 0.45),
        (1200.0, 0.62, 0.7),
    ]);
    let mut store = ShotTrailStore::default();
    store.ingest(7, &flight, 1200.0);
    store.on_shot(&detected(|s| s.t_ms = 1000.0));
    let at_shot = store.draw_items(1000.0);
    assert_eq!(at_shot.len(), 1);
    assert_eq!(at_shot[0].outcome, Some(ShotOutcome::Made));
    assert!(close(at_shot[0].points[0].x, 0.4, 1e-9) && close(at_shot[0].points[0].y, 0.6, 1e-9));
    let last = at_shot[0].points.last().unwrap();
    assert!(close(last.x, 0.6, 1e-9) && close(last.y, 0.45, 1e-9));
    let head_alpha = at_shot[0].points.iter().map(|p| p.alpha).fold(f64::NEG_INFINITY, f64::max);

    let mid_fade = store.draw_items(1000.0 + TRAIL_FADE_MS / 2.0);
    assert_eq!(mid_fade.len(), 1);
    let mid_alpha = mid_fade[0].points.iter().map(|p| p.alpha).fold(f64::NEG_INFINITY, f64::max);
    assert!(mid_alpha > 0.0 && mid_alpha < head_alpha * 0.75);
    assert_eq!(store.draw_items(1000.0 + TRAIL_FADE_MS + 1.0).len(), 0);

    let mut store = ShotTrailStore::default();
    store.ingest(7, &flight, 1200.0);
    store.on_shot(&detected(|s| {
        s.t_ms = 1000.0;
        s.outcome = ShotOutcome::Miss;
    }));
    let items = store.draw_items(1100.0);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].outcome, Some(ShotOutcome::Miss));
}

#[test]
fn trail_map_cover_point() {
    let (x, y) = map_cover_point(0.5, 0.5, 640.0, 480.0, 1600.0, 900.0);
    assert!(close(x, 800.0, 1e-9) && close(y, 450.0, 1e-9));
    let (x, y) = map_cover_point(0.0, 0.0, 640.0, 480.0, 1600.0, 900.0);
    assert!(close(x, 0.0, 1e-9) && close(y, -150.0, 1e-9));
    let (x, y) = map_cover_point(1.0, 1.0, 640.0, 480.0, 1600.0, 900.0);
    assert!(close(x, 1600.0, 1e-9) && close(y, 1050.0, 1e-9));
    let (x, y) = map_cover_point(0.25, 0.75, 1280.0, 720.0, 1280.0, 720.0);
    assert!(close(x, 320.0, 1e-9) && close(y, 540.0, 1e-9));
}

struct FakeTrailCanvas {
    calls: Vec<(String, f64)>,
    stroke_style: String,
    line_width: f64,
    arcs: usize,
    fills: usize,
}

impl TrailCanvas for FakeTrailCanvas {
    fn set_stroke_style(&mut self, style: &str) {
        self.stroke_style = style.to_string();
    }
    fn set_line_width(&mut self, width: f64) {
        self.line_width = width;
    }
    fn set_line_cap(&mut self, _cap: &str) {}
    fn set_line_join(&mut self, _join: &str) {}
    fn begin_path(&mut self) {}
    fn move_to(&mut self, _x: f64, _y: f64) {}
    fn line_to(&mut self, _x: f64, _y: f64) {}
    fn stroke(&mut self) {
        self.calls.push((self.stroke_style.clone(), self.line_width));
    }
}

#[test]
fn trail_draw_shot_trails() {
    let mut ctx = FakeTrailCanvas {
        calls: Vec::new(),
        stroke_style: String::new(),
        line_width: 0.0,
        arcs: 0,
        fills: 0,
    };
    let mut store = ShotTrailStore::default();
    store.ingest(1, &pts(&[(0.0, 0.4, 0.6), (500.0, 0.5, 0.35), (1000.0, 0.58, 0.42)]), 1000.0);
    let items = store.draw_items(1000.0);
    draw_shot_trails(&mut ctx, &items, 1280.0, 720.0, 1280.0, 720.0);
    assert!(!ctx.calls.is_empty());
    let widths: Vec<f64> = ctx.calls.iter().map(|c| c.1).collect();
    let max_w = widths.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
    let min_w = widths.iter().cloned().fold(f64::INFINITY, f64::min);
    assert!(max_w > min_w);
    assert!(ctx.calls.iter().all(|c| c.0.starts_with("rgba(255,138,")));
    assert_eq!(ctx.arcs, 0);
    assert_eq!(ctx.fills, 0);
}

// ── camera guidance ─────────────────────────────────────────────────────────

const W: usize = 320;
const H: usize = 180;
const RIM_RGB: [u8; 3] = [228, 116, 32];

fn make_frame(paint: impl Fn(usize, usize) -> Option<[u8; 3]>) -> RgbaFrame {
    let mut data = vec![0u8; W * H * 4];
    for y in 0..H {
        for x in 0..W {
            let rgb = paint(x, y).unwrap_or([24, 28, 36]);
            let i = (y * W + x) * 4;
            data[i] = rgb[0];
            data[i + 1] = rgb[1];
            data[i + 2] = rgb[2];
            data[i + 3] = 255;
        }
    }
    RgbaFrame {
        width: W,
        height: H,
        data,
    }
}

fn rim_paint(cx: f64, cy: f64) -> impl Fn(usize, usize) -> Option<[u8; 3]> {
    move |x, y| {
        let dx = (x as f64 - cx) / 48.0;
        let dy = (y as f64 - cy) / 12.0;
        let d = dx * dx + dy * dy;
        if (0.35..=1.0).contains(&d) {
            Some(RIM_RGB)
        } else {
            None
        }
    }
}

#[test]
fn guidance_pixels_and_light() {
    assert!(is_rim_pixel(228.0, 116.0, 32.0));
    assert!(!is_rim_pixel(210.0, 160.0, 130.0));
    assert!(!is_rim_pixel(184.0, 132.0, 84.0));
    assert!(!is_rim_pixel(240.0, 240.0, 238.0));
    assert!(!is_warm_orange_pixel(196.0, 136.0, 84.0));
    assert!(!is_warm_orange_pixel(170.0, 105.0, 70.0));
    assert!(is_warm_orange_pixel(228.0, 116.0, 32.0));
    assert!(is_warm_orange_pixel(230.0, 120.0, 40.0));

    let steady: Vec<f64> = (0..20).map(|i| 100.0 + (i % 3) as f64).collect();
    let r = estimate_light_stability(&steady);
    assert!(r.stable);
    assert!(r.mean > 99.0);
    let flicker: Vec<f64> = (0..20).map(|i| if i % 2 == 1 { 150.0 } else { 85.0 }).collect();
    assert!(!estimate_light_stability(&flicker).stable);
    assert!(!estimate_light_stability(&[100.0, 100.0, 100.0]).stable);
}

#[test]
fn guidance_detect_hoop_cases() {
    let rim = rim_paint(190.0, 60.0);
    let hoop_box = detect_hoop(&make_frame(&rim)).expect("hoop");
    let cx = hoop_box.x + hoop_box.width / 2.0;
    let cy = hoop_box.y + hoop_box.height / 2.0;
    assert!(close(cx, 190.0 / W as f64, 0.05));
    assert!(close(cy, 60.0 / H as f64, 0.05));

    let board = |x: usize, y: usize| -> Option<[u8; 3]> {
        if (100..=280).contains(&x) && (8..58).contains(&y) {
            Some([238, 240, 242])
        } else {
            None
        }
    };
    let frame = make_frame(|x, y| board(x, y).or_else(|| rim(x, y)));
    assert!(detect_hoop(&frame).is_some());

    let ball = |x: usize, y: usize| -> Option<[u8; 3]> {
        let dx = x as f64 - 160.0;
        let dy = y as f64 - 90.0;
        if dx * dx + dy * dy <= 30.0 * 30.0 {
            Some(RIM_RGB)
        } else {
            None
        }
    };
    assert!(detect_hoop(&make_frame(ball)).is_none());

    let square = |x: usize, y: usize| -> Option<[u8; 3]> {
        if (150..=190).contains(&x) && (40..=80).contains(&y) {
            Some(RIM_RGB)
        } else {
            None
        }
    };
    assert!(detect_hoop(&make_frame(square)).is_none());
    assert!(detect_hoop(&make_frame(|_, _| None)).is_none());

    let rack = |x: usize, y: usize| -> Option<[u8; 3]> {
        if (100..172).contains(&x) && (60..108).contains(&y) && ((x / 9) + (y / 9)) % 2 == 0 {
            Some(RIM_RGB)
        } else {
            None
        }
    };
    assert!(detect_hoop(&make_frame(rack)).is_none());

    let brick = |x: usize, y: usize| -> Option<[u8; 3]> {
        if (40..=200).contains(&x) && (30..=75).contains(&y) {
            Some([190, 120, 80])
        } else {
            None
        }
    };
    assert!(detect_hoop(&make_frame(brick)).is_none());
}

#[test]
fn guidance_refine_and_rim_ellipse() {
    let rim = RimEllipse {
        cx: 0.447,
        cy: 0.343,
        rx: 0.0156,
        ry: 0.0097,
    };
    let refined = refine_rim_cx(rim, -2.6);
    assert!(close(refined.cx, 0.447 - 2.6 * 0.0156, 1e-6));
    assert_eq!(refined.cy, rim.cy);
    assert_eq!(refine_rim_cx(rim, 4.5), rim);
    assert_eq!(refine_rim_cx(rim, f64::NAN), rim);

    let rim_paint_fn = rim_paint(190.0, 60.0);
    let box_ = detect_hoop(&make_frame(&rim_paint_fn)).unwrap();
    let r = box_.rim.unwrap();
    assert!(close(r.cx, 190.0 / W as f64, 0.01));
    assert!(close(r.cy, 60.0 / H as f64, 0.01));
    assert!(close(r.rx, 48.0 / W as f64, 0.01));
    assert!(close(r.ry, 12.0 / H as f64, 0.01));

    let base = HoopBox {
        x: 0.4,
        y: 0.3,
        width: 0.3,
        height: 0.13,
        score: 0.8,
        rim: Some(RimEllipse {
            cx: 0.5,
            cy: 0.33,
            rx: 0.15,
            ry: 0.0667,
        }),
    };
    let mut tracker = HoopTracker::new(2, 0.06, 0);
    assert!(tracker.update(Some(base)).is_none());
    let mut moved = base;
    moved.rim = Some(RimEllipse {
        cx: 0.52,
        ..base.rim.unwrap()
    });
    let confirmed = tracker.update(Some(moved)).unwrap();
    let cr = confirmed.rim.unwrap();
    assert!(close(cr.cx, 0.51, 1e-5));
    assert!(close(cr.rx, 0.15, 1e-5));
}

fn hash_gray(x: i32, y: i32) -> f32 {
    let mut h = x.wrapping_mul(374761393).wrapping_add(y.wrapping_mul(668265263));
    h = (h ^ (h >> 13)).wrapping_mul(1274126177);
    (((h ^ (h >> 16)) as u32) % 256) as f32
}

fn gray_frame(shift_x: i32, shift_y: i32) -> Vec<f32> {
    let mut out = vec![0.0f32; W * H];
    for y in 0..H as i32 {
        for x in 0..W as i32 {
            out[(y as usize) * W + x as usize] = hash_gray(x - shift_x, y - shift_y);
        }
    }
    out
}

#[test]
fn guidance_estimate_shift() {
    let a = gray_frame(0, 0);
    assert!(estimate_shift(&a, &a, W, H) < 0.5);
    let magnitude = estimate_shift(&gray_frame(0, 0), &gray_frame(2, -1), W, H);
    assert!(magnitude > 1.6 && magnitude < 2.8);
    let flat = vec![128.0f32; W * H];
    assert!(estimate_shift(&flat, &flat, W, H).is_infinite());
}

#[test]
fn guidance_grayscale_and_trackers() {
    let frame = RgbaFrame {
        width: 1,
        height: 1,
        data: vec![255, 0, 0, 255],
    };
    assert!(close(to_grayscale(&frame)[0] as f64, 0.299 * 255.0, 1.0));

    let mut tracker = StabilityTracker::new(2000.0, 0.75);
    assert!(!tracker.update(0.2, 1000.0));
    assert!(!tracker.update(0.2, 2999.0));
    assert!(tracker.update(0.2, 3000.0));
    assert_eq!(tracker.progress_at(3000.0), 1.0);

    let mut tracker = StabilityTracker::new(2000.0, 0.75);
    tracker.update(0.2, 0.0);
    assert!(!tracker.update(3.0, 1000.0));
    assert!(!tracker.update(0.2, 2000.0));
    assert!(!tracker.update(0.2, 3999.0));
    assert!(tracker.update(0.2, 4000.0));

    let mut tracker = StabilityTracker::new(2000.0, 0.75);
    assert!(!tracker.update(f64::INFINITY, 0.0));
    assert_eq!(tracker.progress_at(5000.0), 0.0);

    let box_ = HoopBox {
        x: 0.4,
        y: 0.3,
        width: 0.3,
        height: 0.13,
        score: 0.8,
        rim: None,
    };
    let mut tracker = HoopTracker::new(5, 0.06, 0);
    for _ in 0..4 {
        assert!(tracker.update(Some(box_)).is_none());
    }
    assert!(tracker.update(Some(box_)).is_some());

    let mut tracker = HoopTracker::new(3, 0.06, 0);
    tracker.update(Some(box_));
    tracker.update(Some(box_));
    assert!(tracker.update(None).is_none());
    assert!(tracker.update(Some(box_)).is_none());
    assert!(tracker.update(Some(box_)).is_none());
    assert!(tracker.update(Some(box_)).is_some());

    let mut tracker = HoopTracker::new(3, 0.06, 0);
    tracker.update(Some(box_));
    tracker.update(Some(box_));
    let elsewhere = HoopBox { x: 0.05, ..box_ };
    assert!(tracker.update(Some(elsewhere)).is_none());
    assert!(tracker.update(Some(elsewhere)).is_none());
    assert!(tracker.update(Some(elsewhere)).is_some());

    let mut tracker = HoopTracker::new(2, 0.06, 1);
    tracker.update(Some(box_));
    assert!(tracker.update(Some(box_)).is_some());
    assert!(tracker.update(None).is_some());
    assert!(tracker.update(None).is_none());
}

#[test]
fn guidance_rim_two_taps_and_cover_mapping() {
    let rim = rim_from_two_taps((0.5965, 0.4183), (0.6115, 0.45), 16.0 / 9.0);
    assert!(close(rim.cx, 0.5965, 1e-6));
    assert!(close(rim.cy, 0.4183, 1e-6));
    assert!(close(rim.rx, 0.015, 1e-6));
    assert!(close(rim.ry, 0.015 * (16.0 / 9.0) * 0.25, 1e-6));
    let rim = rim_from_two_taps((1.2, -0.1), (1.2, 0.1), 0.0);
    assert_eq!(rim.cx, 1.0);
    assert_eq!(rim.cy, 0.0);
    assert!(rim.rx >= 0.004 && rim.ry >= 0.003);

    let (x, y) = to_cover_point(500.0, 250.0, 1000.0, 500.0, 1600.0, 900.0);
    assert!(close(x, 0.5, 1e-5) && close(y, 0.5, 1e-5));
    let (x, y) = to_cover_point(0.0, 0.0, 1000.0, 500.0, 800.0, 600.0);
    assert!(close(x, 0.0, 1e-5) && close(y, 125.0 / 750.0, 1e-5));
    assert_eq!(to_cover_point(0.0, 0.0, 0.0, 0.0, 800.0, 600.0), (0.0, 0.0));

    let rect = to_cover_rect(0.1, 0.2, 0.3, 0.15, 320.0, 180.0, 1920.0, 1080.0);
    assert!(close(rect.left, 10.0, 1e-5) && close(rect.top, 20.0, 1e-5));
    assert!(close(rect.width, 30.0, 1e-5) && close(rect.height, 15.0, 1e-5));
    let rect = to_cover_rect(0.5, 0.5, 0.2, 0.2, 1000.0, 500.0, 1600.0, 900.0);
    assert!(close(rect.left, 50.0, 1e-5) && close(rect.top, 50.0, 1e-5));
    assert!(close(rect.width, 20.0, 1e-5) && close(rect.height, 22.5, 1e-5));
}
