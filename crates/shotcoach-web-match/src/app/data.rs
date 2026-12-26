use leptos::prelude::*;
use web_sys::*;

use crate::logic::analytics::*;
use crate::logic::export::*;
use crate::logic::pdf::build_match_report_pdf;
use super::*;

pub(crate) const SHOT_SCHEMA: [(&str, &str); 6] = [
    ("Identificación", "id, cuarto, reloj del cuarto, tiempo del partido (s)"),
    (
        "Contexto",
        "equipo, jugador, resultado (anotado/fallado), puntos (1/2/3), tipo (T2/T3/TL), zona (11 zonas + TL), tipo de jugada, asistencia, tapón, tipo de fallo, reloj de posesión, transición, 2ª oportunidad, tras pérdida, clutch",
    ),
    (
        "Posición",
        "coordenadas de pista en metros (courtX, courtZ), coordenadas normalizadas (u, v), distancia al aro (m), objetivo del tiro, marcador tras el tiro",
    ),
    (
        "Parábola",
        "altura de salida (m), apex (m), distancia del apex (m), ángulo de entrada (°), ángulo de salida (°), tiempo de vuelo (s), tipo de arco, curva muestreada (x, y) en metros",
    ),
    ("Calidad de tiro", "xFG del tiro (%), puntos sobre lo esperado, confianza del ajuste"),
    (
        "Acciones (cámara móvil)",
        "tipo (ataque, bloqueo directo/indirecto, banda, fondo, corte, pase, rebote, pérdida), detalle, equipo, inicio y fin (s), confianza, posición en pista",
    ),
];

pub(crate) const PIPELINE_DESC: [(&str, &str); 6] = [
    (
        "Escaneo del vídeo",
        "Detección del balón (modelo PTZ entrenado con esta cámara, D-FINE de baloncesto, YOLOv8n o color HSV) y, con cámara móvil PTZ, seguimiento del encuadre por homografía sobre el parqué (SIFT + RANSAC) para llevar cada fotograma al de referencia.",
    ),
    (
        "Segmentación de vuelos",
        "Los puntos del balón se agrupan en vuelos y se ajusta la parábola de cada uno; pases y botes se descartan.",
    ),
    (
        "Clasificación de tiros",
        "Reconstrucción 3D del vuelo con la cámara calibrada: anotado o fallado por geometría balón-aro y tipo de fallo.",
    ),
    (
        "Posición y métricas",
        "Homografía de la pintura, altura de salida, distancia, zona, ángulo de entrada, tiempo de vuelo y xFG.",
    ),
    (
        "Acciones",
        "Con cámara móvil se siguen también los jugadores (D-FINE persona) y se detectan ataques, bloqueos directos e indirectos, saques de banda y de fondo, cortes, pases, rebotes y pérdidas.",
    ),
    (
        "Generación del dataset",
        "Eventos de tiro y de acción, marcador, cuartos y match.json listo para la interfaz, la revisión y la exportación.",
    ),
];

pub(crate) fn data_tab(s: AppState) -> AnyView {
    view! { {move || data_body(s)} }.into_any()
}

pub(crate) fn data_body(s: AppState) -> AnyView {
    let Some(ds) = s.dataset.get() else {
        return empty_view();
    };
    let m = &ds.match_data;
    let events = &ds.events;
    let slug = slugify(&m.id);
    let full = build_full_export(m, events, &iso_now());
    let json = serde_json::to_string_pretty(&full).unwrap_or_default();
    let shots_csv = shots_to_csv(events, m);
    let events_csv = events_to_csv(events, m);
    let box_csv = box_score_to_csv(events, m);
    let shots_count = events.iter().filter(|e| e.is_shot()).count();
    let pdf = build_match_report_pdf(m, events, Some(&ds.meta), &today_es());
    let pdf_kb = (pdf.content.len() as f64 / 1024.0).round() as i64;
    let kb = |text: &str| (text.len() as f64 / 1024.0).round() as i64;
    let rows = |text: &str| text.lines().count().saturating_sub(1);
    let exports: Vec<ExportItem> = vec![
        ExportItem {
            id: "pdf".into(),
            title: "Informe del partido".into(),
            format: "PDF".into(),
            filename: pdf.filename,
            mime: "application/pdf".into(),
            content: String::new(),
            bytes: Some(pdf.content),
            desc: "Informe listo para imprimir o compartir: marcador, parciales, comparativa de equipos, mejores jugadores, mapa de tiro a pista completa, zonas, perfil, box score, listado de tiros y notas.".into(),
            meta: format!("{} KB, A4", pdf_kb),
        },
        ExportItem {
            id: "json".into(),
            title: "Partido completo".into(),
            format: "JSON".into(),
            filename: format!("{}.json", slug),
            mime: "application/json".into(),
            content: json.clone(),
            bytes: None,
            desc: format!(
                "Partido, {} eventos, {} tiros con parábola muestreada, estadísticas de equipo y jugador, zonas, cuartos, rachas, momentum y resumen.",
                events.len(),
                shots_count
            ),
            meta: format!("{} KB, esquema {}", kb(&json), shotcoach_version::MATCH_SCHEMA),
        },
        ExportItem {
            id: "shots".into(),
            title: "Tiros con parábola".into(),
            format: "CSV".into(),
            filename: format!("{}-tiros.csv", slug),
            mime: "text/csv".into(),
            content: shots_csv.clone(),
            bytes: None,
            desc: "Una fila por tiro: contexto, resultado, zona, coordenadas, distancia, tipo de jugada, asistencia, tapón, xFG y métricas de la parábola.".into(),
            meta: format!("{} filas, 31 columnas", rows(&shots_csv)),
        },
        ExportItem {
            id: "events".into(),
            title: "Jugadas (play-by-play)".into(),
            format: "CSV".into(),
            filename: format!("{}-jugadas.csv", slug),
            mime: "text/csv".into(),
            content: events_csv.clone(),
            bytes: None,
            desc: "Una fila por evento: tiros (y las jugadas que se añadan en la revisión), con el marcador resultante.".into(),
            meta: format!("{} filas, 10 columnas", rows(&events_csv)),
        },
        ExportItem {
            id: "box".into(),
            title: "Box score por jugador".into(),
            format: "CSV".into(),
            filename: format!("{}-boxscore.csv", slug),
            mime: "text/csv".into(),
            content: box_csv.clone(),
            bytes: None,
            desc: "Una fila por jugador: minutos, puntos, TC, T2, T3, TL, rebotes, asistencias, robos, tapones, pérdidas, faltas, ±, racha y xFG.".into(),
            meta: format!("{} filas, 25 columnas", rows(&box_csv)),
        },
    ];
    let players_count = m.teams.home.roster.len() + m.teams.away.roster.len();

    let export_cards = exports
        .iter()
        .map(|item| {
            let item_preview = item.clone();
            let dl_name = item.filename.clone();
            let dl_content = item.content.clone();
            let dl_bytes = item.bytes.clone();
            let dl_mime = item.mime.clone();
            let preview_label = if item.bytes.is_some() { "Vista previa" } else { "Ver datos" };
            view! {
                <div class="card pad export-card">
                    <div class="export-top">
                        <span class="format-badge">{item.format.clone()}</span>
                        <span class="muted small">{item.meta.clone()}</span>
                    </div>
                    <h3>{item.title.clone()}</h3>
                    <p class="muted small">{item.desc.clone()}</p>
                    <div class="export-actions">
                        <button type="button" class="btn btn-secondary btn-sm" on:click=move |_| s.export_item.set(Some(item_preview.clone()))>
                            {preview_label}
                        </button>
                        <button
                            type="button"
                            class="btn btn-primary btn-sm"
                            on:click=move |_| {
                                let ok = match &dl_bytes {
                                    Some(bytes) => download_bytes(&dl_name, bytes, &dl_mime),
                                    None => download_text(&dl_name, &dl_content, &dl_mime),
                                };
                                let _ = ok;
                            }
                        >"Descargar"</button>
                    </div>
                </div>
            }
        })
        .collect_view();

    let schema_rows = SHOT_SCHEMA
        .iter()
        .map(|(group, fields)| {
            view! {
                <div class="schema-row">
                    <b>{*group}</b>
                    <span class="muted small">{*fields}</span>
                </div>
            }
        })
        .collect_view();
    let pipeline_rows = PIPELINE_DESC
        .iter()
        .enumerate()
        .map(|(i, (title, desc))| {
            view! {
                <li>
                    <span class="stage-num">{format!("{}", i + 1)}</span>
                    <span>
                        <b>{*title}</b>
                        <span class="muted small block">{*desc}</span>
                    </span>
                </li>
            }
        })
        .collect_view();

    view! {
        <div class="stack">
            <div class="card hero-card">
                <div>
                    <h3>"Extrae todos los datos del partido"</h3>
                    <p class="muted">
                        "Todo lo que se ve en el análisis sale de un único dataset: descárgalo en PDF para compartirlo, o en JSON y CSV para llevarlo a tu hoja de cálculo, a tu base de datos o a otra herramienta."
                    </p>
                    <div class="chip-row">
                        {chip("brand", format!("{} tiros", shots_count))}
                        {chip("brand", format!("{} eventos", events.len()))}
                        {chip("brand", format!("{} jugadores", players_count))}
                        {chip("brand", "12 zonas")}
                        {chip("brand", "Parábolas muestreadas")}
                        {chip("brand", "Rachas y momentum")}
                    </div>
                </div>
            </div>

            <div class="export-grid">{export_cards}</div>

            <div class="two-col">
                <div class="card pad">
                    <div class="card-head">
                        <h3>"Qué se extrae de cada tiro"</h3>
                        <span class="muted small">"Esquema de datos"</span>
                    </div>
                    <div class="schema-list">{schema_rows}</div>
                </div>
                <div class="card pad">
                    <div class="card-head">
                        <h3>"Del vídeo a los datos"</h3>
                        <span class="muted small">"Pipeline de extracción"</span>
                    </div>
                    <ol class="pipeline-list">{pipeline_rows}</ol>
                </div>
            </div>

            <div class="note-card">
                <p class="small">
                    <b>"Datos extraídos del vídeo subido."</b>
                    " Solo se infieren tiros a partir del vuelo del balón y su geometría respecto al aro calibrado. El equipo, el jugador, el tipo de jugada y los tiros libres se asignan en la revisión; no se inventan rebotes, faltas ni pérdidas. La altura de salida se estima con la cámara reconstruida a partir de las 4 esquinas de la pintura."
                </p>
            </div>
        </div>
    }
    .into_any()
}
