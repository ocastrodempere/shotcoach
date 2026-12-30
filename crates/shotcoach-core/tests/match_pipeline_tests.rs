mod common;

use serde_json::{json, Value};
use shotcoach_core::match_pipeline::{process_match, shot_type_for, xfg_for, zone_for};
use shotcoach_core::video::probe;
use std::path::PathBuf;
use std::sync::OnceLock;

struct Analysed {
    _tmp: tempfile::TempDir,
    truth: common::Truth,
    dataset: Value,
    out: PathBuf,
    stages: Vec<(String, f64)>,
    config: Value,
    clip: PathBuf,
}

static ANALYSED: OnceLock<Analysed> = OnceLock::new();

fn analysed() -> &'static Analysed {
    ANALYSED.get_or_init(|| {
        let tmp = tempfile::tempdir().unwrap();
        let clip = tmp.path().join("synthetic-match.mp4");
        let truth = common::make_match_clip(&clip);
        let config = json!({
            "rim": truth.rim,
            "paint": truth.paint,
            "detector": "hsv",
            "teams": {
                "home": {"name": "CB Prat", "short": "PRA"},
                "away": {"name": "CB L'Hospitalet", "short": "HOS"}
            },
            "players": {"home": [{"number": 7, "name": "Jugador Prueba"}]},
            "competition": "Liga de prueba",
            "venue": "Pabellón de prueba",
            "date": "2026-12-25"
        });
        let out = tmp.path().join("out");
        let mut stages: Vec<(String, f64)> = Vec::new();
        let mut progress = |st: &str, f: f64, _d: &str| {
            stages.push((st.to_string(), f));
        };
        let dataset =
            process_match(&clip, &out, &config, Some(&mut progress), None).expect("process_match");
        Analysed {
            _tmp: tmp,
            truth,
            dataset,
            out,
            stages,
            config,
            clip,
        }
    })
}

#[test]
fn detects_every_shot_and_ignores_pass_and_dribble() {
    let a = analysed();
    let ds = &a.dataset;
    let events = ds["events"].as_array().unwrap();
    assert_eq!(events.len(), a.truth.shots.len());
    assert_eq!(a.truth.shots.len(), 8);
    assert_eq!(ds["meta"]["shots"], 8);
    assert_eq!(ds["meta"]["made"], 4);
    assert_eq!(ds["meta"]["miss"], 4);
    for (ev, gt) in events.iter().zip(a.truth.shots.iter()) {
        let t = ev["t"].as_f64().unwrap();
        assert!((t - gt.start_sec).abs() < 0.3, "t={t} gt={}", gt.start_sec);
    }
}

#[test]
fn outcomes_zones_types_and_misses_match_ground_truth() {
    let a = analysed();
    for (ev, gt) in a.dataset["events"]
        .as_array()
        .unwrap()
        .iter()
        .zip(a.truth.shots.iter())
    {
        let t = ev["t"].as_f64().unwrap();
        assert_eq!(ev["outcome"].as_str().unwrap(), gt.outcome, "t={t}");
        assert_eq!(ev["shotType"].as_str().unwrap(), gt.shot_type, "t={t}");
        assert_eq!(ev["zone"].as_str().unwrap(), gt.zone, "t={t}");
        if gt.outcome == "miss" {
            assert_eq!(
                ev.get("missType").and_then(|v| v.as_str()),
                gt.miss_type.as_deref(),
                "t={t}"
            );
        } else {
            assert!(ev.get("missType").is_none(), "t={t}");
        }
        let pts = if gt.shot_type == "3P" { 3 } else { 2 };
        assert_eq!(ev["points"].as_i64().unwrap(), pts);
    }
}

#[test]
fn court_position_distance_and_parabola_are_accurate() {
    let a = analysed();
    for (ev, gt) in a.dataset["events"]
        .as_array()
        .unwrap()
        .iter()
        .zip(a.truth.shots.iter())
    {
        let t = ev["t"].as_f64().unwrap();
        let (gx, gz) = gt.release;
        assert!(
            (ev["courtX"].as_f64().unwrap() - gx).abs() < 0.45,
            "t={t} courtX={} gx={gx}",
            ev["courtX"]
        );
        assert!(
            (ev["courtZ"].as_f64().unwrap() - gz).abs() < 0.45,
            "t={t} courtZ={} gz={gz}",
            ev["courtZ"]
        );
        let dist = ev["distanceM"].as_f64().unwrap();
        assert!(
            (dist - gt.distance_m).abs() < 0.35,
            "t={t} dist={dist} gt={}",
            gt.distance_m
        );
        let p = &ev["parabola"];
        assert!(
            (p["apexHeightM"].as_f64().unwrap() - gt.apex).abs() < 0.35,
            "t={t} apex={} gt={}",
            p["apexHeightM"],
            gt.apex
        );
        assert!(
            (p["releaseHeightM"].as_f64().unwrap() - gt.h0).abs() < 0.35,
            "t={t}"
        );
        let entry = p["entryAngleDeg"].as_f64().unwrap();
        assert!((30.0..=75.0).contains(&entry), "t={t} entry={entry}");
        let release = p["releaseAngleDeg"].as_f64().unwrap();
        assert!((30.0..=80.0).contains(&release), "t={t} release={release}");
        let flight = p["flightTimeS"].as_f64().unwrap();
        assert!((0.5..=2.5).contains(&flight), "t={t} flight={flight}");
        let arc = p["arcType"].as_str().unwrap();
        assert!(matches!(arc, "high" | "normal" | "flat"));
        let xfg = p["xfg"].as_f64().unwrap();
        assert!((0.2..=0.8).contains(&xfg), "t={t} xfg={xfg}");
        let tdist = p["targetDistanceM"].as_f64().unwrap();
        if ev["outcome"] == "made" {
            assert!(
                (tdist - dist).abs() < 0.05,
                "t={t} tdist={tdist} dist={dist}"
            );
        } else {
            assert!(
                dist - 2.0 <= tdist && tdist <= dist + 0.8,
                "t={t} tdist={tdist} dist={dist}"
            );
        }
        let u = ev["u"].as_f64().unwrap();
        let v = ev["v"].as_f64().unwrap();
        assert!(
            (0.0..=1.0).contains(&u) && (0.0..=1.0).contains(&v),
            "t={t} u={u} v={v}"
        );
        assert!(
            ev["confidence"].as_f64().unwrap() >= 0.6,
            "t={t} conf={}",
            ev["confidence"]
        );
    }
}

#[test]
fn match_json_schema_score_and_quarters() {
    let a = analysed();
    let ds = &a.dataset;
    let saved: Value =
        serde_json::from_str(&std::fs::read_to_string(a.out.join("match.json")).unwrap()).unwrap();
    assert_eq!(saved, *ds);
    assert_eq!(ds["schema"], "shotcoach.match.v1");
    let m = &ds["match"];
    assert_eq!(m["teams"]["home"]["name"], "CB Prat");
    assert_eq!(m["teams"]["away"]["short"], "HOS");
    assert_eq!(m["competition"], "Liga de prueba");
    assert_eq!(m["date"], "2026-12-25");
    assert_eq!(m["quarters"], 4);
    assert!(m["quarterSeconds"].as_f64().unwrap() >= 1.0);
    assert_eq!(m["finalScore"], json!({"home": 10, "away": 0}));
    let qs = m["quarterScores"].as_array().unwrap();
    assert_eq!(
        qs.iter().map(|q| q["home"].as_i64().unwrap()).sum::<i64>(),
        10
    );
    assert_eq!(
        qs.iter().map(|q| q["away"].as_i64().unwrap()).sum::<i64>(),
        0
    );
    let roster = m["teams"]["home"]["roster"].as_array().unwrap();
    let names: Vec<&str> = roster.iter().map(|p| p["name"].as_str().unwrap()).collect();
    assert_eq!(names, vec!["Jugador Prueba", "Sin asignar"]);
    assert_eq!(roster[0]["number"], 7);
    let events = ds["events"].as_array().unwrap();
    assert!(events.iter().all(|ev| ev["player"] == "home-unassigned"));
    assert!(events.iter().all(|ev| ev["team"] == "home"));
    let mut score = 0i64;
    for (i, ev) in events.iter().enumerate() {
        assert_eq!(ev["id"].as_str().unwrap(), format!("s-{:03}", i + 1));
        if ev["outcome"] == "made" {
            score += ev["points"].as_i64().unwrap();
        }
        assert_eq!(ev["scoreAfter"], json!({"home": score, "away": 0}));
        assert_eq!(ev["flags"]["clutch"], false);
        assert_eq!(ev["playType"], "Sin clasificar");
    }
    let meta = &ds["meta"];
    assert_eq!(meta["detector"], "hsv");
    assert_eq!(meta["video"]["fps"].as_f64().unwrap(), 25.0);
    assert_eq!(meta["video"]["width"], 960);
    assert_eq!(meta["video"]["height"], 540);
    let rim_u = meta["calibration"]["rim"]["u"].as_f64().unwrap();
    let truth_u = a.truth.rim["u"].as_f64().unwrap();
    assert!((rim_u - truth_u).abs() < 1e-6);
    assert_eq!(meta["calibration"]["paint"].as_array().unwrap().len(), 4);
    let stage_ids: Vec<&str> = meta["stages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["id"].as_str().unwrap())
        .collect();
    assert_eq!(
        stage_ids,
        vec!["scan", "flights", "shots", "metrics", "write"]
    );
}

#[test]
fn progress_reports_all_stages() {
    let a = analysed();
    let seen: Vec<&str> = a.stages.iter().map(|(s, _)| s.as_str()).collect();
    for stage in ["scan", "flights", "shots", "metrics", "write"] {
        assert!(seen.contains(&stage), "missing stage {stage}");
    }
    assert_eq!(a.stages.last().unwrap(), &("write".to_string(), 1.0));
    assert!(a.stages.iter().all(|(_, f)| (0.0..=1.0).contains(f)));
}

#[test]
fn missing_calibration_is_rejected() {
    let tmp = tempfile::tempdir().unwrap();
    let clip = tmp.path().join("clip.mp4");
    std::fs::write(&clip, b"not a video").unwrap();
    let err = process_match(
        &clip,
        &tmp.path().join("out"),
        &json!({"detector": "hsv"}),
        None,
        None,
    )
    .unwrap_err();
    assert!(err.to_string().contains("calibración"), "{err}");
}

#[test]
fn zone_classifier_real_court() {
    assert_eq!(zone_for(0.0, 1.0, "2P"), "paint_center");
    assert_eq!(zone_for(2.0, 5.0, "2P"), "paint_center");
    assert_eq!(zone_for(0.0, 6.5, "2P"), "mid_center");
    assert_eq!(zone_for(-3.0, 4.0, "2P"), "wing_l_top");
    assert_eq!(zone_for(-3.0, 6.0, "2P"), "wing_l_mid");
    assert_eq!(zone_for(3.0, 6.0, "2P"), "wing_r_mid");
    assert_eq!(zone_for(0.0, 9.0, "2P"), "three_c");
    assert_eq!(zone_for(-5.0, 8.0, "2P"), "three_l");
    assert_eq!(zone_for(5.0, 8.0, "2P"), "three_r");
    assert_eq!(zone_for(-6.9, 2.0, "2P"), "corner_l");
    assert_eq!(zone_for(6.9, 2.0, "2P"), "corner_r");
    assert_eq!(zone_for(0.0, 5.8, "FT"), "ft");
    assert_eq!(shot_type_for("corner_l"), "3P");
    assert_eq!(shot_type_for("paint_center"), "2P");
    assert_eq!(shot_type_for("ft"), "FT");
    assert_eq!(xfg_for("FT", "ft", 4.6), 0.76);
    let x3 = xfg_for("3P", "three_c", 7.0);
    assert!(x3 > 0.2 && x3 < 0.4);
    let x2 = xfg_for("2P", "paint_center", 1.5);
    assert!(x2 > 0.3 && x2 < 0.6);
    assert_eq!(
        xfg_for("3P", "corner_l", 6.9),
        xfg_for("3P", "corner_r", 6.9)
    );
}

#[test]
fn default_run_is_not_downscaled() {
    let a = analysed();
    let meta = &a.dataset["meta"];
    assert_eq!(meta["downscaled"], false);
    assert_eq!(meta["workSize"], json!({"width": 960, "height": 540}));
    assert_eq!(meta["partial"], false);
    assert_eq!(meta["progress"], 100.0);
}

#[test]
fn downscale_working_copy_and_metadata() {
    let tmp = tempfile::tempdir().unwrap();
    let clip = tmp.path().join("synthetic-match.mp4");
    let truth = common::make_match_clip(&clip);
    let config =
        json!({"rim": truth.rim, "paint": truth.paint, "detector": "hsv", "maxScanWidth": 640});
    let out = tmp.path().join("out");
    let dataset = process_match(&clip, &out, &config, None, None).expect("process_match");
    let meta = &dataset["meta"];
    assert_eq!(meta["downscaled"], true);
    assert_eq!(meta["workSize"], json!({"width": 640, "height": 360}));
    assert_eq!(meta["video"]["width"], 960);
    assert_eq!(meta["video"]["height"], 540);
    let info = probe(&clip).unwrap();
    assert_eq!(meta["video"]["frames"].as_i64().unwrap(), info.frames);
    assert!((meta["video"]["fps"].as_f64().unwrap() - info.fps).abs() < 0.01);
    let dur = meta["video"]["durationS"].as_f64().unwrap();
    assert!((dur - info.frames as f64 / info.fps).abs() < 0.01);
    let ru = meta["calibration"]["rim"]["radiusU"].as_f64().unwrap();
    let tru = truth.rim["radiusU"].as_f64().unwrap();
    assert!((ru - tru).abs() < 1e-4, "ru={ru} tru={tru}");
    assert_eq!(
        dataset["events"].as_array().unwrap().len(),
        truth.shots.len()
    );
    assert_eq!(truth.shots.len(), 8);
    assert!(!out.join("work.mp4").exists());
}

#[test]
fn progressive_partials_and_final_matches_one_pass() {
    let a = analysed();
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("chunked");
    let mut partials: Vec<Value> = Vec::new();
    let mut on_disk: Vec<Value> = Vec::new();
    let mut config = a.config.clone();
    config["chunkSeconds"] = json!(4);
    let mut on_partial = |dataset: &Value| {
        partials.push(dataset.clone());
        let disk: Value =
            serde_json::from_str(&std::fs::read_to_string(out.join("match.json")).unwrap())
                .unwrap();
        on_disk.push(disk);
    };
    let dataset =
        process_match(&a.clip, &out, &config, None, Some(&mut on_partial)).expect("process_match");

    assert!(partials.len() >= 2, "partials={}", partials.len());
    assert!(partials.iter().all(|p| p["meta"]["partial"] == true));
    assert!(partials.iter().all(|p| p["match"]["status"] == "live"));
    let disk_shots: Vec<i64> = on_disk
        .iter()
        .map(|p| p["meta"]["shots"].as_i64().unwrap())
        .collect();
    let part_shots: Vec<i64> = partials
        .iter()
        .map(|p| p["meta"]["shots"].as_i64().unwrap())
        .collect();
    assert_eq!(disk_shots, part_shots);
    assert!(on_disk.iter().all(|p| p["meta"]["partial"] == true));

    let progresses: Vec<f64> = partials
        .iter()
        .map(|p| p["meta"]["progress"].as_f64().unwrap())
        .collect();
    let mut sorted_p = progresses.clone();
    sorted_p.sort_by(|x, y| x.partial_cmp(y).unwrap());
    assert_eq!(progresses, sorted_p);
    assert!(progresses[0] > 0.0 && progresses[0] < *progresses.last().unwrap());
    assert!(*progresses.last().unwrap() <= 100.0);
    let during_scan = partials
        .iter()
        .filter(|p| p["meta"]["partial"] == true && p["meta"]["progress"].as_f64().unwrap() < 60.0)
        .count();
    assert!(during_scan >= 2, "during_scan={during_scan}");
    assert!(partials[0]["meta"]["progress"].as_f64().unwrap() < 60.0);
    assert!(partials[0]["meta"]["shots"].as_i64().unwrap() >= 1);
    let mut sorted_shots = part_shots.clone();
    sorted_shots.sort();
    assert_eq!(part_shots, sorted_shots);
    assert_eq!(*part_shots.last().unwrap(), 8);

    for p in &partials {
        let mut made_home = 0i64;
        let mut made_away = 0i64;
        for ev in p["events"].as_array().unwrap() {
            if ev["outcome"] == "made" {
                let pts = ev["points"].as_i64().unwrap();
                if ev["team"] == "home" {
                    made_home += pts;
                } else {
                    made_away += pts;
                }
            }
        }
        assert_eq!(
            p["meta"]["shots"].as_i64().unwrap(),
            p["events"].as_array().unwrap().len() as i64
        );
        assert_eq!(
            p["match"]["finalScore"],
            json!({"home": made_home, "away": made_away})
        );
        let qs = p["match"]["quarterScores"].as_array().unwrap();
        assert_eq!(
            qs.iter().map(|q| q["home"].as_i64().unwrap()).sum::<i64>(),
            made_home
        );
        assert_eq!(
            qs.iter().map(|q| q["away"].as_i64().unwrap()).sum::<i64>(),
            made_away
        );
        assert_eq!(
            p["match"]["quarterSeconds"],
            a.dataset["match"]["quarterSeconds"]
        );
    }

    assert_eq!(dataset, a.dataset);
    let saved: Value =
        serde_json::from_str(&std::fs::read_to_string(out.join("match.json")).unwrap()).unwrap();
    assert_eq!(saved, dataset);
    assert_eq!(saved["meta"]["partial"], false);
    assert_eq!(saved["meta"]["progress"], 100.0);
    let ids: Vec<&str> = saved["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["id"].as_str().unwrap())
        .collect();
    assert_eq!(
        ids,
        (1..=8).map(|i| format!("s-{i:03}")).collect::<Vec<_>>()
    );
}
