mod common;

use shotcoach_core::detect::{dfine_postprocess, yolo_postprocess, DfineDetector};
use shotcoach_core::img::Frame;
use shotcoach_core::pipeline::{process_session, process_video, Rim};
use shotcoach_core::video::probe;
use std::path::Path;

#[test]
fn parabola_pipeline_recovers_arc_and_entry_angle() {
    let tmp = tempfile::tempdir().unwrap();
    let clip = tmp.path().join("synthetic.mp4");
    let out = tmp.path().join("annotated.mp4");
    let metrics_path = tmp.path().join("metrics.json");
    common::make_synthetic_clip(&clip);

    let metrics = process_video(&clip, &out, &metrics_path, None).expect("process_video");

    assert!(out.exists() && std::fs::metadata(&out).unwrap().len() > 0);
    let info = probe(&out).unwrap();
    assert!(info.frames >= 50, "frames={}", info.frames);

    let saved: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&metrics_path).unwrap()).unwrap();
    assert_eq!(saved, metrics);
    let shots = metrics["shots"].as_array().unwrap();
    assert_eq!(shots.len(), 1);
    let shot = &shots[0];
    assert!(shot["arc_peak_y"].as_f64().unwrap() < shot["release_y"].as_f64().unwrap() - 60.0);
    assert!(shot["entry_angle_deg"].as_f64().unwrap() > 25.0);
    assert!(shot["flight_frames"].as_i64().unwrap() >= 40);
}

#[test]
fn missing_file_raises() {
    let tmp = tempfile::tempdir().unwrap();
    let err = process_video(&tmp.path().join("nope.mp4"), &tmp.path().join("o.mp4"), &tmp.path().join("m.json"), None)
        .unwrap_err();
    assert!(err.to_string().contains("FileNotFoundError"), "{err}");
}

#[test]
fn session_splits_makes_and_misses() {
    let tmp = tempfile::tempdir().unwrap();
    let clip = tmp.path().join("session.mp4");
    common::make_two_shot_clip(&clip);
    let out = tmp.path().join("out");
    let rim = Rim::parse("0.78125,0.5").unwrap();
    let manifest = process_session(&clip, &out, Some(&rim), 3, 1280, 1280, 0.045, None).expect("process_session");

    assert_eq!(manifest["counts"], serde_json::json!({"make": 1, "miss": 1, "unknown": 0}));
    let shots = manifest["shots"].as_array().unwrap();
    let results: Vec<&str> = shots.iter().map(|s| s["result"].as_str().unwrap()).collect();
    assert_eq!(results, vec!["make", "miss"]);
    for shot in shots {
        let annotated = out.join("shots").join(shot["clip"].as_str().unwrap());
        assert!(annotated.exists() && std::fs::metadata(&annotated).unwrap().len() > 0);
        assert!(shot["metrics"]["entry_angle_deg"].as_f64().unwrap() > 0.0);
    }
}

fn pred_with_anchor(cols: &[(usize, &[(usize, f32)])]) -> Vec<f32> {
    let mut pred = vec![0.0f32; 84 * 8400];
    for (anchor, values) in cols {
        for (row, value) in *values {
            pred[row * 8400 + anchor] = *value;
        }
    }
    pred
}

#[test]
fn sports_ball_score_reads_class_column_32() {
    let pred = pred_with_anchor(&[(0, &[(0, 320.0), (1, 320.0), (2, 100.0), (3, 100.0), (36, 0.9)])]);
    let hit = yolo_postprocess(&pred, 0.25, 1.0, 0.0, 0.0);
    let (x, y) = hit.expect("ball detected");
    assert!((x - 320.0).abs() < 1.0 && (y - 320.0).abs() < 1.0);
}

#[test]
fn other_class_column_32_is_not_reported_as_ball() {
    let pred = pred_with_anchor(&[(0, &[(0, 320.0), (1, 320.0), (2, 100.0), (3, 100.0), (32, 0.9)])]);
    assert!(yolo_postprocess(&pred, 0.25, 1.0, 0.0, 0.0).is_none());
}

#[test]
fn box_coordinates_map_back_through_letterbox() {
    let pred = pred_with_anchor(&[(0, &[(0, 320.0), (1, 320.0), (2, 100.0), (3, 100.0), (36, 0.9)])]);
    let (x, y) = yolo_postprocess(&pred, 0.25, 2.0, 0.0, 140.0).expect("ball detected");
    assert!((x - 160.0).abs() < 1.0 && (y - 90.0).abs() < 1.0);
}

#[test]
fn dfine_postprocess_returns_structured_detections() {
    let boxes = vec![0.5f32; 300 * 4];
    let low = vec![-10.0f32; 300 * 3];
    let out = dfine_postprocess(&low, &boxes, 640, 360, 0.3);
    assert!(out.balls.is_empty() && out.rims.is_empty() && out.persons.is_empty());
    let zero = vec![0.0f32; 300 * 3];
    let out = dfine_postprocess(&zero, &boxes, 640, 360, 0.3);
    assert_eq!(out.balls.len(), 300);
    assert_eq!(out.rims.len(), 300);
    assert_eq!(out.persons.len(), 300);
    assert!((out.balls[0].2 - 0.5).abs() < 1e-6);
    assert!((out.balls[0].0 - 320.0).abs() < 1e-3 && (out.balls[0].1 - 180.0).abs() < 1e-3);
}

#[test]
fn dfine_detect_returns_structured_detections() {
    let candidates = [
        Path::new("../../data/models/dfine-s-ball-fp16.onnx").to_path_buf(),
        Path::new("C:/Users/iClon Xtr/.capy/work/models/dfine-s-ball-fp16.onnx").to_path_buf(),
    ];
    let model = candidates.iter().find(|p| p.exists());
    let Some(model) = model else {
        eprintln!("skipping: D-FINE model not installed");
        return;
    };
    let mut det = DfineDetector::new(model, 0.3).expect("load dfine");
    let frame = Frame::new(640, 360, [200, 160, 120]);
    let out = det.detect(&frame, None);
    for item in out.balls.iter().chain(out.rims.iter()) {
        assert!(item.2 >= 0.0 && item.2 <= 1.0);
    }
    for item in &out.persons {
        assert!(item.2 >= item.0 && item.3 >= item.1);
        assert!(item.4 >= 0.0 && item.4 <= 1.0);
    }
}
