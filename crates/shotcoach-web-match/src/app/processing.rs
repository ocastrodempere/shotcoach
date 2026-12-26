use leptos::prelude::*;
use web_sys::*;

use super::*;

pub(crate) fn processing_view(s: AppState) -> AnyView {
    let on_toggle = Callback::new(move |_: ()| {
        let next = if s.theme.get_untracked() == "dark" { "light" } else { "dark" };
        s.theme.set(next.to_string());
    });
    let top = topbar(s.theme, on_toggle, empty_view());
    view! {
        <div class="app">
            {top}
            <main class="main">
                {move || {
                    let Some(job) = s.job.get() else { return empty_view() };
                    let status = s.status.get();
                    let error = s.error.get();
                    let failed = error.is_some() || status.as_ref().map(|st| st.status == "error").unwrap_or(false);
                    let stage_idx = status
                        .as_ref()
                        .and_then(|st| PIPELINE.iter().position(|(id, _)| *id == st.stage))
                        .map(|i| i as i32)
                        .unwrap_or(-1);
                    let progress = if failed { 0 } else { status.as_ref().map(|st| st.progress.round() as i64).unwrap_or(0) };
                    let detail = if failed {
                        error
                            .clone()
                            .or_else(|| status.as_ref().and_then(|st| st.error.clone()))
                            .or_else(|| status.as_ref().map(|st| st.detail.clone()).filter(|d| !d.is_empty()))
                            .unwrap_or_else(|| "El análisis falló".to_string())
                    } else {
                        status
                            .as_ref()
                            .map(|st| st.detail.clone())
                            .filter(|d| !d.is_empty())
                            .unwrap_or_else(|| "En cola".to_string())
                    };
                    let elapsed = s.elapsed_s.get();
                    let eta = if progress > 0 && progress < 100 {
                        Some((elapsed as f64 * (100 - progress) as f64 / progress as f64).round() as i64)
                    } else {
                        None
                    };
                    let shots_seen = status.as_ref().map(|st| st.shots).unwrap_or(0);
                    let fmt_elapsed = |sec: i64| format!("{}:{:02}", sec / 60, sec % 60);
                    let status_label = if failed {
                        "Error"
                    } else if status.as_ref().map(|st| st.status == "queued").unwrap_or(false) {
                        "En cola"
                    } else {
                        "Procesando"
                    };
                    let stages = PIPELINE.iter().enumerate().map(|(i, (id, title))| {
                        let i = i as i32;
                        let state = if stage_idx < 0 {
                            "pending"
                        } else if i < stage_idx {
                            "done"
                        } else if i == stage_idx {
                            "active"
                        } else {
                            "pending"
                        };
                        let title = title.to_string();
                        let desc = match *id {
                            "scan" => "Detección del balón y seguimiento del encuadre",
                            "flights" => "Agrupación de puntos en vuelos y ajuste de parábolas",
                            "shots" => "Clasificación de tiros, zonas y acciones",
                            "metrics" => "Altura de salida, distancia, ángulo de entrada y xFG",
                            _ => "Generación de match.json y eventos",
                        };
                        let dot = if state == "done" { "✓".to_string() } else if state == "active" { "●".to_string() } else { format!("{}", i + 1) };
                        view! {
                            <li class=format!("stage {}", state)>
                                <span class="stage-dot">{dot}</span>
                                <span>
                                    <b>{title}</b>
                                    <span class="muted small block">{desc}</span>
                                </span>
                            </li>
                        }
                    }).collect_view();
                    view! {
                        <div class="card pad processing-card">
                            <div class="card-head">
                                <h3>"Analizando el partido"</h3>
                                <span class="muted small">{status_label}</span>
                            </div>
                            <div class="processing-file">
                                <div class="video-file-icon">"▶"</div>
                                <div class="grow">
                                    <b>{job.file_name.clone()}</b>
                                    <span class="muted small">"Detección del balón, vuelos, reconstrucción 3D y métricas"</span>
                                </div>
                                {if failed { chip("miss", "Error") } else { view! { <span class="muted small">{detail.clone()}</span> }.into_any() }}
                            </div>
                            <div class="processing-progress">
                                <span class="pct">{format!("{}%", progress)}</span>
                                <span class="muted small">{detail.clone()}</span>
                            </div>
                            <div class="progress" aria-hidden="true"><i style=format!("width:{}%", progress)></i></div>
                            <div class="processing-meta">
                                <span class="muted small">{format!("Tiempo {}", fmt_elapsed(elapsed))}</span>
                                {eta.map(|e| view! { <span class="muted small">{format!("Restante aprox. {}", fmt_elapsed(e))}</span> }.into_any())}
                                {if shots_seen > 0 { view! { <span class="muted small">{format!("{} tiros detectados", shots_seen)}</span> }.into_any() } else { empty_view() }}
                            </div>
                            {if !failed {
                                view! {
                                    <p class="muted small processing-note">
                                        "Los resultados parciales se abrirán automáticamente en cuanto se detecten los primeros tiros; podrás trabajar con ellos mientras el análisis continúa. Los vídeos largos o de mucha calidad se reducen automáticamente para analizarlos antes (el vídeo original se conserva para los clips y la revisión)."
                                    </p>
                                }.into_any()
                            } else { empty_view() }}
                            <ol class="pipeline-run">{stages}</ol>
                            {if failed {
                                view! { <div class="error-box" role="alert" style="margin-top:12px">{detail.clone()}</div> }.into_any()
                            } else { empty_view() }}
                            <div class="calib-actions" style="margin-top:16px">
                                <button type="button" class="btn btn-secondary" on:click=move |_| new_match(s)>
                                    {if failed { "Volver a subir el vídeo" } else { "Cancelar y subir otro vídeo" }}
                                </button>
                                {if !failed {
                                    view! { <span class="muted small">"El análisis se ejecuta en el servidor local; puedes dejarlo en segundo plano."</span> }.into_any()
                                } else { empty_view() }}
                            </div>
                        </div>
                    }.into_any()
                }}
            </main>
            {footer()}
        </div>
    }
    .into_any()
}
