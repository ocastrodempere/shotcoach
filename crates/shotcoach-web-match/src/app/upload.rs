use leptos::html;
use leptos::prelude::*;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::JsCast;
use wasm_bindgen::JsValue;
use wasm_bindgen_futures::JsFuture;
use web_sys::*;

use crate::logic::analytics::*;
use super::*;

pub(crate) fn parse_roster(text: &str) -> Vec<serde_json::Value> {
    let mut out = Vec::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        let digits: String = line.chars().take_while(|c| c.is_ascii_digit()).collect();
        if !digits.is_empty() {
            let rest = line[digits.len()..]
                .trim_start_matches(|c: char| c.is_whitespace() || ",;:.-".contains(c))
                .trim();
            if !rest.is_empty() {
                out.push(serde_json::json!({"number": digits.parse::<i64>().unwrap_or(0), "name": rest}));
                continue;
            }
        }
        out.push(serde_json::json!({"number": 0, "name": line}));
    }
    out
}

pub(crate) fn load_file_into_state(s: AppState, f: File) {
    let name = f.name();
    let ftype = f.type_();
    let lower = name.to_lowercase();
    let ok_ext = [".mp4", ".mov", ".m4v", ".webm", ".avi", ".mkv"]
        .iter()
        .any(|e| lower.ends_with(e));
    if !ftype.starts_with("video/") && !ok_ext {
        s.upload_error
            .set(Some("El archivo debe ser un vídeo (.mp4, .mov, .m4v…).".to_string()));
        return;
    }
    if let Some(old) = s.video_url.get_untracked() {
        let _ = Url::revoke_object_url(&old);
    }
    let Ok(url) = Url::create_object_url_with_blob(&f) else {
        s.upload_error.set(Some("No se pudo leer el vídeo.".to_string()));
        return;
    };
    s.file.set(Some(f.clone()));
    s.video_url.set(Some(url.clone()));
    s.meta.set(None);
    s.frame.set(None);
    s.points.set(Vec::new());
    s.upload_error.set(None);

    let Ok(video_el) = doc().create_element("video") else {
        return;
    };
    let Ok(video) = video_el.dyn_into::<HtmlVideoElement>() else {
        return;
    };
    video.set_preload("auto");
    video.set_muted(true);
    let _ = js_sys::Reflect::set(&video, &JsValue::from_str("playsInline"), &JsValue::TRUE);
    video.set_src(&url);
    set_upload_video(&video);

    let tracking = s.camera_mode.get_untracked() == "tracking";
    let video_meta = video.clone();
    let on_meta = Closure::<dyn FnMut()>::new(move || {
        let w = video_meta.video_width();
        let h = video_meta.video_height();
        let dur = video_meta.duration();
        let dur = if dur.is_finite() { dur } else { 0.0 };
        s.meta.set(Some((w, h, dur)));
        let t0 = if tracking {
            (dur * 0.1).clamp(0.0, 5.0)
        } else {
            (dur * 0.1).clamp(0.0, 0.5)
        };
        if tracking {
            s.ref_time.set(t0);
        }
        video_meta.set_current_time(t0);
    });
    video.set_onloadedmetadata(Some(on_meta.as_ref().unchecked_ref()));

    let video_seek = video.clone();
    let on_seeked = Closure::<dyn FnMut()>::new(move || {
        let w = video_seek.video_width();
        let h = video_seek.video_height();
        if w == 0 || h == 0 {
            return;
        }
        let Ok(c_el) = doc().create_element("canvas") else {
            return;
        };
        let Ok(canvas) = c_el.dyn_into::<HtmlCanvasElement>() else {
            return;
        };
        canvas.set_width(w);
        canvas.set_height(h);
        let Some(ctx) = canvas
            .get_context("2d")
            .ok()
            .flatten()
            .and_then(|c| c.dyn_into::<web_sys::CanvasRenderingContext2d>().ok())
        else {
            return;
        };
        let _ = ctx.draw_image_with_html_video_element_and_dw_and_dh(
            &video_seek,
            0.0,
            0.0,
            w as f64,
            h as f64,
        );
        let Ok(data_url) = canvas.to_data_url_with_type("image/jpeg") else {
            return;
        };
        let Ok(img_el) = doc().create_element("img") else {
            return;
        };
        let Ok(img) = img_el.dyn_into::<HtmlImageElement>() else {
            return;
        };
        let img_ok = img.clone();
        let on_load = Closure::<dyn FnMut()>::new(move || {
            s.frame.set(Some(img_ok.clone()));
        });
        img.set_onload(Some(on_load.as_ref().unchecked_ref()));
        img.set_src(&data_url);
        on_load.forget();
    });
    video.set_onseeked(Some(on_seeked.as_ref().unchecked_ref()));

    let on_err = Closure::<dyn FnMut()>::new(move || {
        let file_clone = f.clone();
        wasm_bindgen_futures::spawn_local(async move {
            match extract_frame(file_clone).await {
                Ok(blob) => {
                    if let Ok(frame_url) = Url::create_object_url_with_blob(&blob) {
                        if let Ok(img_el) = doc().create_element("img") {
                            if let Ok(img) = img_el.dyn_into::<HtmlImageElement>() {
                                let img_ok = img.clone();
                                let url_ok = frame_url.clone();
                                let on_load = Closure::<dyn FnMut()>::new(move || {
                                    let w = img_ok.natural_width();
                                    let h = img_ok.natural_height();
                                    s.meta.set(Some((w, h, 0.0)));
                                    s.frame.set(Some(img_ok.clone()));
                                    let _ = Url::revoke_object_url(&url_ok);
                                });
                                img.set_onload(Some(on_load.as_ref().unchecked_ref()));
                                img.set_src(&frame_url);
                                on_load.forget();
                                return;
                            }
                        }
                        let _ = Url::revoke_object_url(&frame_url);
                    }
                    s.upload_error.set(Some(
                        "No se pudo leer el vídeo. Prueba con un MP4 H.264 o WebM.".to_string(),
                    ));
                }
                Err(_) => {
                    s.upload_error.set(Some(
                        "No se pudo leer el vídeo. Prueba con un MP4 H.264 o WebM.".to_string(),
                    ));
                }
            }
        });
    });
    video.set_onerror(Some(on_err.as_ref().unchecked_ref()));
    on_meta.forget();
    on_seeked.forget();
    on_err.forget();
}

pub(crate) fn submit_upload(s: AppState) {
    let Some(file) = s.file.get_untracked() else {
        s.upload_error
            .set(Some("Selecciona primero un vídeo del partido.".to_string()));
        return;
    };
    let Some((w, h, _dur)) = s.meta.get_untracked() else {
        s.upload_error
            .set(Some("Selecciona primero un vídeo del partido.".to_string()));
        return;
    };
    let pts = s.points.get_untracked();
    if pts.len() < CAL_STEPS.len() {
        s.upload_error.set(Some(
            "Completa la calibración: aro (centro y borde) y las 4 esquinas de la pintura.".to_string(),
        ));
        return;
    }
    let rim_c = pts[0];
    let rim_e = pts[1];
    let radius_u = ((rim_e.0 - rim_c.0).powi(2)
        + ((rim_e.1 - rim_c.1) * (h as f64 / w as f64)).powi(2))
    .sqrt()
    .max(0.002);
    let qs_text = s.quarter_seconds.get_untracked();
    let qs = if qs_text.trim().is_empty() {
        0
    } else {
        qs_text.trim().parse::<i64>().unwrap_or(0).max(1)
    };
    let camera_mode = s.camera_mode.get_untracked();
    let short = |v: String, fallback: &str| {
        let t = v.trim();
        let s = if t.is_empty() { fallback.to_string() } else { t.to_string() };
        s.chars().take(4).collect::<String>().to_uppercase()
    };
    let home_name = {
        let v = s.home_name.get_untracked();
        if v.trim().is_empty() { "Local".to_string() } else { v.trim().to_string() }
    };
    let away_name = {
        let v = s.away_name.get_untracked();
        if v.trim().is_empty() { "Visitante".to_string() } else { v.trim().to_string() }
    };
    let competition = {
        let v = s.competition.get_untracked();
        if v.trim().is_empty() { "Partido".to_string() } else { v.trim().to_string() }
    };
    let config = serde_json::json!({
        "rim": {"u": rim_c.0, "v": rim_c.1, "radiusU": radius_u},
        "paint": [[pts[2].0, pts[2].1], [pts[3].0, pts[3].1], [pts[4].0, pts[4].1], [pts[5].0, pts[5].1]],
        "teams": {
            "home": {"name": home_name, "short": short(s.home_short.get_untracked(), "LOC")},
            "away": {"name": away_name, "short": short(s.away_short.get_untracked(), "VIS")},
        },
        "players": {"home": parse_roster(&s.roster_home.get_untracked()), "away": parse_roster(&s.roster_away.get_untracked())},
        "competition": competition,
        "venue": s.venue.get_untracked().trim().to_string(),
        "date": s.date.get_untracked(),
        "quarterSeconds": qs,
        "attackingTeam": s.attacking.get_untracked(),
        "switchAtHalf": s.switch_half.get_untracked(),
        "detector": s.detector.get_untracked(),
        "cameraMode": camera_mode,
        "refTime": if camera_mode == "tracking" { Some(s.ref_time.get_untracked()) } else { None },
        "stride": if camera_mode == "tracking" { s.stride.get_untracked() } else { 3 },
        "scanWidth": 960,
        "maxScanWidth": s.max_scan_width.get_untracked(),
    });
    let config_text = config.to_string();
    s.busy.set(true);
    s.upload_error.set(None);
    let file_name = file.name();
    wasm_bindgen_futures::spawn_local(async move {
        match upload_match(file, &config_text).await {
            Ok(v) => {
                let id = jstr(&v, "id").unwrap_or_default();
                let video_url = jstr(&v, "video_url")
                    .unwrap_or_else(|| format!("/api/match/jobs/{}/video", id));
                s.job.set(Some(JobInfo { id, video_url, file_name }));
                s.status.set(None);
                s.dataset.set(None);
                s.tab.set("partido".to_string());
                s.error.set(None);
                s.review_open.set(false);
                s.video_open.set(false);
                s.busy.set(false);
            }
            Err(e) => {
                s.upload_error.set(Some(e));
                s.busy.set(false);
            }
        }
    });
}

pub(crate) fn load_sample(s: AppState) {
    s.sample_busy.set(true);
    s.upload_error.set(None);
    wasm_bindgen_futures::spawn_local(async move {
        let res = fetch_json("/sample/partido-ejemplo.json").await;
        let Ok(sample) = res else {
            s.upload_error.set(Some("No se encontró el partido de ejemplo".to_string()));
            s.sample_busy.set(false);
            return;
        };
        let video_path = jstr(&sample, "video").unwrap_or_default();
        let vid_val = JsFuture::from(win().fetch_with_str(&video_path)).await;
        let Ok(vid_val) = vid_val else {
            s.upload_error.set(Some("No se encontró el vídeo de ejemplo".to_string()));
            s.sample_busy.set(false);
            return;
        };
        let vid_resp: Response = vid_val.unchecked_into();
        if !vid_resp.ok() {
            s.upload_error.set(Some("No se encontró el vídeo de ejemplo".to_string()));
            s.sample_busy.set(false);
            return;
        }
        let blob_val = JsFuture::from(vid_resp.blob().unwrap()).await;
        let Ok(blob_val) = blob_val else {
            s.upload_error.set(Some("No se encontró el vídeo de ejemplo".to_string()));
            s.sample_busy.set(false);
            return;
        };
        let blob: Blob = blob_val.unchecked_into();
        let parts = js_sys::Array::new();
        parts.push(&blob);
        let fopts = web_sys::FilePropertyBag::new();
        fopts.set_type("video/webm");
        if let Ok(file) = File::new_with_blob_sequence_and_options(&parts, "partido-ejemplo.webm", &fopts) {
            load_file_into_state(s, file);
        }
        if let Some(cfg) = jget(&sample, "config") {
            if let Some(v) = jstr(&cfg, "competition") { s.competition.set(v); }
            if let Some(v) = jstr(&cfg, "date") { s.date.set(v); }
            if let Some(v) = jstr(&cfg, "venue") { s.venue.set(v); }
            if let Some(teams) = jget(&cfg, "teams") {
                if let Some(home) = jget(&teams, "home") {
                    if let Some(v) = jstr(&home, "name") { s.home_name.set(v); }
                    if let Some(v) = jstr(&home, "short") { s.home_short.set(v); }
                }
                if let Some(away) = jget(&teams, "away") {
                    if let Some(v) = jstr(&away, "name") { s.away_name.set(v); }
                    if let Some(v) = jstr(&away, "short") { s.away_short.set(v); }
                }
            }
            if let Some(v) = ji64(&cfg, "quarterSeconds") {
                if v > 0 { s.quarter_seconds.set(v.to_string()); }
            }
            if let Some(v) = jstr(&cfg, "attackingTeam") {
                s.attacking.set(if v == "away" { "away".into() } else { "home".into() });
            }
            if let Some(v) = jbool(&cfg, "switchAtHalf") { s.switch_half.set(v); }
            if let Some(v) = jstr(&cfg, "detector") { s.detector.set(v); }
            if let Some(players) = jget(&cfg, "players") {
                let text = |side: &str| -> String {
                    jget(&players, side)
                        .and_then(|arr| arr.dyn_into::<js_sys::Array>().ok())
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|p| {
                                    let name = jstr(&p, "name")?;
                                    let num = ji64(&p, "number").unwrap_or(0);
                                    Some(if num > 0 { format!("{}, {}", num, name) } else { name })
                                })
                                .collect::<Vec<_>>()
                                .join("\n")
                        })
                        .unwrap_or_default()
                };
                s.roster_home.set(text("home"));
                s.roster_away.set(text("away"));
            }
            if let Some(rim) = jget(&cfg, "rim") {
                let u = jf64(&rim, "u").unwrap_or(0.5);
                let v = jf64(&rim, "v").unwrap_or(0.3);
                let r = jf64(&rim, "radiusU").unwrap_or(0.05);
                let mut pts = vec![(u, v), (u + r, v)];
                if let Some(paint) = jget(&cfg, "paint").and_then(|p| p.dyn_into::<js_sys::Array>().ok()) {
                    for p in paint.iter() {
                        if let Ok(pair) = p.dyn_into::<js_sys::Array>() {
                            let pu = pair.get(0).as_f64().unwrap_or(0.0);
                            let pv = pair.get(1).as_f64().unwrap_or(0.0);
                            pts.push((pu, pv));
                        }
                    }
                }
                s.points.set(pts);
            }
        }
        s.sample_busy.set(false);
    });
}

pub(crate) fn draw_calib(canvas: &HtmlCanvasElement, frame: Option<&HtmlImageElement>, points: &[(f64, f64)]) {
    let rect = canvas.get_bounding_client_rect();
    let dpr = win().device_pixel_ratio().clamp(1.0, 2.0);
    let w = rect.width().max(1.0).round();
    let h = rect.height().max(1.0).round();
    let pw = (w * dpr).round() as u32;
    let ph = (h * dpr).round() as u32;
    if canvas.width() != pw {
        canvas.set_width(pw);
    }
    if canvas.height() != ph {
        canvas.set_height(ph);
    }
    let Some(ctx) = canvas
        .get_context("2d")
        .ok()
        .flatten()
        .and_then(|c| c.dyn_into::<web_sys::CanvasRenderingContext2d>().ok())
    else {
        return;
    };
    let _ = ctx.set_transform(dpr, 0.0, 0.0, dpr, 0.0, 0.0);
    ctx.clear_rect(0.0, 0.0, w, h);
    if let Some(img) = frame {
        let _ = ctx.draw_image_with_html_image_element_and_dw_and_dh(img, 0.0, 0.0, w, h);
    }
    let p: Vec<(f64, f64)> = points.iter().map(|(u, v)| (u * w, v * h)).collect();
    if p.len() >= 6 {
        ctx.begin_path();
        ctx.move_to(p[2].0, p[2].1);
        ctx.line_to(p[3].0, p[3].1);
        ctx.line_to(p[5].0, p[5].1);
        ctx.line_to(p[4].0, p[4].1);
        ctx.close_path();
        ctx.set_fill_style_str("rgba(0,84,166,0.22)");
        ctx.fill();
        ctx.set_stroke_style_str("#8fc0f0");
        ctx.set_line_width(2.0);
        ctx.stroke();
    } else if p.len() >= 4 {
        ctx.begin_path();
        ctx.move_to(p[2].0, p[2].1);
        ctx.line_to(p[3].0, p[3].1);
        ctx.set_stroke_style_str("#8fc0f0");
        ctx.set_line_width(2.0);
        ctx.stroke();
    }
    if p.len() >= 2 {
        let r = ((p[1].0 - p[0].0).powi(2) + (p[1].1 - p[0].1).powi(2)).sqrt();
        ctx.begin_path();
        let _ = ctx.arc(p[0].0, p[0].1, r, 0.0, std::f64::consts::PI * 2.0);
        ctx.set_stroke_style_str("#ffb020");
        ctx.set_line_width(2.0);
        ctx.stroke();
    }
    let colors = ["#ffb020", "#ffb020", "#7fb2e5", "#7fb2e5", "#7fb2e5", "#7fb2e5"];
    for (i, pt) in p.iter().enumerate() {
        ctx.begin_path();
        let _ = ctx.arc(pt.0, pt.1, 9.0, 0.0, std::f64::consts::PI * 2.0);
        ctx.set_fill_style_str("rgba(8,14,22,0.82)");
        ctx.fill();
        ctx.set_stroke_style_str(colors.get(i).copied().unwrap_or("#fff"));
        ctx.set_line_width(2.0);
        ctx.stroke();
        ctx.set_fill_style_str("#fff");
        ctx.set_font("700 11px 'Barlow Condensed', 'Barlow', system-ui, sans-serif");
        ctx.set_text_align("center");
        ctx.set_text_baseline("middle");
        let _ = ctx.fill_text(&format!("{}", i + 1), pt.0, pt.1 + 0.5);
    }
}

pub(crate) fn upload_view(
    s: AppState,
    canvas_ref: NodeRef<html::Canvas>,
    file_input_ref: NodeRef<html::Input>,
) -> AnyView {
    let on_toggle = Callback::new(move |_: ()| {
        let next = if s.theme.get_untracked() == "dark" { "light" } else { "dark" };
        s.theme.set(next.to_string());
    });
    let top = topbar(s.theme, on_toggle, empty_view());

    let on_file_change = move |ev: web_sys::Event| {
        let input: HtmlInputElement = event_target(&ev);
        if let Some(files) = input.files() {
            if let Some(f) = files.get(0) {
                load_file_into_state(s, f);
            }
        }
    };

    let dropzone = move || -> AnyView {
        view! {
        <label
            class="dropzone"
            on:dragover=move |ev: web_sys::DragEvent| { ev.prevent_default(); }
            on:drop=move |ev: web_sys::DragEvent| {
                ev.prevent_default();
                if let Some(dt) = ev.data_transfer() {
                    if let Some(files) = dt.files() {
                        if let Some(f) = files.get(0) {
                            load_file_into_state(s, f);
                        }
                    }
                }
            }
        >
            <input type="file" accept="video/*,.mp4,.mov,.m4v,.webm" on:change=on_file_change />
            <span class="dropzone-icon">"⬆"</span>
            <b>"Arrastra aquí el vídeo del partido"</b>
            <span class="muted small">"o pulsa para elegirlo. MP4, MOV o M4V. Cámara fija o móvil (PTZ)."</span>
        </label>
        }
        .into_any()
    };

    let calib_card = move || -> AnyView {
        view! {
        <div class="card">
            <div class="card-head">
                <h3>"Calibra el aro y la pintura"</h3>
                <span class="muted small">
                    {move || match s.meta.get() {
                        Some((w, h, d)) => if d > 0.0 { format!("{} × {}, {} s", w, h, d.round() as i64) } else { format!("{} × {}", w, h) },
                        None => String::new(),
                    }}
                </span>
            </div>
            {move || if s.camera_mode.get() == "tracking" {
                view! {
                    <div class="ref-frame">
                        <label class="field">
                            "Fotograma de referencia (donde se vea la pintura)"
                            <input
                                type="range"
                                min="0"
                                step="0.1"
                                max=move || format!("{}", (s.meta.get().map(|m| m.2).unwrap_or(1.0) - 0.1).max(0.1))
                                prop:value=move || format!("{}", s.ref_time.get())
                                on:input=move |ev| {
                                    if let Ok(t) = event_target_value(&ev).parse::<f64>() {
                                        s.ref_time.set(t);
                                        s.points.set(Vec::new());
                                        seek_upload_video(t);
                                    }
                                }
                                aria-label="Segundo del fotograma de referencia"
                            />
                        </label>
                        <span class="muted small tabular">
                            {move || format!("{} s · calibra el aro y la pintura sobre este fotograma; la cámara se sigue a partir de él.", fmt_f(s.ref_time.get(), 1))}
                        </span>
                    </div>
                }
                .into_any()
            } else {
                empty_view()
            }}
            <div class="calib-wrap">
                <canvas
                    node_ref=canvas_ref
                    class="calib-canvas"
                    style=move || match s.meta.get() {
                        Some((w, h, _)) if w > 0 && h > 0 => format!("aspect-ratio: {} / {}", w, h),
                        _ => String::new(),
                    }
                    on:click=move |ev: web_sys::MouseEvent| {
                        let Some(canvas) = canvas_ref.get_untracked() else { return; };
                        let rect = canvas.get_bounding_client_rect();
                        if rect.width() <= 0.0 || rect.height() <= 0.0 {
                            return;
                        }
                        let u = ((ev.client_x() as f64 - rect.left()) / rect.width()).clamp(0.0, 1.0);
                        let v = ((ev.client_y() as f64 - rect.top()) / rect.height()).clamp(0.0, 1.0);
                        if s.points.get_untracked().len() < CAL_STEPS.len() {
                            s.points.update(|p| p.push((u, v)));
                        }
                    }
                    aria-label="Fotograma del vídeo para calibrar el aro y la pintura"
                ></canvas>
                <div class="calib-badge">
                    {move || {
                        let step = s.points.get().len();
                        if step < CAL_STEPS.len() {
                            format!("{}/6 · {}", step + 1, CAL_STEPS[step].1)
                        } else {
                            "Calibración completa".to_string()
                        }
                    }}
                </div>
            </div>
            <ol class="calib-steps">
                {CAL_STEPS.iter().enumerate().map(|(i, (label, _))| {
                    let label = label.to_string();
                    view! {
                        <li class=move || {
                            let step = s.points.get().len();
                            if i < step { "done" } else if i == step { "active" } else { "" }
                        }>
                            <span class="step-dot">
                                {move || {
                                    let step = s.points.get().len();
                                    if i < step { "✓".to_string() } else { format!("{}", i + 1) }
                                }}
                            </span>
                            {label}
                        </li>
                    }
                }).collect_view()}
            </ol>
            <div class="calib-actions">
                <button
                    type="button"
                    class="btn btn-secondary btn-sm"
                    disabled=move || (s.points.get().is_empty())
                    on:click=move |_| { s.points.update(|p| { p.pop(); }); }
                >"Deshacer"</button>
                <button
                    type="button"
                    class="btn btn-ghost btn-sm"
                    disabled=move || (s.points.get().is_empty())
                    on:click=move |_| s.points.set(Vec::new())
                >"Reiniciar puntos"</button>
                <span class="spacer"></span>
                <button
                    type="button"
                    class="btn btn-ghost btn-sm"
                    on:click=move |_| {
                        if let Some(inp) = file_input_ref.get_untracked() {
                            inp.click();
                        }
                    }
                >"Cambiar vídeo"</button>
                <input
                    node_ref=file_input_ref
                    type="file"
                    accept="video/*,.mp4,.mov,.m4v,.webm"
                    style="display:none"
                    on:change=on_file_change
                />
            </div>
        </div>
        }
        .into_any()
    };

    let sample_card = move || -> AnyView {
        view! {
        <div class="sample-card">
            <div class="grow">
                <b>"¿No tienes un vídeo a mano?"</b>
                <div class="muted small">
                    "Carga un partido de ejemplo (24 s, cámara elevada, 8 tiros: triples, pintura, fallos y un aire) con la calibración ya marcada."
                </div>
            </div>
            <button
                type="button"
                class="btn btn-secondary"
                disabled=move || s.sample_busy.get()
                on:click=move |_| load_sample(s)
            >
                {move || if s.sample_busy.get() { "Cargando…" } else { "Cargar partido de ejemplo" }}
            </button>
        </div>
        }
        .into_any()
    };

    let form_card = view! {
        <div class="card">
            <div class="form-section">
                <h3>"Datos del partido"</h3>
                <div class="form-grid">
                    <label class="field">
                        "Competición"
                        <input
                            prop:value=move || s.competition.get()
                            on:input=move |ev| s.competition.set(event_target_value(&ev))
                            placeholder="Liga EBA, amistoso…"
                        />
                    </label>
                    <label class="field">
                        "Fecha"
                        <input
                            type="date"
                            prop:value=move || s.date.get()
                            on:input=move |ev| s.date.set(event_target_value(&ev))
                        />
                    </label>
                    <label class="field">
                        "Pabellón"
                        <input
                            prop:value=move || s.venue.get()
                            on:input=move |ev| s.venue.set(event_target_value(&ev))
                            placeholder="Nombre del pabellón"
                        />
                    </label>
                    <label class="field">
                        "Cámara"
                        <select
                            on:change=move |ev| {
                                let v = event_target_value(&ev);
                                s.camera_mode.set(v.clone());
                                if v == "tracking" {
                                    if let Some((_, _, dur)) = s.meta.get_untracked() {
                                        if dur > 0.0 {
                                            let t = (dur * 0.1).clamp(0.0, 5.0);
                                            s.ref_time.set(t);
                                            seek_upload_video(t);
                                            s.points.set(Vec::new());
                                        }
                                    }
                                }
                            }
                        >
                            <option value="fixed" selected=move || s.camera_mode.get() == "fixed">"Fija (un aro visible)"</option>
                            <option value="tracking" selected=move || s.camera_mode.get() == "tracking">"Móvil PTZ (sigue la acción)"</option>
                        </select>
                        <span class="hint">
                            "Con cámara móvil se sigue el encuadre por homografía sobre el parqué y se detectan acciones (ataques, bloqueos, saques de banda y de fondo…)."
                        </span>
                    </label>
                    <label class="field">
                        "Detector de balón"
                        <select on:change=move |ev| s.detector.set(event_target_value(&ev))>
                            <option value="auto" selected=move || s.detector.get() == "auto">
                                {move || if s.camera_mode.get() == "tracking" { "Automático (D-FINE si está instalado)" } else { "Automático (YOLO si está instalado)" }}
                            </option>
                            <option value="ballnet" selected=move || s.detector.get() == "ballnet">"Balón PTZ (entrenado con esta cámara)"</option>
                            <option value="dfine" selected=move || s.detector.get() == "dfine">"D-FINE baloncesto (balón, aro y persona)"</option>
                            <option value="hsv" selected=move || s.detector.get() == "hsv">"Color HSV (vídeos sintéticos o fondos limpios)"</option>
                            <option value="yolo" selected=move || s.detector.get() == "yolo">"YOLOv8n ONNX"</option>
                        </select>
                        <span class="hint">
                            "El modelo PTZ necesita data/models/ballnet-ptz.onnx; D-FINE, data/models/dfine-s-ball-fp16.onnx; YOLO, data/models/yolov8n.onnx."
                        </span>
                    </label>
                    <label class="field">
                        "Calidad de análisis"
                        <select
                            on:change=move |ev| {
                                if let Ok(v) = event_target_value(&ev).parse::<i64>() {
                                    s.max_scan_width.set(v);
                                }
                            }
                        >
                            <option value="1920" selected=move || s.max_scan_width.get() == 1920>"Alta (hasta 1080p)"</option>
                            <option value="1280" selected=move || s.max_scan_width.get() == 1280>"Equilibrada (hasta 720p)"</option>
                            <option value="960" selected=move || s.max_scan_width.get() == 960>"Rápida (hasta 540p)"</option>
                            <option value="640" selected=move || s.max_scan_width.get() == 640>"Muy rápida (hasta 360p)"</option>
                        </select>
                        <span class="hint">
                            "Si el vídeo supera este ancho, se reduce automáticamente para analizarlo. El vídeo original se conserva para los clips y la revisión."
                        </span>
                    </label>
                    {move || if s.camera_mode.get() == "tracking" {
                        view! {
                            <label class="field">
                                "Velocidad de análisis"
                                <select
                                    on:change=move |ev| {
                                        if let Ok(v) = event_target_value(&ev).parse::<i64>() {
                                            s.stride.set(v);
                                        }
                                    }
                                >
                                    <option value="3" selected=move || s.stride.get() == 3>"Equilibrada (1 de cada 3 fotogramas)"</option>
                                    <option value="5" selected=move || s.stride.get() == 5>"Rápida (1 de cada 5)"</option>
                                    <option value="8" selected=move || s.stride.get() == 8>"Muy rápida (1 de cada 8)"</option>
                                </select>
                                <span class="hint">
                                    "Con cámara móvil el detector analiza cada fotograma muestreado; más rápido = menos muestras y menos precisión en vuelos cortos."
                                </span>
                            </label>
                        }
                        .into_any()
                    } else {
                        empty_view()
                    }}
                </div>
            </div>

            <div class="form-section">
                <h3>"Equipos"</h3>
                <div class="form-grid">
                    <label class="field">
                        "Local"
                        <input prop:value=move || s.home_name.get() on:input=move |ev| s.home_name.set(event_target_value(&ev)) />
                    </label>
                    <label class="field">
                        "Siglas local"
                        <input prop:value=move || s.home_short.get() on:input=move |ev| s.home_short.set(event_target_value(&ev)) maxlength="4" />
                    </label>
                    <label class="field">
                        "Visitante"
                        <input prop:value=move || s.away_name.get() on:input=move |ev| s.away_name.set(event_target_value(&ev)) />
                    </label>
                    <label class="field">
                        "Siglas visitante"
                        <input prop:value=move || s.away_short.get() on:input=move |ev| s.away_short.set(event_target_value(&ev)) maxlength="4" />
                    </label>
                </div>
                <div class="form-grid" style="margin-top:10px">
                    <label class="field">
                        "Equipo que ataca el aro visible"
                        <select on:change=move |ev| s.attacking.set(event_target_value(&ev))>
                            <option value="home" selected=move || s.attacking.get() == "home">
                                {move || { let n = s.home_name.get(); if n.trim().is_empty() { "Local".to_string() } else { n } }}
                            </option>
                            <option value="away" selected=move || s.attacking.get() == "away">
                                {move || { let n = s.away_name.get(); if n.trim().is_empty() { "Visitante".to_string() } else { n } }}
                            </option>
                        </select>
                    </label>
                    <label class="field">
                        "Duración del cuarto (s)"
                        <input
                            type="number"
                            min="1"
                            prop:value=move || s.quarter_seconds.get()
                            on:input=move |ev| s.quarter_seconds.set(event_target_value(&ev))
                            placeholder="Auto (según el vídeo)"
                        />
                        <span class="hint">"Vacío = reparte la duración del vídeo en 4 cuartos. Un partido FIBA son 600 s."</span>
                    </label>
                </div>
                <label class="check-row">
                    <input
                        type="checkbox"
                        prop:checked=move || s.switch_half.get()
                        on:change=move |ev| s.switch_half.set(event_target_checked(&ev))
                    />
                    "Los equipos cambian de aro al descanso (mitad del vídeo)"
                </label>
            </div>

            <div class="form-section">
                <h3>"Jugadores (opcional)"</h3>
                <div class="form-grid">
                    <label class="field">
                        "Plantilla local"
                        <textarea
                            prop:value=move || s.roster_home.get()
                            on:input=move |ev| s.roster_home.set(event_target_value(&ev))
                            placeholder="7, Juan Pérez\n10, Marc Soler\n23, Ale Ruiz"
                        ></textarea>
                        <span class="hint">"Una línea por jugador: dorsal, nombre."</span>
                    </label>
                    <label class="field">
                        "Plantilla visitante"
                        <textarea
                            prop:value=move || s.roster_away.get()
                            on:input=move |ev| s.roster_away.set(event_target_value(&ev))
                            placeholder="4, Pau Vidal\n9, Sergi Mas"
                        ></textarea>
                        <span class="hint">"Los tiros quedan como «Sin asignar» hasta que los asignes en la revisión."</span>
                    </label>
                </div>
            </div>

            {move || match s.upload_error.get() {
                Some(e) => view! { <div class="error-box" role="alert" style="margin-top:12px">{e}</div> }.into_any(),
                None => empty_view(),
            }}

            <div class="calib-actions" style="margin-top:16px">
                <button
                    type="button"
                    class="btn btn-primary"
                    disabled=move || (s.busy.get() || s.file.get().is_none() || s.points.get().len() < CAL_STEPS.len())
                    on:click=move |_| submit_upload(s)
                >
                    {move || if s.busy.get() { "Subiendo…" } else { "Analizar partido" }}
                </button>
                <span class="muted small">
                    {move || {
                        if s.file.get().is_none() {
                            "Selecciona un vídeo para empezar.".to_string()
                        } else {
                            let step = s.points.get().len();
                            if step < CAL_STEPS.len() {
                                format!("Faltan {} puntos de calibración.", CAL_STEPS.len() - step)
                            } else {
                                "Calibración lista. El análisis se ejecuta en el ordenador local.".to_string()
                            }
                        }
                    }}
                </span>
            </div>
        </div>
    }
    .into_any();

    view! {
        <div class="app">
            {top}
            <main class="main">
                <div class="upload-head">
                    <div>
                        <h1>"Sube el vídeo del partido"</h1>
                        <p>
                            "Cámara fija o móvil (PTZ que sigue la acción). Marca el aro y las 4 esquinas de la pintura en un fotograma; el resto lo hace el ordenador: detecta el balón, reconstruye cada vuelo en 3D y extrae tiros, zonas, parábolas, rachas, acciones y datos exportables."
                        </p>
                    </div>
                </div>
                <div class="steps-strip" aria-hidden="true">
                    <span class="on"><b>"1"</b>" Vídeo"</span>
                    <span class=move || { if s.file.get().is_some() { "on" } else { "" } }><b>"2"</b>" Calibración"</span>
                    <span class=move || { if s.points.get().len() >= CAL_STEPS.len() { "on" } else { "" } }><b>"3"</b>" Datos del partido"</span>
                    <span><b>"4"</b>" Análisis"</span>
                </div>
                <div class="upload-grid">
                    <div class="stack">
                        {move || if s.file.get().is_none() { dropzone() } else { empty_view() }}
                        {move || if s.file.get().is_some() && s.frame.get().is_some() { calib_card() } else { empty_view() }}
                        {move || if s.file.get().is_none() { sample_card() } else { empty_view() }}
                    </div>
                    <div class="stack">{form_card}</div>
                </div>
            </main>
            {footer()}
        </div>
    }
    .into_any()
}
