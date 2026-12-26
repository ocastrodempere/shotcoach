use serde::Deserialize;

use shotcoach_web_session::logic::analysis::*;
use shotcoach_web_session::logic::ball::*;
use shotcoach_web_session::logic::detection::*;
use shotcoach_web_session::logic::guidance::*;
use shotcoach_web_session::logic::session::ShotOutcome;

type Rgb = [u8; 3];
const BG: Rgb = [24, 28, 36];
const ORANGE: Rgb = [230, 120, 40];
const W: usize = 200;
const H: usize = 112;
const RIM: RimEllipse = RimEllipse {
    cx: 0.5,
    cy: 0.4,
    rx: 0.08,
    ry: 0.02,
};

fn solid_frame(width: usize, height: usize, rgb: Rgb) -> RgbaFrame {
    let mut data = vec![0u8; width * height * 4];
    for i in 0..width * height {
        let p = i * 4;
        data[p] = rgb[0];
        data[p + 1] = rgb[1];
        data[p + 2] = rgb[2];
        data[p + 3] = 255;
    }
    RgbaFrame {
        width,
        height,
        data,
    }
}

fn frame_with_square(base: &RgbaFrame, cx: isize, cy: isize, half: isize, rgb: Rgb) -> RgbaFrame {
    let mut data = base.data.clone();
    let (width, height) = (base.width as isize, base.height as isize);
    for y in (cy - half)..=(cy + half) {
        for x in (cx - half)..=(cx + half) {
            if x < 0 || y < 0 || x >= width || y >= height {
                continue;
            }
            let p = ((y * width + x) as usize) * 4;
            data[p] = rgb[0];
            data[p + 1] = rgb[1];
            data[p + 2] = rgb[2];
            data[p + 3] = 255;
        }
    }
    RgbaFrame {
        width: base.width,
        height: base.height,
        data,
    }
}

fn close(a: f64, b: f64, eps: f64) -> bool {
    (a - b).abs() <= eps
}

#[test]
fn ball_detector_cases() {
    let mut detector = BallDetector::default();
    let base = solid_frame(W, H, BG);
    let first = frame_with_square(&base, 60, 40, 1, ORANGE);
    assert!(detector.detect(&first).is_empty());

    let mut detector = BallDetector::default();
    detector.detect(&base);
    let moved = frame_with_square(&base, 80, 50, 1, ORANGE);
    let candidates = detector.detect(&moved);
    assert_eq!(candidates.len(), 1);
    assert!(close(candidates[0].x, 80.0 / W as f64, 0.001));
    assert!(close(candidates[0].y, 50.0 / H as f64, 0.001));
    assert_eq!(candidates[0].area, 9);

    let mut detector = BallDetector::default();
    let rim_frame = frame_with_square(&base, 100, 45, 1, ORANGE);
    detector.detect(&rim_frame);
    assert!(detector.detect(&rim_frame).is_empty());

    let mut detector = BallDetector::default();
    detector.detect(&base);
    let white = frame_with_square(&base, 80, 50, 1, [240, 240, 240]);
    assert!(detector.detect(&white).is_empty());
    let skin = frame_with_square(&base, 80, 50, 1, [210, 160, 130]);
    assert!(detector.detect(&skin).is_empty());

    let mut detector = BallDetector::default();
    detector.detect(&base);
    let huge = frame_with_square(&base, 100, 56, 5, ORANGE);
    assert!(detector.detect(&huge).is_empty());

    let dull: Rgb = [185, 140, 100];
    let mut plain = BallDetector::default();
    plain.detect(&base);
    assert!(plain.detect(&frame_with_square(&base, 80, 50, 1, dull)).is_empty());

    let mut learned = BallDetector::new(BallDetectorOptions {
        ball_color: Some(BallColor {
            r: 185.0,
            g: 140.0,
            b: 100.0,
        }),
        ..Default::default()
    });
    learned.detect(&base);
    let candidates = learned.detect(&frame_with_square(&base, 80, 50, 1, dull));
    assert_eq!(candidates.len(), 1);
    assert!(close(candidates[0].x, 80.0 / W as f64, 0.01));

    let mut grey = BallDetector::new(BallDetectorOptions {
        ball_color: Some(BallColor {
            r: 185.0,
            g: 140.0,
            b: 100.0,
        }),
        ..Default::default()
    });
    grey.detect(&base);
    assert!(grey.detect(&frame_with_square(&base, 80, 50, 1, [90, 90, 90])).is_empty());

    let mut detector = BallDetector::default();
    detector.detect(&base);
    let occluded = frame_with_square(&base, (W / 2) as isize, (H / 2) as isize, 40, [240, 240, 240]);
    for _ in 0..10 {
        assert!(detector.detect(&occluded).is_empty());
    }
    assert!(detector.last_frame_occluded);
    assert!(detector.detect(&base).is_empty());
    assert!(!detector.last_frame_occluded);
    let with_ball = frame_with_square(&base, 80, 50, 1, ORANGE);
    let candidates = detector.detect(&with_ball);
    assert_eq!(candidates.len(), 1);
    assert!(!detector.last_frame_occluded);
}

fn cand(x: f64, y: f64) -> BallCandidate {
    BallCandidate { x, y, area: 9 }
}

#[test]
fn ball_tracker_cases() {
    let mut tracker = BallTracker::new(BallTrackerOptions {
        gap_ms: 200.0,
        ..Default::default()
    });
    for i in 0..=5 {
        let step = tracker.update(
            &[cand(0.1 + i as f64 * 0.02, 0.5 + i as f64 * 0.03)],
            i as f64 * 33.0,
        );
        assert!(step.point.is_some());
        assert!(step.finished.is_none());
    }
    let ended = tracker.update(&[], 5.0 * 33.0 + 201.0);
    let finished = ended.finished.expect("finished");
    assert_eq!(finished.len(), 6);
    assert!(close(finished[0].x, 0.1, 1e-5));
    assert!(close(finished[5].y, 0.65, 1e-5));
    assert!(tracker.update(&[], 5.0 * 33.0 + 500.0).finished.is_none());

    let mut tracker = BallTracker::new(BallTrackerOptions {
        gap_ms: 200.0,
        ..Default::default()
    });
    tracker.update(&[cand(0.2, 0.2)], 0.0);
    let outlier = tracker.update(&[cand(0.8, 0.8)], 33.0);
    assert!(outlier.point.is_none());
    let finished = tracker.update(&[], 300.0).finished.expect("finished");
    assert_eq!(finished.len(), 1);

    let mut tracker = BallTracker::default();
    let step = tracker.update(
        &[
            BallCandidate { x: 0.2, y: 0.2, area: 4 },
            BallCandidate { x: 0.6, y: 0.6, area: 20 },
        ],
        0.0,
    );
    let p = step.point.unwrap();
    assert_eq!((p.t, p.x, p.y), (0.0, 0.6, 0.6));
}

fn arc_points(cross_x: f64) -> Vec<TrackPoint> {
    let apex_t = 0.4;
    let apex_y = 0.15;
    let a = 2.5;
    let vx = 0.1;
    let cross_t = apex_t + ((RIM.cy - apex_y) / a).sqrt();
    let x0 = cross_x - vx * cross_t;
    let mut points = Vec::new();
    for k in 0..=27 {
        let t_ms = k as f64 * 1000.0 / 30.0;
        let t = t_ms / 1000.0;
        points.push(TrackPoint::new(t_ms, x0 + vx * t, apex_y + a * (t - apex_t).powi(2)));
    }
    points
}

#[test]
fn ellipse_distance_cases() {
    assert_eq!(ellipse_distance(RIM.cx, RIM.cy, &RIM), 0.0);
    assert!(close(ellipse_distance(RIM.cx + RIM.rx, RIM.cy, &RIM), 1.0, 1e-6));
    assert!(close(
        ellipse_distance(RIM.cx + RIM.rx, RIM.cy + RIM.ry, &RIM),
        std::f64::consts::SQRT_2,
        1e-6
    ));
}

#[test]
fn analyse_track_cases() {
    let opts = ShotAnalysisOptions::default();
    let shot = analyse_track(&arc_points(RIM.cx), Some(&RIM), &opts).expect("shot");
    assert_eq!(shot.outcome, ShotOutcome::Made);
    assert!(shot.rim_distance <= 1.0);
    assert!(shot.row_offset.abs() < 0.2);
    assert!(shot.t_ms > 600.0 && shot.t_ms < 820.0);

    let shot = analyse_track(&arc_points(RIM.cx + 1.5 * RIM.rx), Some(&RIM), &opts).expect("shot");
    assert_eq!(shot.outcome, ShotOutcome::Miss);
    assert!(shot.rim_distance > 1.0);
    assert!(close(shot.row_offset, 1.5, 0.1));

    let rim = RimEllipse {
        cx: 0.5,
        cy: 0.4,
        rx: 0.02,
        ry: 0.01,
    };
    let bounce_raw: [(f64, f64, f64); 12] = [
        (0.0, 0.3, 0.62),
        (100.0, 0.37, 0.46),
        (200.0, 0.43, 0.33),
        (300.0, 0.47, 0.25),
        (400.0, 0.495, 0.245),
        (500.0, 0.52, 0.3),
        (600.0, 0.535, 0.38),
        (650.0, 0.515, 0.395),
        (700.0, 0.5, 0.42),
        (750.0, 0.5, 0.44),
        (800.0, 0.47, 0.52),
        (900.0, 0.44, 0.58),
    ];
    let bounce: Vec<TrackPoint> = bounce_raw
        .iter()
        .map(|&(t, x, y)| TrackPoint::new(t, x, y))
        .collect();
    let shot = analyse_track(&bounce, Some(&rim), &opts).expect("shot");
    assert_eq!(shot.outcome, ShotOutcome::Miss);
    let through: Vec<TrackPoint> = bounce
        .iter()
        .enumerate()
        .map(|(i, p)| {
            if i >= 6 {
                TrackPoint::new(p.t, 0.512, p.y)
            } else {
                *p
            }
        })
        .collect();
    assert_eq!(
        analyse_track(&through, Some(&rim), &opts).unwrap().outcome,
        ShotOutcome::Made
    );

    assert!(analyse_track(&arc_points(RIM.cx - 6.0 * RIM.rx), Some(&RIM), &opts).is_none());

    let flat: Vec<TrackPoint> = (0..20)
        .map(|k| TrackPoint::new(k as f64 * 1000.0 / 30.0, 0.4 + k as f64 * 0.002, 0.5 + k as f64 * 0.001))
        .collect();
    assert!(analyse_track(&flat, Some(&RIM), &opts).is_none());
    assert!(analyse_track(&arc_points(RIM.cx)[..4], Some(&RIM), &opts).is_none());
    assert!(analyse_track(&arc_points(RIM.cx), None, &opts).is_none());
    let bad_rim = RimEllipse { rx: 0.0, ..RIM };
    assert!(analyse_track(&arc_points(RIM.cx), Some(&bad_rim), &opts).is_none());

    let low: Vec<TrackPoint> = (0..28)
        .map(|k| {
            let t = k as f64 * 1000.0 / 30.0 / 1000.0;
            TrackPoint::new(t * 1000.0, 0.45 + t * 0.1, 0.45 + 0.15 * (t - 0.4).powi(2))
        })
        .collect();
    assert!(analyse_track(&low, Some(&RIM), &opts).is_none());
}

#[test]
fn live_tracker_stitches_and_evicts() {
    let mut tracker = LiveShotTracker::new(
        RIM,
        LiveShotTrackerOptions {
            gap_ms: 300.0,
            stitch: true,
            ..Default::default()
        },
    );
    let mut shots: Vec<ShotOutcome> = Vec::new();
    let pre: Vec<TrackPoint> = arc_points(RIM.cx).into_iter().filter(|p| p.t <= 400.0).collect();
    let post = [
        (1200.0, 0.52, 0.55),
        (1333.0, 0.525, 0.68),
        (1466.0, 0.53, 0.85),
    ];
    let mut t = 0.0;
    while t <= 1400.0 {
        let p = pre.iter().find(|q| (q.t - t).abs() < 17.0).copied();
        let post_p = if t >= 1200.0 {
            post.iter()
                .find(|q| (q.0 - t).abs() < 17.0)
                .map(|&(pt, x, y)| TrackPoint::new(pt, x, y))
        } else {
            None
        };
        let point = p.or(post_p);
        let shot = tracker.update(
            &point
                .map(|q| vec![BallCandidate { x: q.x, y: q.y, area: 20 }])
                .unwrap_or_default(),
            t,
        );
        if let Some(s) = shot {
            shots.push(s.outcome);
        }
        t += 33.0;
    }
    for k in 1..=8 {
        if let Some(s) = tracker.update(&[], 1500.0 + k as f64 * 200.0) {
            shots.push(s.outcome);
        }
    }
    assert_eq!(shots, vec![ShotOutcome::Made]);

    let mut tracker = LiveShotTracker::new(
        RIM,
        LiveShotTrackerOptions {
            gap_ms: 300.0,
            max_tracks: 4,
            ..Default::default()
        },
    );
    let junk = [(0.1, 0.2), (0.2, 0.2), (0.3, 0.25), (0.15, 0.3)];
    for k in 0..10 {
        let cs: Vec<BallCandidate> = junk
            .iter()
            .map(|&(x, y)| BallCandidate { x, y, area: 20 })
            .collect();
        tracker.update(&cs, k as f64 * 33.0);
    }
    let mut shots: Vec<ShotOutcome> = Vec::new();
    for p in arc_points(RIM.cx) {
        let shot = tracker.update(&[BallCandidate { x: p.x, y: p.y, area: 20 }], 330.0 + p.t);
        if let Some(s) = shot {
            shots.push(s.outcome);
        }
    }
    for k in 1..=8 {
        if let Some(s) = tracker.update(&[], 1500.0 + k as f64 * 200.0) {
            shots.push(s.outcome);
        }
    }
    assert_eq!(shots, vec![ShotOutcome::Made]);
}

#[test]
fn detector_tracker_classifier_pipeline() {
    fn run_pipeline(cross_x: f64) -> Option<DetectedShot> {
        let mut detector = BallDetector::default();
        let mut tracker = BallTracker::default();
        let base = solid_frame(W, H, BG);
        let apex_t = 0.4;
        let apex_y = 0.15;
        let a = 2.5;
        let vx = 0.1;
        let cross_t = apex_t + ((RIM.cy - apex_y) / a).sqrt();
        let x0 = cross_x - vx * cross_t;
        let mut finished: Option<Vec<TrackPoint>> = None;
        for k in 0..=27 {
            let t_ms = k as f64 * 1000.0 / 30.0;
            let t = t_ms / 1000.0;
            let x = x0 + vx * t;
            let y = apex_y + a * (t - apex_t).powi(2);
            let frame = frame_with_square(
                &base,
                (x * W as f64).round() as isize,
                (y * H as f64).round() as isize,
                1,
                ORANGE,
            );
            let step = tracker.update(&detector.detect(&frame), t_ms);
            if step.finished.is_some() {
                finished = step.finished;
            }
        }
        for k in 1..=8 {
            let step = tracker.update(&detector.detect(&base), 900.0 + k as f64 * 33.0);
            if step.finished.is_some() {
                finished = step.finished;
            }
        }
        finished.and_then(|f| analyse_track(&f, Some(&RIM), &ShotAnalysisOptions::default()))
    }
    let shot = run_pipeline(RIM.cx).expect("made shot");
    assert_eq!(shot.outcome, ShotOutcome::Made);
    let shot = run_pipeline(RIM.cx + 1.5 * RIM.rx).expect("miss shot");
    assert_eq!(shot.outcome, ShotOutcome::Miss);
}

// ── LiveShotAnalysis ────────────────────────────────────────────────────────

fn base_frame() -> RgbaFrame {
    solid_frame(W, H, BG)
}

fn frame_with_blob(base: &RgbaFrame, cx: isize, cy: isize) -> RgbaFrame {
    frame_with_square(base, cx, cy, 1, ORANGE)
}

fn fly(start_ms: f64, cross_x: f64, mut emit: impl FnMut(&RgbaFrame, f64)) {
    let base = base_frame();
    let apex_t = 0.4;
    let apex_y = 0.15;
    let a = 2.5;
    let vx = 0.1;
    let cross_t = apex_t + ((RIM.cy - apex_y) / a).sqrt();
    let x0 = cross_x - vx * cross_t;
    for k in 0..=27 {
        let t_ms = start_ms + k as f64 * 1000.0 / 30.0;
        let t = k as f64 * 1000.0 / 30.0 / 1000.0;
        let x = x0 + vx * t;
        let y = apex_y + a * (t - apex_t).powi(2);
        emit(
            &frame_with_blob(&base, (x * W as f64).round() as isize, (y * H as f64).round() as isize),
            t_ms,
        );
    }
    for k in 1..=8 {
        emit(&base, start_ms + 900.0 + k as f64 * 33.0);
    }
}

fn analysis_default() -> LiveShotAnalysis {
    LiveShotAnalysis::new(
        RIM,
        BallDetectorOptions::default(),
        LiveShotTrackerOptions::default(),
        None,
    )
}

#[test]
fn live_analysis_emits_made_and_miss() {
    let mut analysis = analysis_default();
    let mut shots = Vec::new();
    fly(0.0, RIM.cx, |frame, t| {
        if let Some(s) = analysis.push_frame(frame, t) {
            shots.push(s.outcome);
        }
    });
    assert_eq!(shots, vec![ShotOutcome::Made]);

    let mut analysis = analysis_default();
    let mut shots = Vec::new();
    fly(0.0, RIM.cx + 1.5 * RIM.rx, |frame, t| {
        if let Some(s) = analysis.push_frame(frame, t) {
            shots.push(s.outcome);
        }
    });
    assert_eq!(shots, vec![ShotOutcome::Miss]);

    let mut analysis = LiveShotAnalysis::new(
        RIM,
        BallDetectorOptions::default(),
        LiveShotTrackerOptions {
            cooldown_ms: 5000.0,
            ..Default::default()
        },
        None,
    );
    let mut shots = Vec::new();
    fly(0.0, RIM.cx, |frame, t| {
        if let Some(s) = analysis.push_frame(frame, t) {
            shots.push(s.outcome);
        }
    });
    fly(1500.0, RIM.cx + 1.5 * RIM.rx, |frame, t| {
        if let Some(s) = analysis.push_frame(frame, t) {
            shots.push(s.outcome);
        }
    });
    assert_eq!(shots, vec![ShotOutcome::Made]);

    let mut analysis = analysis_default();
    let mut shots = Vec::new();
    let mut push = |frame: &RgbaFrame, t: f64| {
        if let Some(s) = analysis.push_frame(frame, t) {
            shots.push(s.outcome);
        }
    };
    fly(0.0, RIM.cx, &mut push);
    fly(2500.0, RIM.cx + 1.5 * RIM.rx, &mut push);
    assert_eq!(shots, vec![ShotOutcome::Made, ShotOutcome::Miss]);
}

#[test]
fn live_analysis_lost_in_net_and_gaps() {
    let mut analysis = analysis_default();
    let mut shots = Vec::new();
    let base = base_frame();
    let apex_t = 0.4;
    let apex_y = 0.15;
    let a = 2.5;
    let vx = 0.1;
    let cross_t = apex_t + ((RIM.cy - apex_y) / a).sqrt();
    let x0 = RIM.cx - vx * cross_t;
    for k in 0..=22 {
        let t_ms = k as f64 * 1000.0 / 30.0;
        let t = t_ms / 1000.0;
        let x = x0 + vx * t;
        let y = apex_y + a * (t - apex_t).powi(2);
        if let Some(s) = analysis.push_frame(
            &frame_with_blob(&base, (x * W as f64).round() as isize, (y * H as f64).round() as isize),
            t_ms,
        ) {
            shots.push(s.outcome);
        }
    }
    let last_ms = 22.0 * 1000.0 / 30.0;
    for k in 1..=10 {
        if let Some(s) = analysis.push_frame(&base, last_ms + k as f64 * 33.0) {
            shots.push(s.outcome);
        }
    }
    assert_eq!(shots, vec![ShotOutcome::Made]);

    for stitch in [false, true] {
        let mut analysis = LiveShotAnalysis::new(
            RIM,
            BallDetectorOptions::default(),
            LiveShotTrackerOptions {
                gap_ms: 300.0,
                stitch,
                ..Default::default()
            },
            None,
        );
        let mut shots = Vec::new();
        for k in 0..=27 {
            let t_ms = k as f64 * 1000.0 / 30.0;
            let t = t_ms / 1000.0;
            let x = x0 + vx * t;
            let y = apex_y + a * (t - apex_t).powi(2);
            let frame = if (6..=11).contains(&k) {
                base.clone()
            } else {
                frame_with_blob(&base, (x * W as f64).round() as isize, (y * H as f64).round() as isize)
            };
            if let Some(s) = analysis.push_frame(&frame, t_ms) {
                shots.push(s.outcome);
            }
        }
        for k in 1..=8 {
            if let Some(s) = analysis.push_frame(&base, 900.0 + k as f64 * 33.0) {
                shots.push(s.outcome);
            }
        }
        assert_eq!(shots, vec![ShotOutcome::Made], "stitch={stitch}");
    }
}

#[test]
fn live_analysis_simultaneous_flights() {
    let mut analysis = analysis_default();
    let mut shots = Vec::new();
    let base = base_frame();
    let apex_t = 0.4;
    let apex_y = 0.15;
    let a = 2.5;
    let cross_t = apex_t + ((RIM.cy - apex_y) / a).sqrt();
    for k in 0..=27 {
        let t_ms = k as f64 * 1000.0 / 30.0;
        let t = t_ms / 1000.0;
        let y = apex_y + a * (t - apex_t).powi(2);
        let vx = 0.1;
        let xa = RIM.cx - vx * cross_t + vx * t;
        let xb = RIM.cx + 3.0 * RIM.rx - vx * cross_t + vx * t;
        let mut frame = frame_with_blob(&base, (xa * W as f64).round() as isize, (y * H as f64).round() as isize);
        frame = frame_with_blob(&frame, (xb * W as f64).round() as isize, (y * H as f64).round() as isize);
        if let Some(s) = analysis.push_frame(&frame, t_ms) {
            shots.push(s.outcome);
        }
    }
    for k in 1..=8 {
        if let Some(s) = analysis.push_frame(&base, 900.0 + k as f64 * 33.0) {
            shots.push(s.outcome);
        }
    }
    shots.sort_by_key(|o| format!("{:?}", o));
    assert_eq!(shots, vec![ShotOutcome::Made, ShotOutcome::Miss]);
}

#[test]
fn crop_and_remap() {
    let crop = crop_around_rim(
        &RimEllipse {
            cx: 0.6,
            cy: 0.4,
            rx: 0.02,
            ry: 0.01,
        },
        0.75,
    );
    assert!(close(crop.width, 0.75, 1e-6));
    assert!(close(crop.x0, 0.1, 1e-6));
    let remapped = remap_candidates(&[BallCandidate { x: 0.5, y: 0.4, area: 10 }], &crop);
    assert!(close(remapped[0].x, 0.475, 1e-6));
    let edge = crop_around_rim(
        &RimEllipse {
            cx: 0.95,
            cy: 0.4,
            rx: 0.02,
            ry: 0.01,
        },
        0.75,
    );
    assert!(edge.x0 + edge.width <= 1.0001);

    let hoop = HoopBox {
        x: 0.4,
        y: 0.35,
        width: 0.2,
        height: 0.1,
        score: 0.8,
        rim: Some(RimEllipse {
            cx: 0.5,
            cy: 0.4,
            rx: 0.1,
            ry: 0.05,
        }),
    };
    let rim = rim_from_crop_hoop(&hoop, &AnalysisCrop { x0: 0.25, width: 0.75 }).unwrap();
    assert!(close(rim.cx, 0.625, 1e-6));
    assert!(close(rim.cy, 0.4, 1e-6));
    assert!(close(rim.rx, 0.075, 1e-6));
    assert!(close(rim.ry, 0.05, 1e-6));
}

// ── real-footage fixtures ───────────────────────────────────────────────────

#[derive(Deserialize)]
struct Fixture {
    fps: f64,
    frames: usize,
    rim: RimFixture,
    candidates: Vec<[f64; 4]>,
}

#[derive(Deserialize)]
struct RimFixture {
    cx: f64,
    cy: f64,
    rx: f64,
    ry: f64,
}

fn run_fixture(fixture: &Fixture, every: usize, gap_ms: f64) -> Vec<DetectedShot> {
    let rim = RimEllipse {
        cx: fixture.rim.cx,
        cy: fixture.rim.cy,
        rx: fixture.rim.rx,
        ry: fixture.rim.ry,
    };
    let mut tracker = LiveShotTracker::new(
        rim,
        LiveShotTrackerOptions {
            gap_ms,
            ..Default::default()
        },
    );
    let mut by_frame: std::collections::HashMap<i64, Vec<BallCandidate>> = std::collections::HashMap::new();
    for c in &fixture.candidates {
        let frame = c[0] as i64;
        if frame % every as i64 != 0 {
            continue;
        }
        by_frame.entry(frame).or_default().push(BallCandidate {
            x: c[1],
            y: c[2],
            area: c[3] as usize,
        });
    }
    let mut shots = Vec::new();
    let mut frame = 0usize;
    while frame < fixture.frames {
        let cs = by_frame.get(&(frame as i64)).cloned().unwrap_or_default();
        if let Some(s) = tracker.update(&cs, frame as f64 * 1000.0 / fixture.fps) {
            shots.push(s);
        }
        frame += every;
    }
    let end_ms = fixture.frames as f64 * 1000.0 / fixture.fps;
    for extra in 0..8 {
        if let Some(s) = tracker.update(&[], end_ms + extra as f64 * 200.0) {
            shots.push(s);
        }
    }
    shots
}

#[test]
fn wide_angle_live_clip() {
    let fixture: Fixture = serde_json::from_str(include_str!("fixtures/wideAngleShot.json")).unwrap();
    let shots = run_fixture(&fixture, 1, 700.0);
    assert_eq!(shots.len(), 1);
    assert_eq!(shots[0].outcome, ShotOutcome::Made);
    assert!(shots[0].t_ms > 32_900.0 && shots[0].t_ms < 33_300.0);
    let shots = run_fixture(&fixture, 6, 700.0);
    assert_eq!(shots.len(), 1);
    assert_eq!(shots[0].outcome, ShotOutcome::Made);
}

#[test]
fn phone_reference_video() {
    let fixture: Fixture = serde_json::from_str(include_str!("fixtures/phoneCandidates.json")).unwrap();
    let shots = run_fixture(&fixture, 1, 150.0);
    let made = shots.iter().filter(|s| s.outcome == ShotOutcome::Made).count();
    let missed = shots.iter().filter(|s| s.outcome == ShotOutcome::Miss).count();
    assert_eq!((shots.len(), made, missed), (46, 23, 23));
    let mut previous: Option<&DetectedShot> = None;
    for shot in &shots {
        if let Some(prev) = previous {
            assert!(shot.t_ms - prev.t_ms >= 1200.0);
        }
        previous = Some(shot);
    }
    let end_ms = fixture.frames as f64 * 1000.0 / fixture.fps;
    for shot in &shots {
        assert!(shot.release_x > 0.3 && shot.release_x < 0.65);
        assert!(shot.release_y > 0.4 && shot.release_y < 0.75);
        assert!(shot.apex_y < fixture.rim.cy - fixture.rim.ry);
        assert!(shot.t_ms > 0.0 && shot.t_ms <= end_ms + 2000.0);
    }
}
