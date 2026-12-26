# rust-migration

Migración del backend de ShotCoach de Python a Rust para optimizar el análisis de partido (velocidad y robustez). El crate vive en `rust/` (`shotcoach`), sin OpenCV ni Python.

## Hecho

- **Vídeo**: `video.rs` con ffprobe/ffmpeg (metadatos, frames muestreados BGR24 por pipe, fotograma JPEG, clips WebM VP8, escritura de vídeo de test).
- **Geometría y cámara**: `geom.rs` (homografía de 4 puntos, cámara pinch-hole con búsqueda de focal por el aro, `court_at`/`project`, zonas, xFG, reloj y cuarto) — puerto de `_Camera` y `match.py`.
- **Detección**: `detect.rs` con detector HSV puro (máscara, componentes, apertura 3x3, seguimiento con fondo adaptativo y `RefTracker`) y detectores ONNX (`BallNet`, `D-FINE`, `YOLOv8n`) vía `ort` con carga dinámica de `libonnxruntime`; híbrido balón+escena en dos hilos; centrífuga de balón con centroide ponderado por saturación (mitad de error que el binario).
- **Cámara móvil**: `camtrack.rs` con FAST-9 + BRIEF rotado + ratio test Hamming + RANSAC/LSQ homografía; cadenas hacia delante y atrás desde el fotograma de referencia con re-anclaje (misma política que el tracker SIFT).
- **Trayectoria y tiros**: `flight.rs` (ventanas de vuelo, LM 7 parámetros, recorte post-aro, clasificación anotado/fallado, tipo de fallo, dedupe) — puerto de las funciones equivalentes de `match.py`.
- **Acciones**: `actions.rs` — puerto de `actions.py` con mejoras: posesiones unidas también a través de pases (un `ataque` por posesión), `defensa` atribuida al equipo defensor y con defensor estable, degradación a solo-balón (ataques, saques, rebotes, pérdidas, pases), asignación de equipos por color con separación mínima y respaldo por anclas de tiro + proximidad, acciones en cámara fija cuando hay detector de personas.
- **Dataset**: `dataset.rs` (`shotcoach.match.v1`, marcador, cuartos, clutch, byKind, notas) y `pipeline.rs` (`process_match` con chunks, parciales atómicas, progreso y dedupe).
- **Servidor**: `server.rs` (axum): `/health`, `/match`, estáticos, `/api/match/upload` multiparte en streaming, estado, `match.json`, vídeo con `Range`, fotograma, clips y export ZIP; CLI en `main.rs` (`serve`, `analyze`).
- **Tests**: unitarios (geometría, zonas, vuelo, acciones, tracker de cámara), e2e sintético (8 tiros, mismos resultados que `tests/test_match_pipeline.py` con intervalos de chunk) y e2e de servidor (subida → estado → match.json → Range → frame → clip → ZIP).

## Pendiente / siguientes pasos

- Validar con grabaciones reales (fija y PTZ): ajustar el tracker de cámara FAST/BRIEF frente a SIFT si hiciera falta, y calibrar umbrales de acciones.
- Migrar la demo de sesión (`/session`, `pipeline.py` / `process_session`) o retirarla cuando deje de usarse.
- Evaluar paralelizar la extracción de características del tracker (rayon/hilos) y el detector HSV por franjas si el vídeo 4K lo pide.
- Borrar el código Python de `src/shotcoach/` cuando la paridad esté validada en campo.
