mod common;

use shotcoach_core::camera_track::{corner_distance, invert_h, sane_motion, track_camera};
use shotcoach_core::img::{apply_h, map_points, warp_perspective, Frame, Mat3};
use shotcoach_core::video::VideoWriter;
use std::path::Path;

const W: usize = 640;
const H: usize = 360;

fn write_video(path: &Path, frames: &[Frame]) {
    let mut writer = VideoWriter::create(path, W, H, 25.0).expect("video writer");
    for f in frames {
        writer.write_frame(f).unwrap();
    }
    writer.finish().unwrap();
}

fn pan_sequence(reference: &Frame, n: usize) -> (Vec<Frame>, Vec<Mat3>) {
    let mut frames = Vec::new();
    let mut hs = Vec::new();
    for i in 0..n {
        let s = 1.0 + 0.002 * i as f64;
        let tx = 5.0 * i as f64;
        let ty = 1.5 * i as f64;
        let hm: Mat3 = [[s, 0.0, tx], [0.0, s, ty], [0.0, 0.0, 1.0]];
        frames.push(warp_perspective(reference, &hm, W, H, true));
        hs.push(hm);
    }
    (frames, hs)
}

#[test]
fn track_camera_recovers_known_pan() {
    let tmp = tempfile::tempdir().unwrap();
    let reference = common::floor_texture(7);
    let (frames, hs) = pan_sequence(&reference, 24);
    let video = tmp.path().join("pan.mp4");
    write_video(&video, &frames);

    let res = track_camera(&video, 0, 1, W, H, W, None, None).expect("track");
    assert!(res.coverage >= 0.9, "coverage={}", res.coverage);
    assert!(res.ref_features >= 30, "ref_features={}", res.ref_features);
    for i in 1..frames.len() {
        let hm = res
            .homographies
            .get(&(i as i64))
            .unwrap_or_else(|| panic!("frame {i} lost"));
        let got = apply_h(hm, W as f64 / 2.0, H as f64 / 2.0);
        let want = apply_h(&hs[i], W as f64 / 2.0, H as f64 / 2.0);
        let err = ((got.0 - want.0).powi(2) + (got.1 - want.1).powi(2)).sqrt();
        assert!(err < 6.0, "frame {i}: {got:?} vs {want:?}");
    }
}

#[test]
fn track_camera_reference_in_the_middle() {
    let tmp = tempfile::tempdir().unwrap();
    let reference = common::floor_texture(7);
    let (frames, hs) = pan_sequence(&reference, 21);
    let video = tmp.path().join("pan-mid.mp4");
    write_video(&video, &frames);

    let res = track_camera(&video, 10, 1, W, H, W, None, None).expect("track");
    assert!(res.coverage >= 0.85, "coverage={}", res.coverage);
    let inv10 = invert_h(&hs[10]).unwrap();
    for i in [0usize, 5, 15, 20] {
        let hm = res
            .homographies
            .get(&(i as i64))
            .unwrap_or_else(|| panic!("frame {i} lost"));
        let want = shotcoach_core::img::mat3_mul(&hs[i], &inv10);
        let got = apply_h(hm, W as f64 / 2.0, H as f64 / 2.0);
        let exp = apply_h(&want, W as f64 / 2.0, H as f64 / 2.0);
        let err = ((got.0 - exp.0).powi(2) + (got.1 - exp.1).powi(2)).sqrt();
        assert!(err < 8.0, "frame {i}: {got:?} vs {exp:?}");
    }
}

#[test]
fn sane_motion_rejects_jumps_and_flips() {
    let ok: Mat3 = [[1.0, 0.0, 8.0], [0.0, 1.0, 3.0], [0.0, 0.0, 1.0]];
    assert!(sane_motion(&ok, W, H));
    let jump: Mat3 = [[1.0, 0.0, 400.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    assert!(!sane_motion(&jump, W, H));
    let flip: Mat3 = [[-1.0, 0.0, W as f64], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    assert!(!sane_motion(&flip, W, H));
    let zoom: Mat3 = [[3.0, 0.0, 0.0], [0.0, 3.0, 0.0], [0.0, 0.0, 1.0]];
    assert!(!sane_motion(&zoom, W, H));
}

#[test]
fn corner_distance_and_invert() {
    let a: Mat3 = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    let b: Mat3 = [[1.0, 0.0, 10.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    assert!((corner_distance(&a, &b, W, H) - 10.0).abs() < 1e-6);
    let inv = invert_h(&b).expect("invertible");
    let (x, y) = apply_h(&b, 12.0, 34.0);
    let (x2, y2) = apply_h(&inv, x, y);
    assert!((x2 - 12.0).abs() < 1e-6 && (y2 - 34.0).abs() < 1e-6);
    let pts = map_points(&b, &[(0.0, 0.0), (10.0, 10.0)]);
    assert!((pts[0].0 - 10.0).abs() < 1e-9 && (pts[0].1 - 0.0).abs() < 1e-9);
    assert!((pts[1].0 - 20.0).abs() < 1e-9 && (pts[1].1 - 10.0).abs() < 1e-9);
}

#[test]
fn track_camera_rejects_mirrored_duplicate() {
    let tmp = tempfile::tempdir().unwrap();
    let reference = common::floor_texture(7);
    let mut mirror = Frame::new(W, H, [0, 0, 0]);
    for y in 0..H {
        for x in 0..W {
            mirror.set_pixel(x, y, reference.pixel(W - 1 - x, y));
        }
    }
    let mut canvas = Frame::new(W * 2, H, [200, 160, 120]);
    for y in 0..H {
        for x in 0..W {
            canvas.set_pixel(x, y, reference.pixel(x, y));
            canvas.set_pixel(W + x, y, mirror.pixel(x, y));
        }
    }
    let mut frames = Vec::new();
    let mut hs = Vec::new();
    for i in 0..20 {
        let tx = 8.0 * i as f64;
        let hm: Mat3 = [[1.0, 0.0, tx], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        let warp: Mat3 = [[1.0, 0.0, -tx], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        frames.push(warp_perspective(&canvas, &warp, W, H, false));
        hs.push(hm);
    }
    let video = tmp.path().join("mirror.mp4");
    write_video(&video, &frames);
    let res = track_camera(&video, 0, 1, W, H, W, None, None).expect("track");
    assert!(res.coverage >= 0.8, "coverage={}", res.coverage);
    for i in [5usize, 10, 15, 19] {
        let hm = res
            .homographies
            .get(&(i as i64))
            .unwrap_or_else(|| panic!("frame {i} lost"));
        let got = apply_h(hm, W as f64 / 2.0, H as f64 / 2.0);
        let want_x = W as f64 / 2.0 - 8.0 * i as f64;
        assert!(
            (got.0 - want_x).abs() < 12.0,
            "frame {i}: {got:?} vs x={want_x}"
        );
    }
}
