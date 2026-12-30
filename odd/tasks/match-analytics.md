# match-analytics

Plan para extraer todos los datos de un partido (tiros con parábola, porcentajes, rachas, marcador, box score y export) y visualizarlos en un dashboard interactivo. La especificación ejecutable es la app de partido del repositorio (`src/match/`: pestañas Partido, Mapa de tiro, Porcentajes, Rachas, Jugadas y Datos, con export JSON/CSV/PDF). La demo HTML autocontenida (`demo-partido.html`) que originó el plan no está versionada en este repositorio.

## Objetivo

Convertir la grabación de un partido (40 min FIBA, cámara fija o feed de programa) en un dataset completo y visualizable. Extiende ShotCoach de «sesión de tiro» a «partido», reutilizando el pipeline de detección, vuelos, parábola, clasificación y mapa de tiro que ya existe.

## Qué datos se extraen

- **Tiros**: cuarto, reloj, tiempo, equipo, jugador, resultado, puntos (1/2/3), tipo (T2/T3/TL), zona (11 zonas del mapa + TL), coordenadas de pista (u, v), distancia al aro (m), tipo de jugada, asistencia, tapón, tipo de fallo, reloj de posesión, flags (transición, 2ª oportunidad, tras pérdida, clutch) y marcador tras el tiro.
- **Parábola**: altura de salida, apex (altura y distancia), ángulo de entrada, ángulo de salida, tiempo de vuelo, tipo de arco y curva muestreada (x, y) en metros.
- **Marcador y posesiones**: parciales por cuarto, cambios de liderato, empates, mayor ventaja, posesiones estimadas, ritmo, rating ofensivo/defensivo, PPP y clutch (últimos 5 min con margen ≤ 5).
- **Porcentajes**: TC%, T2%, T3%, TL%, eFG% y TS% por equipo, jugador, cuarto, zona, distancia y tipo de jugada; xFG y puntos sobre lo esperado.
- **Rachas**: parciales de 6+ puntos sin respuesta, rachas de aciertos por equipo y jugador, sequías, cambios de liderato y momentum.
- **Box score y eventos**: minutos, puntos, TC, T2, T3, TL, rebotes (of/def), asistencias, robos, tapones, pérdidas, faltas, ±, mejor racha y xFG; rebotes, pérdidas, faltas, tiempos muertos y cambios en el play-by-play.
- **Export**: JSON completo (`shotcoach.match.v1`) y CSV de tiros (31 columnas), jugadas (10 columnas) y box score (25 columnas).

## Pipeline (6 etapas)

| Etapa | Qué hace | Reutiliza / a construir |
| --- | --- | --- |
| 1 · Ingesta y calibración | Subida, cuartos, homografía de 4 puntos a 15 × 28 m FIBA, aros, reloj/marcador (OCR o manual) | `server.py` (jobs), `cameraGuidance.ts` (aro). Nuevo: homografía, reloj, cuartos |
| 2 · Detección y tracking | Balón frame a frame (ONNX + tracker), equipo por color, jugador por dorsal OCR o asistido | `YoloBallDetector`, `_scan_points`, `shotDetection.ts`. Nuevo: jugadores y dorsales |
| 3 · Segmentación de vuelos | Recorte salida → aro y filtro de trayectorias | `_flight_subruns`, `_is_flight`, `LiveShotTracker` |
| 4 · Clasificación y parábola | Anotado/fallado por geometría balón-aro; parábola cuadrática, apex, ángulos, vuelo; zona, T2/T3/TL y xFG | `analyse_flight`, `classify_shot`, `analyseTrack`, `shotMap.ts` |
| 5 · Reconstrucción del partido | Eventos, marcador, posesiones, rebotes, faltas, pérdidas, cambios, minutos, ± y revisión asistida | Nuevo: modelo de eventos y pantalla de revisión. Base: `sessionModes.ts` |
| 6 · Analítica y visualización | Porcentajes, zonas, rachas, momentum, box score, replay animado, mapa de tiro y export | La demo implementa esta capa completa y sirve de especificación |

## Modelo de datos

`match` (equipos, plantillas, cuartos, marcador final) + `events[]` cronológicos (`shot`, `rebound`, `turnover`, `foul`, `timeout`, `sub`, `period`). Cada `shot` guarda contexto, posición, `parabola` y `flags`; el resto (porcentajes, rachas, box score, momentum) se deriva en tiempo de lectura. Esquema completo en el export JSON de la demo.

## Roadmap

- **Fase 0 · Hecho**: demo interactiva y especificación ejecutable (replay con parábolas, mapa de tiro, porcentajes, rachas, jugadas, datos y export).
- **Fase 1 · 2–3 semanas**: MVP sobre vídeo real con cámara fija y un aro: calibración, tiros + parábolas, marcador, porcentajes globales y por zona, rachas básicas, export JSON y revisión manual. Hecho: partido de 40 min procesado en ≤ 10 min y tiros validados por el coach.
- **Fase 2 · 3–4 semanas**: partido completo en la web app: dos aros, cuatro cuartos, jugadores, play-by-play completo, minutos y ±, box score, mapa de tiro y replay con corrección asistida.
- **Fase 3 · 4–6 semanas**: posesiones y ratings, tipo de jugada, asistencias automáticas, clutch, comparativas multi-partido e informes PNG/PDF.
- **Fase 4 · Exploratorio**: tiempo real en el pabellón (edge), marcador oficial y estadísticas en vivo.

## Calidad y riesgos

- Metas: recall de tiros ≥ 95%, anotado/fallado ≥ 97%, ángulo de entrada ± 3°, jugador ≥ 90% con corrección, proceso ≤ 10 min por partido en CPU.
- Decisiones técnicas: vídeo fijo elevado 1080p25 con los dos aros visibles; homografía validada con la línea de 3 y el tiro libre; muestreo 3–5 fps + refinado alrededor de cada vuelo; procesado local con los jobs actuales.
- Riesgos: oclusiones (tracker con predicción + revisión), cortes de plano en feed de programa (detectar y limitar a planos fijos), reloj no visible (sincronización manual), rebotes/robos ambiguos (confirmación rápida).
- Dependencia principal: la calidad de la cámara. Antes de cerrar la Fase 1, grabar un partido de prueba con la cámara definitiva.

## Decisiones a cerrar

1. Grabación: ¿cámara fija propia o feed de programa?
2. MVP: ¿un aro o los dos?
3. Jugadores: ¿dorsal OCR o asignación manual asistida?
4. Reloj y cuartos: ¿videomarcador o sincronización manual?
5. Procesado: ¿portátil del club en local o nube?

## Demo

La demo original (`demo-partido.html`) no se conserva en el repositorio; sus 6 vistas se implementaron en `src/match/` (Partido, Mapa de tiro, Porcentajes, Rachas, Jugadas, Datos), con replay 3D con parábolas animadas, ficha del tiro en 3D, filtros y export JSON/CSV/PDF. Los tests sintéticos de `tests/test_match_*.py` generan el partido simulado con semilla fija.
