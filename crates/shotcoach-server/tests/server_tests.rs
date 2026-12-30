use reqwest::blocking::multipart::{Form, Part};
use reqwest::blocking::Client;
use serde_json::{json, Value};
use shotcoach_core::img::{decode_image, Frame};
use shotcoach_core::synthetic::{make_match_clip, Truth};
use shotcoach_core::video::{probe, VideoReader, VideoWriter};
use shotcoach_server::{app, set_match_status, AppState};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

fn spawn_server(state: AppState) -> String {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async move {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            tx.send(format!("http://{addr}")).unwrap();
            axum::serve(listener, app(state)).await.unwrap();
        });
    });
    rx.recv().unwrap()
}

fn client() -> Client {
    Client::builder()
        .timeout(Duration::from_secs(300))
        .build()
        .unwrap()
}

fn wait_status(base: &str, job_id: &str, timeout_s: u64) -> Value {
    let c = client();
    let start = Instant::now();
    loop {
        let body: Value = c
            .get(format!("{base}/api/match/jobs/{job_id}"))
            .send()
            .unwrap()
            .json()
            .unwrap();
        let st = body["status"].as_str().unwrap_or("");
        if st == "done" || st == "error" {
            return body;
        }
        if start.elapsed() > Duration::from_secs(timeout_s) {
            panic!("timeout waiting for job {job_id}: {body}");
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn upload_match(
    base: &str,
    clip: &Path,
    filename: &str,
    config: &Value,
) -> reqwest::blocking::Response {
    let form = Form::new()
        .part(
            "file",
            Part::file(clip)
                .unwrap()
                .file_name(filename.to_string())
                .mime_str("video/mp4")
                .unwrap(),
        )
        .text("config", config.to_string());
    client()
        .post(format!("{base}/api/match/upload"))
        .multipart(form)
        .send()
        .unwrap()
}

fn upload_match_bytes(
    base: &str,
    payload: Vec<u8>,
    filename: &str,
    media: &str,
    config: &Value,
) -> reqwest::blocking::Response {
    let form = Form::new()
        .part(
            "file",
            Part::bytes(payload)
                .file_name(filename.to_string())
                .mime_str(media)
                .unwrap(),
        )
        .text("config", config.to_string());
    client()
        .post(format!("{base}/api/match/upload"))
        .multipart(form)
        .send()
        .unwrap()
}

fn match_config(truth: &Truth) -> Value {
    json!({
        "rim": truth.rim,
        "paint": truth.paint,
        "detector": "hsv",
        "teams": {"home": {"name": "CB Prat", "short": "PRA"}, "away": {"name": "CB L'Hospitalet", "short": "HOS"}},
    })
}

// ── Match server ────────────────────────────────────────────────────────────

struct ClipFixture {
    _tmp: tempfile::TempDir,
    clip: PathBuf,
    truth: Truth,
}

static CLIP: OnceLock<ClipFixture> = OnceLock::new();

fn clip_fixture() -> &'static ClipFixture {
    CLIP.get_or_init(|| {
        let tmp = tempfile::tempdir().unwrap();
        let clip = tmp.path().join("synthetic-match.mp4");
        let truth = make_match_clip(&clip);
        ClipFixture {
            _tmp: tmp,
            clip,
            truth,
        }
    })
}

#[test]
fn match_upload_analyses_and_serves_dataset() {
    let fx = clip_fixture();
    let tmp = tempfile::tempdir().unwrap();
    let state = AppState::new(tmp.path().join("data"), tmp.path().join("dist"));
    let base = spawn_server(state);
    let config = match_config(&fx.truth);
    let resp = upload_match(&base, &fx.clip, "synthetic-match.mp4", &config);
    assert_eq!(resp.status(), 200);
    let payload: Value = resp.json().unwrap();
    let job_id = payload["id"].as_str().unwrap().to_string();

    let body = wait_status(&base, &job_id, 180);
    assert_eq!(body["status"], "done", "{body}");
    assert_eq!(body["progress"], 100.0);
    assert_eq!(body["stage"], "write");

    let result = client()
        .get(format!("{base}/api/match/jobs/{job_id}/match.json"))
        .send()
        .unwrap();
    assert_eq!(result.status(), 200);
    let dataset: Value = result.json().unwrap();
    assert_eq!(dataset["schema"], "shotcoach.match.v1");
    assert_eq!(dataset["events"].as_array().unwrap().len(), 8);
    assert_eq!(dataset["meta"]["made"], 4);
    assert_eq!(dataset["meta"]["miss"], 4);
    assert_eq!(
        dataset["match"]["finalScore"],
        json!({"home": 10, "away": 0})
    );
    assert_eq!(dataset["match"]["teams"]["home"]["name"], "CB Prat");

    let video = client()
        .get(format!("{base}/api/match/jobs/{job_id}/video"))
        .send()
        .unwrap();
    assert_eq!(video.status(), 200);
    assert!(video.bytes().unwrap().len() > 1000);
}

#[test]
fn match_upload_requires_calibration() {
    let fx = clip_fixture();
    let tmp = tempfile::tempdir().unwrap();
    let state = AppState::new(tmp.path().join("data"), tmp.path().join("dist"));
    let base = spawn_server(state);
    let resp = upload_match(&base, &fx.clip, "clip.mp4", &json!({"detector": "hsv"}));
    assert_eq!(resp.status(), 400);
    let body: Value = resp.json().unwrap();
    assert!(body["error"]
        .as_str()
        .unwrap()
        .to_lowercase()
        .contains("calibración"));
}

#[test]
fn match_upload_rejects_non_video() {
    let fx = clip_fixture();
    let tmp = tempfile::tempdir().unwrap();
    let state = AppState::new(tmp.path().join("data"), tmp.path().join("dist"));
    let base = spawn_server(state);
    let config = match_config(&fx.truth);
    let form = Form::new()
        .part(
            "file",
            Part::bytes(b"hello".to_vec())
                .file_name("notes.txt")
                .mime_str("text/plain")
                .unwrap(),
        )
        .text("config", config.to_string());
    let resp = client()
        .post(format!("{base}/api/match/upload"))
        .multipart(form)
        .send()
        .unwrap();
    assert_eq!(resp.status(), 400);
}

#[test]
fn match_unknown_job_and_page() {
    let tmp = tempfile::tempdir().unwrap();
    let state = AppState::new(tmp.path().join("data"), tmp.path().join("dist"));
    let base = spawn_server(state);
    let c = client();
    assert_eq!(
        c.get(format!("{base}/api/match/jobs/nope"))
            .send()
            .unwrap()
            .status(),
        404
    );
    assert_eq!(
        c.get(format!("{base}/api/match/jobs/nope/match.json"))
            .send()
            .unwrap()
            .status(),
        404
    );
    let page = c.get(format!("{base}/match")).send().unwrap();
    assert_eq!(page.status(), 200);
    assert!(page.text().unwrap().contains("ShotCoach"));
}

#[test]
fn match_frame_extracts_jpeg() {
    let fx = clip_fixture();
    let tmp = tempfile::tempdir().unwrap();
    let state = AppState::new(tmp.path().join("data"), tmp.path().join("dist"));
    let base = spawn_server(state);
    let c = client();
    let form = Form::new().part(
        "file",
        Part::file(&fx.clip)
            .unwrap()
            .file_name("clip.mp4")
            .mime_str("video/mp4")
            .unwrap(),
    );
    let resp = c
        .post(format!("{base}/api/match/frame"))
        .multipart(form)
        .send()
        .unwrap();
    assert_eq!(resp.status(), 200);
    assert_eq!(resp.headers()["content-type"], "image/jpeg");
    let bytes = resp.bytes().unwrap();
    assert_eq!(&bytes[..2], &[0xff, 0xd8]);
    assert!(bytes.len() > 2000);

    let bad = Form::new().part(
        "file",
        Part::bytes(b"hello".to_vec())
            .file_name("notes.txt")
            .mime_str("text/plain")
            .unwrap(),
    );
    let bad_resp = c
        .post(format!("{base}/api/match/frame"))
        .multipart(bad)
        .send()
        .unwrap();
    assert_eq!(bad_resp.status(), 400);
}

// ── Match clips + export ────────────────────────────────────────────────────

struct JobFixture {
    _tmp: tempfile::TempDir,
    state: AppState,
    base: String,
    job_id: String,
    clip: PathBuf,
    config: Value,
}

static JOB: OnceLock<JobFixture> = OnceLock::new();

fn job_fixture() -> &'static JobFixture {
    JOB.get_or_init(|| {
        let tmp = tempfile::tempdir().unwrap();
        let clip = tmp.path().join("synthetic-match.mp4");
        let truth = make_match_clip(&clip);
        let config = json!({
            "rim": truth.rim,
            "paint": truth.paint,
            "detector": "hsv",
            "teams": {"home": {"name": "CB Prat", "short": "PRA"}, "away": {"name": "CB L'Hospitalet", "short": "HOS"}},
            "players": {"home": [{"number": 7, "name": "Jugador Prueba"}]},
        });
        let state = AppState::new(tmp.path().join("data"), tmp.path().join("dist"));
        let base = spawn_server(state.clone());
        let resp = upload_match(&base, &clip, "synthetic-match.mp4", &config);
        assert_eq!(resp.status(), 200);
        let payload: Value = resp.json().unwrap();
        let job_id = payload["id"].as_str().unwrap().to_string();
        let status = wait_status(&base, &job_id, 180);
        assert_eq!(status["status"], "done", "{status}");
        JobFixture { _tmp: tmp, state, base, job_id, clip, config }
    })
}

const CSV_HEADER: [&str; 16] = [
    "id",
    "t",
    "cuarto",
    "reloj",
    "equipo",
    "jugador",
    "resultado",
    "puntos",
    "tipo",
    "zona",
    "distancia_m",
    "xfg",
    "apex_m",
    "angulo_entrada",
    "tiempo_vuelo",
    "tipo_jugada",
];

#[test]
fn upload_streams_chunks_and_preserves_extension() {
    let job = job_fixture();
    let tmp = tempfile::tempdir().unwrap();
    let tiny = tmp.path().join("tiny.mp4");
    let mut writer = VideoWriter::create(&tiny, 64, 64, 25.0).unwrap();
    for i in 0..3 {
        let mut frame = Frame::new(64, 64, [0, 0, 0]);
        for p in frame.data.chunks_mut(3) {
            p[0] = 50;
            p[1] = 60 + i as u8;
            p[2] = 70;
        }
        writer.write_frame(&frame).unwrap();
    }
    writer.finish().unwrap();
    let payload = std::fs::read(&tiny).unwrap();
    let c = client();
    for (filename, media) in [
        ("clip.webm", "video/webm"),
        ("clip.mov", "video/quicktime"),
        ("clip.m4v", "video/mp4"),
    ] {
        let resp = upload_match_bytes(&job.base, payload.clone(), filename, media, &job.config);
        assert_eq!(resp.status(), 200);
        let body: Value = resp.json().unwrap();
        let job_id = body["id"].as_str().unwrap().to_string();
        let ext = filename.rsplit('.').next().unwrap();
        let stored = job
            ._tmp
            .path()
            .join("data")
            .join("match")
            .join("uploads")
            .join(format!("{job_id}.{ext}"));
        assert!(stored.exists());
        assert_eq!(std::fs::read(&stored).unwrap(), payload);
        let video = c
            .get(format!("{}/api/match/jobs/{job_id}/video", job.base))
            .send()
            .unwrap();
        assert_eq!(video.status(), 200);
        assert_eq!(video.headers()["content-type"], media);
        assert_eq!(video.bytes().unwrap().to_vec(), payload);
        let status = wait_status(&job.base, &job_id, 120);
        assert_eq!(status["status"], "done", "{status}");
        assert_eq!(status["shots"], 0);
        assert_eq!(status["partial"], false);
    }
}

fn read_zip(bytes: &[u8]) -> std::collections::HashMap<String, Vec<u8>> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut out = std::collections::HashMap::new();
    for i in 0..archive.len() {
        let mut file = archive.by_index(i).unwrap();
        let name = file.name().to_string();
        let mut buf = Vec::new();
        file.read_to_end(&mut buf).unwrap();
        out.insert(name, buf);
    }
    out
}

#[test]
fn clips_and_export_zip() {
    let job = job_fixture();
    let c = client();
    let resp = c
        .post(format!("{}/api/match/jobs/{}/clips", job.base, job.job_id))
        .json(&json!({"ids": ["s-001", "s-002"]}))
        .send()
        .unwrap();
    assert_eq!(resp.status(), 200);
    let body: Value = resp.json().unwrap();
    let clips = body["clips"].as_array().unwrap();
    assert_eq!(clips.len(), 2);
    assert_eq!(clips[0]["id"], "s-001");
    assert_eq!(clips[1]["id"], "s-002");
    for clip in clips {
        let id = clip["id"].as_str().unwrap();
        assert_eq!(
            clip["url"].as_str().unwrap(),
            format!("/api/match/jobs/{}/clips/{id}.webm", job.job_id)
        );
        let start = clip["start"].as_f64().unwrap();
        let end = clip["end"].as_f64().unwrap();
        assert!(0.0 <= start && start < end && end <= 27.0);
        let dur = clip["durationS"].as_f64().unwrap();
        assert!((dur - (end - start)).abs() < 0.01);
    }
    assert_eq!(clips[0]["start"].as_f64().unwrap(), 0.0);
    assert!((clips[0]["end"].as_f64().unwrap() - 3.58).abs() < 0.01);

    let clip_url = clips[0]["url"].as_str().unwrap();
    let clip_resp = c.get(format!("{}{clip_url}", job.base)).send().unwrap();
    assert_eq!(clip_resp.status(), 200);
    assert_eq!(clip_resp.headers()["content-type"], "video/webm");
    let clip_bytes = clip_resp.bytes().unwrap();
    assert!(clip_bytes.len() > 1000);
    assert_eq!(&clip_bytes[..4], &[0x1a, 0x45, 0xdf, 0xa3]);

    let clip_path = job
        ._tmp
        .path()
        .join("data")
        .join("match")
        .join("results")
        .join(&job.job_id)
        .join("clips")
        .join("s-001.webm");
    let info = probe(&clip_path).unwrap();
    assert!(info.frames > 0);
    assert!((info.fps - 25.0).abs() < 0.01, "fps={}", info.fps);
    assert!(info.width <= 960 && info.height <= 540);
    let mut reader = VideoReader::open(&clip_path).unwrap();
    let mut decoded = 0i64;
    while reader.next_frame().is_some() {
        decoded += 1;
    }
    assert_eq!(decoded, info.frames);
    let dur = clips[0]["durationS"].as_f64().unwrap();
    assert!(
        (info.frames as f64 / info.fps - dur).abs() < 0.2,
        "frames={} fps={} dur={dur}",
        info.frames,
        info.fps
    );

    let again = c
        .post(format!("{}/api/match/jobs/{}/clips", job.base, job.job_id))
        .json(&json!({"ids": ["s-001"]}))
        .send()
        .unwrap();
    assert_eq!(again.status(), 200);
    let again_body: Value = again.json().unwrap();
    assert_eq!(again_body["clips"][0]["url"], clips[0]["url"]);

    let export = c
        .get(format!(
            "{}/api/match/jobs/{}/export.zip?ids=s-001,s-002",
            job.base, job.job_id
        ))
        .send()
        .unwrap();
    assert_eq!(export.status(), 200);
    assert_eq!(export.headers()["content-type"], "application/zip");
    assert_eq!(
        export.headers()["content-disposition"].to_str().unwrap(),
        format!(
            "attachment; filename=\"partido-{}-acciones.zip\"",
            job.job_id
        )
    );
    let zip_bytes = export.bytes().unwrap();
    let files = read_zip(&zip_bytes);
    for name in [
        "acciones.csv",
        "acciones.json",
        "partido.json",
        "clips/s-001.webm",
        "clips/s-002.webm",
    ] {
        assert!(files.contains_key(name), "missing {name}");
    }
    assert!(!files.contains_key("clips/s-003.webm"));
    let csv_text = String::from_utf8(files["acciones.csv"].clone()).unwrap();
    let rows: Vec<Vec<String>> = csv_text
        .lines()
        .map(|l| l.split(',').map(|s| s.to_string()).collect::<Vec<_>>())
        .collect();
    assert_eq!(
        rows[0],
        CSV_HEADER.iter().map(|s| s.to_string()).collect::<Vec<_>>()
    );
    assert_eq!(rows[1][0], "s-001");
    assert_eq!(rows[2][0], "s-002");
    assert_eq!(rows[1][6], "anotado");
    assert_eq!(rows[1][7], "3");
    assert_eq!(rows[2][6], "fallado");
    let acciones: Value = serde_json::from_slice(&files["acciones.json"]).unwrap();
    let keys: std::collections::HashSet<&str> = acciones
        .as_object()
        .unwrap()
        .keys()
        .map(|s| s.as_str())
        .collect();
    assert_eq!(keys, ["match", "meta", "events"].into_iter().collect());
    let ev_ids: Vec<&str> = acciones["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["id"].as_str().unwrap())
        .collect();
    assert_eq!(ev_ids, vec!["s-001", "s-002"]);
    assert_eq!(
        acciones["match"]["finalScore"],
        json!({"home": 10, "away": 0})
    );
    let partido: Value = serde_json::from_slice(&files["partido.json"]).unwrap();
    assert_eq!(partido["events"].as_array().unwrap().len(), 8);
    assert_eq!(partido["meta"]["partial"], false);
    assert_eq!(files["clips/s-001.webm"], clip_bytes.to_vec());
}

#[test]
fn export_zip_without_ids_includes_all_actions() {
    let job = job_fixture();
    let c = client();
    let export = c
        .get(format!(
            "{}/api/match/jobs/{}/export.zip",
            job.base, job.job_id
        ))
        .send()
        .unwrap();
    assert_eq!(export.status(), 200);
    let files = read_zip(&export.bytes().unwrap());
    let acciones: Value = serde_json::from_slice(&files["acciones.json"]).unwrap();
    let ids: Vec<&str> = acciones["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["id"].as_str().unwrap())
        .collect();
    assert_eq!(
        ids,
        (1..=8).map(|i| format!("s-{i:03}")).collect::<Vec<_>>()
    );
    for i in 1..=8 {
        assert!(files.contains_key(&format!("clips/s-{i:03}.webm")));
    }
    let csv_text = String::from_utf8(files["acciones.csv"].clone()).unwrap();
    assert_eq!(csv_text.lines().count(), 9);
}

#[test]
fn clips_and_export_validation() {
    let job = job_fixture();
    let c = client();
    let clips_url = format!("{}/api/match/jobs/{}/clips", job.base, job.job_id);
    assert_eq!(
        c.post(&clips_url)
            .json(&json!({"ids": ["s-999"]}))
            .send()
            .unwrap()
            .status(),
        404
    );
    let too_many: Vec<String> = (1..=61).map(|i| format!("s-{i:03}")).collect();
    assert_eq!(
        c.post(&clips_url)
            .json(&json!({"ids": too_many}))
            .send()
            .unwrap()
            .status(),
        400
    );
    assert_eq!(
        c.post(&clips_url)
            .json(&json!({"ids": "s-001"}))
            .send()
            .unwrap()
            .status(),
        400
    );
    assert_eq!(
        c.post(&clips_url)
            .header("content-type", "application/json")
            .body("not json")
            .send()
            .unwrap()
            .status(),
        400
    );
    assert_eq!(
        c.post(format!("{}/api/match/jobs/nope/clips", job.base))
            .json(&json!({"ids": []}))
            .send()
            .unwrap()
            .status(),
        404
    );
    assert_eq!(
        c.get(format!("{}/api/match/jobs/nope/export.zip", job.base))
            .send()
            .unwrap()
            .status(),
        404
    );
    assert_eq!(
        c.get(format!(
            "{}/api/match/jobs/{}/export.zip?ids=s-999",
            job.base, job.job_id
        ))
        .send()
        .unwrap()
        .status(),
        404
    );
    for bad in ["foo.txt", "S-001.webm", "..%2Fmatch.json", "s-001.webm.bak"] {
        let resp = c
            .get(format!(
                "{}/api/match/jobs/{}/clips/{bad}",
                job.base, job.job_id
            ))
            .send()
            .unwrap();
        assert_eq!(resp.status(), 404, "bad={bad}");
    }
    let made = c
        .post(&clips_url)
        .json(&json!({"ids": ["s-001"]}))
        .send()
        .unwrap();
    assert_eq!(made.status(), 200);
    assert_eq!(
        c.get(format!(
            "{}/api/match/jobs/{}/clips/s-001.webm",
            job.base, job.job_id
        ))
        .send()
        .unwrap()
        .status(),
        200
    );

    set_match_status(
        &job.state,
        "pendingjob",
        "processing",
        "scan",
        10.0,
        "x",
        "",
        Some(3),
        Some(true),
    );
    assert_eq!(
        c.post(format!("{}/api/match/jobs/pendingjob/clips", job.base))
            .json(&json!({"ids": []}))
            .send()
            .unwrap()
            .status(),
        409
    );
    assert_eq!(
        c.get(format!("{}/api/match/jobs/pendingjob/export.zip", job.base))
            .send()
            .unwrap()
            .status(),
        409
    );
    let pending: Value = c
        .get(format!("{}/api/match/jobs/pendingjob", job.base))
        .send()
        .unwrap()
        .json()
        .unwrap();
    assert_eq!(pending["shots"], 3);
    assert_eq!(pending["partial"], true);

    let done: Value = c
        .get(format!("{}/api/match/jobs/{}", job.base, job.job_id))
        .send()
        .unwrap()
        .json()
        .unwrap();
    assert_eq!(done["status"], "done");
    assert_eq!(done["shots"], 8);
    assert_eq!(done["partial"], false);
}

#[test]
fn frame_downscales_large_video() {
    let job = job_fixture();
    let tmp = tempfile::tempdir().unwrap();
    let big = tmp.path().join("big.mp4");
    let mut writer = VideoWriter::create(&big, 1920, 1080, 25.0).unwrap();
    for i in 0..10 {
        let mut frame = Frame::new(1920, 1080, [0, 0, 0]);
        for p in frame.data.chunks_mut(3) {
            p[0] = 40;
            p[1] = 80 + i as u8;
            p[2] = 120;
        }
        writer.write_frame(&frame).unwrap();
    }
    writer.finish().unwrap();
    let c = client();
    let form = Form::new().part(
        "file",
        Part::file(&big)
            .unwrap()
            .file_name("big.mp4")
            .mime_str("video/mp4")
            .unwrap(),
    );
    let resp = c
        .post(format!("{}/api/match/frame", job.base))
        .multipart(form)
        .send()
        .unwrap();
    assert_eq!(resp.status(), 200);
    assert_eq!(resp.headers()["content-type"], "image/jpeg");
    let decoded = decode_image(&resp.bytes().unwrap()).unwrap();
    assert_eq!(decoded.width, 1280);
    assert_eq!(decoded.height, 720);

    let form = Form::new().part(
        "file",
        Part::file(&job.clip)
            .unwrap()
            .file_name("small.mp4")
            .mime_str("video/mp4")
            .unwrap(),
    );
    let small = c
        .post(format!("{}/api/match/frame", job.base))
        .multipart(form)
        .send()
        .unwrap();
    assert_eq!(small.status(), 200);
    let decoded_small = decode_image(&small.bytes().unwrap()).unwrap();
    assert_eq!(decoded_small.width, 960);
    assert_eq!(decoded_small.height, 540);
}

#[test]
fn root_serves_home_and_match_page() {
    let tmp = tempfile::tempdir().unwrap();
    let state = AppState::new(tmp.path().join("data"), tmp.path().join("dist"));
    let base = spawn_server(state);
    let c = Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap();
    let root = c.get(format!("{base}/")).send().unwrap();
    assert_eq!(root.status(), 200);
    let root_text = root.text().unwrap();
    assert!(root_text.contains("ShotCoach"), "{root_text}");
    let jobs: Value = c
        .get(format!("{base}/api/jobs"))
        .send()
        .unwrap()
        .json()
        .unwrap();
    assert_eq!(jobs["jobs"].as_array().map(|a| a.len()), Some(0));
    let page = c.get(format!("{base}/match")).send().unwrap();
    assert_eq!(page.status(), 200);
}

#[test]
fn version_and_health_endpoints() {
    let tmp = tempfile::tempdir().unwrap();
    let state = AppState::new(tmp.path().join("data"), tmp.path().join("dist"));
    let base = spawn_server(state);
    let c = client();
    let health: Value = c
        .get(format!("{base}/health"))
        .send()
        .unwrap()
        .json()
        .unwrap();
    assert_eq!(health["ok"], true);
    let info: Value = c
        .get(format!("{base}/api/version"))
        .send()
        .unwrap()
        .json()
        .unwrap();
    assert_eq!(info["name"], shotcoach_version::APP_NAME);
    assert_eq!(info["version"], shotcoach_version::APP_VERSION);
    assert_eq!(info["schema"], shotcoach_version::MATCH_SCHEMA);
    assert!(info["gitSha"]
        .as_str()
        .map(|s| !s.is_empty())
        .unwrap_or(false));
    assert!(info["buildDate"]
        .as_str()
        .map(|s| !s.is_empty())
        .unwrap_or(false));
}
