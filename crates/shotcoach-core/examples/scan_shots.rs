use anyhow::{ensure, Context, Result};
use shotcoach_core::detect::BallNetDetector;
use shotcoach_core::img::Frame;
use shotcoach_core::video::{probe, VideoSampler};
use std::collections::VecDeque;
use std::io::{BufWriter, Write};
use std::path::Path;
use std::time::Instant;

fn score_crop(frame: &Frame, out: &mut impl Write) -> Result<()> {
    for y in 468..492 {
        let mut row = [0; 160];
        for (x, pixel) in row.iter_mut().enumerate() {
            let [r, g, b] = frame.pixel(400 + x, y).map(u16::from);
            *pixel = ((54 * r + 183 * g + 19 * b) >> 8) as u8;
        }
        out.write_all(&row)?;
    }
    Ok(())
}

fn board_crop(frame: &Frame, out: &mut impl Write) -> Result<()> {
    for y in (0..288).step_by(6) {
        let mut row = [0; 160];
        for (x, pixel) in row.iter_mut().enumerate() {
            let mut sum = 0u32;
            for dy in y..y + 6 {
                for dx in x * 6..x * 6 + 6 {
                    let [r, g, b] = frame.pixel(dx, dy).map(u32::from);
                    sum += 54 * r + 183 * g + 19 * b;
                }
            }
            *pixel = (sum / (36 * 256)) as u8;
        }
        out.write_all(&row)?;
    }
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    ensure!(
        args.len() == 3,
        "usage: scan_shots <video> <new-output-dir> <ballnet-model>"
    );
    let start = Instant::now();
    let video = Path::new(&args[0]);
    let output = Path::new(&args[1]);
    let info = probe(video)?;
    ensure!(
        info.width * 9 == info.height * 16 && info.fps > 0.0 && info.duration > 0.0,
        "expected 16:9 Program Feed with known duration and frame rate"
    );
    let mut model = BallNetDetector::new(Path::new(&args[2]), 0.25, 960)?;
    let stride = (info.fps * 0.12).round().max(1.0) as i64;
    let mut frames = VideoSampler::open(video, stride, 960, 540, false)?;
    std::fs::create_dir(output).context("use a new output directory")?;
    let mut crops = BufWriter::new(std::fs::File::create(output.join("scores.gray"))?);
    let mut boards = BufWriter::new(std::fs::File::create(output.join("boards.gray"))?);
    let mut next_board = 0.125;
    let mut points = Vec::new();
    let mut pending = VecDeque::new();
    let mut dense_until = -1;
    let mut samples = 0;
    let mut calls = 0;
    let mut next_score = 0.25;
    let mut last_time = 0.0;
    while let Some((idx, frame)) = frames.next_frame() {
        let t = idx as f64 / info.fps;
        last_time = t;
        if t + 0.5 * stride as f64 / info.fps >= next_board {
            board_crop(&frame, &mut boards)?;
            next_board += 0.25;
        }
        if t >= next_score {
            score_crop(&frame, &mut crops)?;
            next_score += 0.5;
        }
        let coarse = samples % 4 == 0;
        samples += 1;
        let mut detect = |time: f64, frame: &Frame| {
            calls += 1;
            let det = model.detect(frame, None);
            if let Some(&(x, y, ..)) = det.balls.first() {
                points.push((time, x * 4.0 / 3.0, y * 4.0 / 3.0));
                return y < 172.5;
            }
            false
        };
        if coarse || idx <= dense_until {
            if detect(t, &frame) && coarse {
                // Backfill the ascent when a sparse sample catches the ball high.
                for (time, prior) in pending.drain(..) {
                    detect(time, &prior);
                }
                dense_until = idx + 6 * stride;
            }
        } else {
            pending.push_back((t, frame));
        }
        while pending
            .front()
            .is_some_and(|(time, _)| t - time >= 6.0 * stride as f64 / info.fps)
        {
            pending.pop_front();
        }
    }
    crops.flush()?;
    boards.flush()?;
    ensure!(
        (info.duration - last_time).abs() < 1.0,
        "incomplete video decode at {last_time}s"
    );
    ensure!(
        !points.is_empty(),
        "no ball observations; check model and video"
    );
    points.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    let mut file = BufWriter::new(std::fs::File::create(output.join("scan.json"))?);
    serde_json::to_writer(
        &mut file,
        &serde_json::json!({
            "durationS": info.duration, "points": points, "inferences": calls, "samples": samples
        }),
    )?;
    file.flush()?;
    println!(
        "elapsed={:.2}s inferences={calls}/{samples} observations={}",
        start.elapsed().as_secs_f64(),
        points.len()
    );
    Ok(())
}
