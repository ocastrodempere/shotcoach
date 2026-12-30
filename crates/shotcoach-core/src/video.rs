//! Video I/O through a local FFmpeg/FFprobe binary.
//!
//! Frames are exchanged as raw RGB24 over pipes; FFmpeg handles container and
//! codec work (H.264/HEVC/VP8/VP9 decode, H.264 MP4 and VP8 WebM encode).

use crate::img::Frame;
use anyhow::{anyhow, Context, Result};
use std::io::{BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Mutex, OnceLock};

#[derive(Clone, Debug)]
pub struct VideoInfo {
    pub width: usize,
    pub height: usize,
    pub fps: f64,
    pub frames: i64,
    pub duration: f64,
}

fn exe_name(base: &str) -> String {
    if cfg!(windows) {
        format!("{base}.exe")
    } else {
        base.to_string()
    }
}

fn works(bin: &Path) -> bool {
    Command::new(bin)
        .arg("-version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn find_bin(env_key: &str, base: &str) -> Option<PathBuf> {
    if let Ok(p) = std::env::var(env_key) {
        let p = PathBuf::from(p);
        if p.exists() {
            return Some(p);
        }
    }
    let name = exe_name(base);
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("tools").join(&name));
        candidates.push(cwd.join("data").join("bin").join(&name));
        candidates.push(cwd.join(&name));
    }
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    if let Some(root) = manifest.parent().and_then(|p| p.parent()) {
        candidates.push(root.join("tools").join(&name));
        candidates.push(root.join("data").join("bin").join(&name));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join(&name));
            if let Some(parent) = dir.parent() {
                candidates.push(parent.join(&name));
            }
        }
    }
    for c in candidates {
        if c.exists() && works(&c) {
            return Some(c);
        }
    }
    let in_path = PathBuf::from(&name);
    if works(&in_path) {
        return Some(in_path);
    }
    None
}

fn download_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

/// Download a static FFmpeg build into `data/bin` when no binary is available.
pub fn ensure_ffmpeg() -> Result<()> {
    if find_bin("SHOTCOACH_FFMPEG", "ffmpeg").is_some() {
        return Ok(());
    }
    // Several workers or tests may need FFmpeg at the same time; only one
    // process may download and unpack the archive.
    let _guard = download_lock().lock().unwrap_or_else(|e| e.into_inner());
    if find_bin("SHOTCOACH_FFMPEG", "ffmpeg").is_some() {
        return Ok(());
    }
    let dest = std::env::current_dir()?.join("data").join("bin");
    std::fs::create_dir_all(&dest)?;
    let url = ffmpeg_sidecar::download::ffmpeg_download_url()?;
    let archive = ffmpeg_sidecar::download::download_ffmpeg_package(url, &dest)
        .context("downloading ffmpeg")?;
    ffmpeg_sidecar::download::unpack_ffmpeg(&archive, &dest).context("unpacking ffmpeg")?;
    let _ = std::fs::remove_file(&archive);
    Ok(())
}

pub fn ffmpeg_bin() -> Result<PathBuf> {
    if let Some(p) = find_bin("SHOTCOACH_FFMPEG", "ffmpeg") {
        return Ok(p);
    }
    ensure_ffmpeg()?;
    find_bin("SHOTCOACH_FFMPEG", "ffmpeg").ok_or_else(|| anyhow!("ffmpeg not available"))
}

pub fn ffprobe_bin() -> Result<PathBuf> {
    if let Some(p) = find_bin("SHOTCOACH_FFPROBE", "ffprobe") {
        return Ok(p);
    }
    ensure_ffmpeg()?;
    find_bin("SHOTCOACH_FFPROBE", "ffprobe").ok_or_else(|| anyhow!("ffprobe not available"))
}

fn parse_rate(raw: &str) -> Option<f64> {
    if let Some((a, b)) = raw.split_once('/') {
        let a: f64 = a.parse().ok()?;
        let b: f64 = b.parse().ok()?;
        if b > 0.0 && a > 0.0 {
            return Some(a / b);
        }
        None
    } else {
        raw.parse::<f64>().ok().filter(|v| *v > 0.0)
    }
}

pub fn probe(path: &Path) -> Result<VideoInfo> {
    let bin = ffprobe_bin()?;
    let out = Command::new(&bin)
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height,r_frame_rate,avg_frame_rate,nb_frames,duration:format=duration",
            "-of",
            "json",
        ])
        .arg(path)
        .output()
        .with_context(|| format!("running ffprobe on {}", path.display()))?;
    if !out.status.success() {
        return Err(anyhow!("Cannot open video: {}", path.display()));
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let v: serde_json::Value = serde_json::from_str(&text).context("ffprobe json")?;
    let stream = v
        .get("streams")
        .and_then(|s| s.get(0))
        .ok_or_else(|| anyhow!("Cannot open video: {}", path.display()))?;
    let width = stream.get("width").and_then(|x| x.as_u64()).unwrap_or(0) as usize;
    let height = stream.get("height").and_then(|x| x.as_u64()).unwrap_or(0) as usize;
    if width == 0 || height == 0 {
        return Err(anyhow!("Cannot open video: {}", path.display()));
    }
    let fps = stream
        .get("r_frame_rate")
        .and_then(|x| x.as_str())
        .and_then(parse_rate)
        .or_else(|| {
            stream
                .get("avg_frame_rate")
                .and_then(|x| x.as_str())
                .and_then(parse_rate)
        })
        .unwrap_or(25.0);
    let duration = stream
        .get("duration")
        .and_then(|x| x.as_str())
        .and_then(|s| s.parse::<f64>().ok())
        .or_else(|| {
            v.get("format")
                .and_then(|f| f.get("duration"))
                .and_then(|x| x.as_str())
                .and_then(|s| s.parse::<f64>().ok())
        })
        .unwrap_or(0.0);
    let mut frames = stream
        .get("nb_frames")
        .and_then(|x| x.as_str())
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(0);
    if frames <= 0 && duration > 0.0 {
        frames = (duration * fps).round() as i64;
    }
    let duration = if duration > 0.0 {
        duration
    } else if frames > 0 {
        frames as f64 / fps
    } else {
        0.0
    };
    Ok(VideoInfo {
        width,
        height,
        fps,
        frames,
        duration,
    })
}

pub struct VideoReader {
    child: Child,
    stdout: BufReader<std::process::ChildStdout>,
    width: usize,
    height: usize,
    frame_bytes: usize,
}

impl VideoReader {
    pub fn open(path: &Path) -> Result<Self> {
        Self::open_with(path, None, None)
    }

    /// Open a frame range: `start_frame` is seeked accurately, `max_frames`
    /// limits how many frames are produced.
    pub fn open_range(path: &Path, start_frame: i64, end_frame: i64, fps: f64) -> Result<Self> {
        let start = start_frame.max(0);
        let count = (end_frame - start).max(0);
        let start_sec = if start > 0 {
            Some(start as f64 / fps.max(1e-6))
        } else {
            None
        };
        Self::open_with(path, start_sec, if count > 0 { Some(count) } else { None })
    }

    fn open_with(path: &Path, start_sec: Option<f64>, max_frames: Option<i64>) -> Result<Self> {
        let info = probe(path)?;
        let bin = ffmpeg_bin()?;
        let mut cmd = Command::new(&bin);
        cmd.arg("-v").arg("error");
        if let Some(sec) = start_sec {
            cmd.arg("-ss").arg(format!("{sec:.6}"));
        }
        cmd.arg("-i").arg(path);
        if let Some(n) = max_frames {
            cmd.arg("-frames:v").arg(n.to_string());
        }
        cmd.args(["-f", "rawvideo", "-pix_fmt", "rgb24", "-"]);
        cmd.stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = cmd
            .spawn()
            .with_context(|| format!("spawning ffmpeg for {}", path.display()))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| anyhow!("ffmpeg stdout unavailable"))?;
        Ok(VideoReader {
            child,
            stdout: BufReader::with_capacity(info.width * info.height * 3, stdout),
            width: info.width,
            height: info.height,
            frame_bytes: info.width * info.height * 3,
        })
    }

    pub fn width(&self) -> usize {
        self.width
    }

    pub fn height(&self) -> usize {
        self.height
    }

    pub fn next_frame(&mut self) -> Option<Frame> {
        let mut buf = vec![0u8; self.frame_bytes];
        let mut filled = 0usize;
        while filled < self.frame_bytes {
            match self.stdout.read(&mut buf[filled..]) {
                Ok(0) => return None,
                Ok(n) => filled += n,
                Err(_) => return None,
            }
        }
        Some(Frame::from_rgb(self.width, self.height, buf))
    }
}

impl Drop for VideoReader {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub struct VideoWriter {
    child: Child,
    stdin: Option<ChildStdin>,
    width: usize,
    height: usize,
}

impl VideoWriter {
    pub fn create(path: &Path, width: usize, height: usize, fps: f64) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let bin = ffmpeg_bin()?;
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("mp4")
            .to_ascii_lowercase();
        let mut cmd = Command::new(&bin);
        cmd.arg("-y").arg("-v").arg("error");
        cmd.args([
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "-s",
            &format!("{width}x{height}"),
            "-r",
            &format!("{fps:.6}"),
        ]);
        cmd.args(["-i", "-", "-an"]);
        let even = width % 2 == 0 && height % 2 == 0;
        if ext == "webm" {
            cmd.args([
                "-c:v",
                "libvpx",
                "-deadline",
                "realtime",
                "-cpu-used",
                "8",
                "-b:v",
                "1M",
                "-crf",
                "10",
                "-pix_fmt",
                "yuv420p",
                "-f",
                "webm",
            ]);
        } else {
            cmd.args(["-c:v", "libx264", "-preset", "ultrafast", "-crf", "23"]);
            cmd.args(["-pix_fmt", if even { "yuv420p" } else { "yuv444p" }]);
            cmd.args(["-movflags", "+faststart"]);
        }
        cmd.arg(path);
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let mut child = cmd
            .spawn()
            .with_context(|| format!("spawning ffmpeg writer for {}", path.display()))?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| anyhow!("ffmpeg stdin unavailable"))?;
        Ok(VideoWriter {
            child,
            stdin: Some(stdin),
            width,
            height,
        })
    }

    pub fn write_frame(&mut self, frame: &Frame) -> Result<()> {
        if frame.width != self.width || frame.height != self.height {
            return Err(anyhow!(
                "frame size {}x{} does not match writer {}x{}",
                frame.width,
                frame.height,
                self.width,
                self.height
            ));
        }
        let stdin = self
            .stdin
            .as_mut()
            .ok_or_else(|| anyhow!("writer already finished"))?;
        stdin.write_all(&frame.data)?;
        Ok(())
    }

    pub fn finish(mut self) -> Result<()> {
        drop(self.stdin.take());
        let status = self.child.wait()?;
        if !status.success() {
            return Err(anyhow!("ffmpeg writer exited with {status}"));
        }
        Ok(())
    }
}

impl Drop for VideoWriter {
    fn drop(&mut self) {
        drop(self.stdin.take());
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Decodes only every `stride`-th frame, scaled to `width`x`height` by FFmpeg,
/// yielding `(original_frame_index, frame)` pairs. Skips the raw transfer and
/// Rust-side resize of the frames that are not analysed.
pub struct VideoSampler {
    child: Child,
    stdout: BufReader<std::process::ChildStdout>,
    width: usize,
    height: usize,
    stride: i64,
    next_index: i64,
    eof: bool,
}

impl VideoSampler {
    pub fn open(
        path: &Path,
        stride: i64,
        width: usize,
        height: usize,
        hwaccel: bool,
    ) -> Result<Self> {
        let bin = ffmpeg_bin()?;
        let stride = stride.max(1);
        let mut cmd = Command::new(&bin);
        cmd.arg("-v").arg("error");
        if hwaccel {
            cmd.args(["-hwaccel", "cuda"]);
        }
        cmd.arg("-i").arg(path);
        let vf = if stride > 1 {
            format!("select='not(mod(n\\,{stride}))',scale={width}:{height}:flags=bilinear")
        } else {
            format!("scale={width}:{height}:flags=bilinear")
        };
        cmd.args([
            "-vf",
            &vf,
            "-fps_mode",
            "passthrough",
            "-an",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "-",
        ]);
        cmd.stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = cmd
            .spawn()
            .with_context(|| format!("spawning ffmpeg sampler for {}", path.display()))?;
        let stdout = BufReader::with_capacity(
            1 << 20,
            child
                .stdout
                .take()
                .ok_or_else(|| anyhow!("ffmpeg stdout unavailable"))?,
        );
        Ok(VideoSampler {
            child,
            stdout,
            width,
            height,
            stride,
            next_index: 0,
            eof: false,
        })
    }

    pub fn next_frame(&mut self) -> Option<(i64, Frame)> {
        if self.eof {
            return None;
        }
        let need = self.width * self.height * 3;
        let mut buf = vec![0u8; need];
        match self.stdout.read_exact(&mut buf) {
            Ok(()) => {
                let idx = self.next_index;
                self.next_index += self.stride;
                Some((idx, Frame::from_rgb(self.width, self.height, buf)))
            }
            Err(_) => {
                self.eof = true;
                None
            }
        }
    }
}

impl Drop for VideoSampler {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Re-encode `src` scaled to `width`x`height` with FFmpeg (fast working copy).
pub fn transcode_scale(
    src: &Path,
    dst: &Path,
    width: usize,
    height: usize,
    hwaccel: bool,
) -> Result<()> {
    let bin = ffmpeg_bin()?;
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut cmd = Command::new(&bin);
    cmd.arg("-y").arg("-v").arg("error");
    if hwaccel {
        cmd.args(["-hwaccel", "cuda"]);
    }
    cmd.arg("-i").arg(src);
    cmd.args([
        "-vf",
        &format!("scale={width}:{height}:flags=area"),
        "-an",
        "-c:v",
        "libx264",
        "-preset",
        "ultrafast",
        "-crf",
        "20",
        "-pix_fmt",
        "yuv420p",
        "-movflags",
        "+faststart",
    ]);
    cmd.arg(dst);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let status = cmd
        .status()
        .with_context(|| format!("ffmpeg transcode {}", src.display()))?;
    if !status.success() {
        return Err(anyhow!("ffmpeg transcode failed for {}", src.display()));
    }
    Ok(())
}

/// Whether FFmpeg on this machine exposes the CUDA hardware decoder.
pub fn has_cuda() -> bool {
    static CUDA: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *CUDA.get_or_init(|| {
        let Ok(bin) = ffmpeg_bin() else { return false };
        let Ok(out) = Command::new(&bin)
            .args(["-hide_banner", "-hwaccels"])
            .output()
        else {
            return false;
        };
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .any(|l| l.trim() == "cuda")
    })
}

/// Read a single frame at `frame_idx` using an accurate seek.
pub fn read_frame_at(path: &Path, frame_idx: i64, fps: f64) -> Result<Option<Frame>> {
    let info = probe(path)?;
    let bin = ffmpeg_bin()?;
    let sec = frame_idx.max(0) as f64 / fps.max(1e-6);
    let mut cmd = Command::new(&bin);
    cmd.arg("-v").arg("error");
    if frame_idx > 0 {
        cmd.arg("-ss").arg(format!("{sec:.6}"));
    }
    cmd.arg("-i").arg(path);
    cmd.args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"]);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let out = cmd
        .output()
        .with_context(|| format!("ffmpeg frame extraction for {}", path.display()))?;
    let need = info.width * info.height * 3;
    if out.stdout.len() < need {
        return Ok(None);
    }
    Ok(Some(Frame::from_rgb(
        info.width,
        info.height,
        out.stdout[..need].to_vec(),
    )))
}
