//! Video IO through the ffmpeg/ffprobe binaries (no OpenCV dependency).

use std::io::{BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, ChildStdout, Command, Stdio};

#[derive(Clone, Debug)]
pub struct VideoInfo {
    pub width: i64,
    pub height: i64,
    pub fps: f64,
    pub frames: i64,
    pub duration: f64,
}

fn parse_rate(s: &str) -> Option<f64> {
    let mut it = s.split('/');
    let a: f64 = it.next()?.trim().parse().ok()?;
    let b: f64 = it.next().and_then(|v| v.trim().parse().ok()).unwrap_or(1.0);
    if b != 0.0 && a > 0.0 { Some(a / b) } else { None }
}

pub fn probe(path: &Path) -> anyhow::Result<VideoInfo> {
    let out = Command::new("ffprobe")
        .args([
            "-v", "error",
            "-select_streams", "v:0",
            "-show_entries", "stream=width,height,avg_frame_rate,r_frame_rate,nb_frames,duration:format=duration",
            "-of", "json",
        ])
        .arg(path)
        .output()?;
    if !out.status.success() {
        anyhow::bail!("Cannot open video: {}", path.display());
    }
    let v: serde_json::Value = serde_json::from_slice(&out.stdout)?;
    let st = &v["streams"][0];
    let width = st["width"].as_i64().unwrap_or(0);
    let height = st["height"].as_i64().unwrap_or(0);
    if width <= 0 || height <= 0 {
        anyhow::bail!("Cannot open video: {}", path.display());
    }
    let fps = parse_rate(st["r_frame_rate"].as_str().unwrap_or(""))
        .or_else(|| parse_rate(st["avg_frame_rate"].as_str().unwrap_or("")))
        .unwrap_or(25.0);
    let frames = st["nb_frames"].as_str().and_then(|s| s.parse::<i64>().ok()).unwrap_or(0);
    let dur_stream = st["duration"].as_str().and_then(|s| s.parse::<f64>().ok());
    let dur_format = v["format"]["duration"].as_str().and_then(|s| s.parse::<f64>().ok());
    let mut duration = dur_stream.or(dur_format).unwrap_or(0.0);
    if duration <= 0.0 && frames > 0 {
        duration = frames as f64 / fps;
    }
    let frames = if frames > 0 { frames } else { (duration * fps).round() as i64 };
    Ok(VideoInfo { width, height, fps, frames, duration })
}

/// Decodes sampled frames (0, stride, 2·stride…) at `out_w × out_h` as BGR24.
pub struct FrameStream {
    child: Child,
    stdout: BufReader<ChildStdout>,
    pub width: usize,
    pub height: usize,
    stride: i64,
    next_idx: i64,
    pub eof: bool,
}

impl FrameStream {
    pub fn open(path: &Path, stride: i64, out_w: usize, out_h: usize) -> anyhow::Result<Self> {
        let stride = stride.max(1);
        let vf = format!("select='not(mod(n\\,{stride}))',scale={out_w}:{out_h}:flags=fast_bilinear");
        let mut child = Command::new("ffmpeg")
            .args(["-v", "error", "-nostdin", "-i"])
            .arg(path)
            .args(["-vf", &vf, "-fps_mode", "passthrough", "-f", "rawvideo", "-pix_fmt", "bgr24", "pipe:1"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .stdin(Stdio::null())
            .spawn()?;
        let stdout = child.stdout.take().ok_or_else(|| anyhow::anyhow!("ffmpeg stdout not piped"))?;
        Ok(FrameStream {
            child,
            stdout: BufReader::with_capacity(1 << 20, stdout),
            width: out_w,
            height: out_h,
            stride,
            next_idx: 0,
            eof: false,
        })
    }

    /// Next sampled frame: (frame index, BGR24 buffer).
    pub fn next_frame(&mut self) -> Option<(i64, Vec<u8>)> {
        if self.eof {
            return None;
        }
        let n = self.width * self.height * 3;
        let mut buf = vec![0u8; n];
        let mut filled = 0usize;
        while filled < n {
            match self.stdout.read(&mut buf[filled..]) {
                Ok(0) => {
                    self.eof = true;
                    self.finish();
                    if filled == 0 {
                        return None;
                    }
                    // Partial trailing frame: ignore.
                    return None;
                }
                Ok(k) => filled += k,
                Err(_) => {
                    self.eof = true;
                    self.finish();
                    return None;
                }
            }
        }
        let idx = self.next_idx;
        self.next_idx += self.stride;
        Some((idx, buf))
    }

    fn finish(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for FrameStream {
    fn drop(&mut self) {
        self.finish();
    }
}

/// One JPEG frame at `t_sec`, downscaled so its width is at most `max_width`.
pub fn extract_frame_jpeg(path: &Path, t_sec: f64, max_width: u32) -> anyhow::Result<Vec<u8>> {
    let info = probe(path)?;
    let mut cmd = Command::new("ffmpeg");
    cmd.args(["-v", "error", "-nostdin"]);
    cmd.args(["-ss", &format!("{t_sec:.3}"), "-i"]).arg(path);
    cmd.args(["-frames:v", "1"]);
    if info.width > max_width as i64 {
        cmd.args(["-vf", &format!("scale={max_width}:-2")]);
    }
    cmd.args(["-f", "image2", "-c:v", "mjpeg", "-q:v", "3", "pipe:1"]);
    let out = cmd.stderr(Stdio::null()).output()?;
    if !out.status.success() || out.stdout.is_empty() {
        anyhow::bail!("No se pudo leer un fotograma del vídeo");
    }
    Ok(out.stdout)
}

/// Encode a WebM (VP8) clip from the source video.
pub fn cut_clip(src: &Path, dest: &Path, start_s: f64, dur_s: f64, max_width: u32) -> anyhow::Result<()> {
    let info = probe(src)?;
    let out_w = (info.width.min(max_width as i64)).max(2);
    let out_h = ((info.height as f64 * out_w as f64 / info.width as f64).round() as i64).max(2);
    let out_w = out_w - out_w % 2;
    let out_h = out_h - out_h % 2;
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = dest.with_file_name(format!(
        "{}.{}.tmp.webm",
        dest.file_stem().and_then(|s| s.to_str()).unwrap_or("clip"),
        &uuid::Uuid::new_v4().simple().to_string()[..8]
    ));
    let vf = format!("scale={out_w}:{out_h}:flags=fast_bilinear");
    let status = Command::new("ffmpeg")
        .args(["-v", "error", "-nostdin", "-y"])
        .args(["-ss", &format!("{start_s:.3}"), "-t", &format!("{dur_s:.3}"), "-i"])
        .arg(src)
        .args(["-vf", &vf, "-c:v", "libvpx", "-deadline", "realtime", "-cpu-used", "5", "-b:v", "1200k", "-an", "-f", "webm"])
        .arg(&tmp)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()?;
    if !status.status.success() || !tmp.exists() || std::fs::metadata(&tmp).map(|m| m.len()).unwrap_or(0) == 0 {
        let _ = std::fs::remove_file(&tmp);
        anyhow::bail!(
            "No se pudo crear el clip WebM (VP8): {}",
            String::from_utf8_lossy(&status.stderr)
        );
    }
    std::fs::rename(&tmp, dest)?;
    Ok(())
}

/// Encode raw BGR24 frames into an MP4/MOV clip (used by tests and tooling).
pub fn write_bgr_video(path: &Path, fps: f64, width: usize, height: usize, frames: &[Vec<u8>]) -> anyhow::Result<()> {
    let mut child = Command::new("ffmpeg")
        .args(["-v", "error", "-nostdin", "-y", "-f", "rawvideo", "-pix_fmt", "bgr24", "-s", &format!("{width}x{height}"), "-r", &format!("{fps}"), "-i", "pipe:0", "-c:v", "libx264", "-pix_fmt", "yuv420p", "-preset", "fast", "-crf", "10"])
        .arg(path)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    {
        let stdin = child.stdin.as_mut().unwrap();
        for f in frames {
            stdin.write_all(f)?;
        }
    }
    let st = child.wait()?;
    if !st.success() {
        anyhow::bail!("ffmpeg failed to encode test video");
    }
    Ok(())
}
