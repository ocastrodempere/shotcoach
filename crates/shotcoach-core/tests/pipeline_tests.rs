use shotcoach_core::detect::{dfine_postprocess, yolo_postprocess, DfineDetector};
use shotcoach_core::img::Frame;
use std::path::Path;

fn pred_with_anchor(cols: &[(usize, &[(usize, f32)])]) -> Vec<f32> {
    // Bundled BODD model: [1, 8, 10164], basketball score row = 4 (class 0).
    let mut pred = vec![0.0f32; 8 * 10164];
    for (anchor, values) in cols {
        for (row, value) in *values {
            pred[row * 10164 + anchor] = *value;
        }
    }
    pred
}

#[test]
fn sports_ball_score_reads_bodd_basketball_row() {
    let pred = pred_with_anchor(&[(
        0,
        &[(0, 320.0), (1, 320.0), (2, 100.0), (3, 100.0), (4, 0.9)],
    )]);
    let hit = yolo_postprocess(&pred, 0.25, 1.0, 0.0, 0.0);
    let (x, y) = hit.expect("ball detected");
    assert!((x - 320.0).abs() < 1.0 && (y - 320.0).abs() < 1.0);
}

#[test]
fn other_bodd_class_is_not_reported_as_ball() {
    // Row 5 = hoop (class 1), not basketball.
    let pred = pred_with_anchor(&[(
        0,
        &[(0, 320.0), (1, 320.0), (2, 100.0), (3, 100.0), (5, 0.9)],
    )]);
    assert!(yolo_postprocess(&pred, 0.25, 1.0, 0.0, 0.0).is_none());
}

#[test]
fn box_coordinates_map_back_through_letterbox() {
    let pred = pred_with_anchor(&[(
        0,
        &[(0, 320.0), (1, 320.0), (2, 100.0), (3, 100.0), (4, 0.9)],
    )]);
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
        Path::new("../../models/dfine-s-ball-fp16.onnx").to_path_buf(),
        Path::new("../../data/models/dfine-s-ball-fp16.onnx").to_path_buf(),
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
