//! HTTP server end-to-end with tower's oneshot: upload → job → match.json →
//! range video → frame → clip → ZIP export.

mod synth;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use shotcoach::server::{build_router, AppState};
use tower::ServiceExt;

fn multipart(boundary: &str, parts: &[(&str, Option<&str>, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    for (name, filename, data) in parts {
        out.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        match filename {
            Some(f) => out.extend_from_slice(
                format!("Content-Disposition: form-data; name=\"{name}\"; filename=\"{f}\"\r\nContent-Type: video/mp4\r\n\r\n").as_bytes(),
            ),
            None => out.extend_from_slice(format!("Content-Disposition: form-data; name=\"{name}\"\r\n\r\n").as_bytes()),
        }
        out.extend_from_slice(data);
        out.extend_from_slice(b"\r\n");
    }
    out.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    out
}

async fn body_bytes(res: axum::response::Response) -> Vec<u8> {
    axum::body::to_bytes(res.into_body(), usize::MAX).await.unwrap().to_vec()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn server_end_to_end() {
    let clip = synth::make_clip();
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/server_e2e");
    let _ = std::fs::remove_dir_all(&dir);
    let data_dir = dir.join("data");
    std::fs::create_dir_all(&data_dir).unwrap();
    let video_path = dir.join("clip.mp4");
    shotcoach::video::write_bgr_video(&video_path, synth::FPS, synth::WIDTH, synth::HEIGHT, &clip.frames).unwrap();
    let video_bytes = std::fs::read(&video_path).unwrap();

    let state = Arc::new(AppState { data_dir, dist_dir: dir.join("dist") });
    let app = build_router(state.clone());

    let cfg = serde_json::json!({
        "rim": {"u": clip.rim.0, "v": clip.rim.1, "radiusU": clip.rim.2},
        "paint": clip.paint,
        "detector": "hsv",
        "teams": {"home": {"name": "CB Prat", "short": "PRA"}, "away": {"name": "CB L'Hospitalet", "short": "HOS"}},
        "date": "2026-12-25",
    })
    .to_string();

    // 1. Upload
    let boundary = "----shotcoachtestboundary";
    let mp = multipart(boundary, &[("config", None, cfg.as_bytes()), ("file", Some("clip.mp4"), &video_bytes)]);
    let req = Request::builder()
        .method(Method::POST)
        .uri("/api/match/upload")
        .header(header::CONTENT_TYPE, format!("multipart/form-data; boundary={boundary}"))
        .body(Body::from(mp))
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body = body_bytes(res).await;
    let up: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let id = up["id"].as_str().unwrap().to_string();
    assert_eq!(up["status_url"], format!("/api/match/jobs/{id}"));

    // 2. Poll job status until done
    let mut done = false;
    for _ in 0..600 {
        let req = Request::builder().uri(format!("/api/match/jobs/{id}")).body(Body::empty()).unwrap();
        let res = app.clone().oneshot(req).await.unwrap();
        let body = body_bytes(res).await;
        let st: serde_json::Value = serde_json::from_slice(&body).unwrap();
        if st["status"] == "done" {
            done = true;
            assert_eq!(st["shots"], 8);
            break;
        }
        if st["status"] == "error" {
            panic!("job error: {st}");
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    assert!(done, "job did not finish in time");

    // 3. match.json
    let req = Request::builder().uri(format!("/api/match/jobs/{id}/match.json")).body(Body::empty()).unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let ds: serde_json::Value = serde_json::from_slice(&body_bytes(res).await).unwrap();
    assert_eq!(ds["meta"]["shots"], 8);
    assert_eq!(ds["meta"]["made"], 4);
    assert_eq!(ds["schema"], "shotcoach.match.v1");

    // 4. Video with Range
    let req = Request::builder()
        .uri(format!("/api/match/jobs/{id}/video"))
        .header(header::RANGE, "bytes=0-99")
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(res.headers()[header::CONTENT_RANGE].to_str().unwrap(), format!("bytes 0-99/{}", video_bytes.len()));
    let bytes = body_bytes(res).await;
    assert_eq!(bytes.len(), 100);
    assert_eq!(&bytes[..], &video_bytes[..100]);

    // 5. Frame extraction (multipart)
    let mp = multipart(boundary, &[("file", Some("clip.mp4"), &video_bytes)]);
    let req = Request::builder()
        .method(Method::POST)
        .uri("/api/match/frame")
        .header(header::CONTENT_TYPE, format!("multipart/form-data; boundary={boundary}"))
        .body(Body::from(mp))
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(res.headers()[header::CONTENT_TYPE], "image/jpeg");
    let jpg = body_bytes(res).await;
    assert_eq!(&jpg[..2], &[0xFF, 0xD8]);

    // 6. Clips
    let req = Request::builder()
        .method(Method::POST)
        .uri(format!("/api/match/jobs/{id}/clips"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(r#"{"ids":["s-001"]}"#))
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let clips: serde_json::Value = serde_json::from_slice(&body_bytes(res).await).unwrap();
    assert_eq!(clips["clips"][0]["id"], "s-001");
    let req = Request::builder().uri(format!("/api/match/jobs/{id}/clips/s-001.webm")).body(Body::empty()).unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(res.headers()[header::CONTENT_TYPE], "video/webm");
    let webm = body_bytes(res).await;
    assert!(webm.len() > 1000, "clip too small: {}", webm.len());

    // 7. ZIP export
    let req = Request::builder().uri(format!("/api/match/jobs/{id}/export.zip?ids=s-001")).body(Body::empty()).unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(res.headers()[header::CONTENT_TYPE], "application/zip");
    let zip_bytes = body_bytes(res).await;
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(zip_bytes)).unwrap();
    let names: Vec<String> = (0..archive.len()).map(|i| archive.by_index(i).unwrap().name().to_string()).collect();
    assert!(names.contains(&"acciones.csv".to_string()), "{names:?}");
    assert!(names.contains(&"acciones.json".to_string()));
    assert!(names.contains(&"partido.json".to_string()));
    assert!(names.contains(&"clips/s-001.webm".to_string()), "{names:?}");

    // 8. Static and index routes
    let req = Request::builder().uri("/").body(Body::empty()).unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::FOUND);
    let req = Request::builder().uri("/match").body(Body::empty()).unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let req = Request::builder().uri("/api/match/jobs/doesnotexist").body(Body::empty()).unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
}
