use serde_json::{json, Value};
use shotcoach_core::actions::{detect_actions, CourtMapper, PersonObs};

const FPS: f64 = 25.0;
const STRIDE: i64 = 1;

struct FlatCam;

impl CourtMapper for FlatCam {
    fn court_at(&mut self, px: f64, py: f64, _height: f64) -> (f64, f64) {
        (px, py)
    }
}

fn obs(x: f64, z: f64, hue: f64) -> PersonObs {
    PersonObs {
        x,
        z,
        hue: Some(hue),
        conf: 0.9,
    }
}

fn build_scenario() -> (Vec<(i64, f64, f64)>, Vec<(i64, Vec<PersonObs>)>, Vec<Value>) {
    let mut ball: Vec<(i64, f64, f64)> = Vec::new();
    let mut persons: Vec<(i64, Vec<PersonObs>)> = Vec::new();
    let n = (7.5 * FPS) as i64;
    for f in 0..n {
        let t = f as f64 / FPS;
        let mut o: Vec<PersonObs> = Vec::new();
        if t < 2.0 {
            let (ax, az) = (0.0, 9.0 - 2.0 * t);
            o.push(obs(ax, az, 10.0));
            o.push(obs(0.8, 7.0, 10.0));
            o.push(obs(0.2, 5.0, 110.0));
            o.push(obs(-3.0, 4.0, 110.0));
            ball.push((f, ax, az));
        } else if t < 2.6 {
            let u = (t - 2.0) / 0.6;
            let bx = if u < 0.5 { 0.0 } else { (u - 0.5) * 2.0 };
            let bz = if u < 0.5 {
                5.0 - 3.4 * (std::f64::consts::PI * u).sin()
            } else {
                1.6 + (u - 0.5) * 4.8
            };
            o.push(obs(0.0, 5.0, 10.0));
            o.push(obs(0.8, 7.0, 10.0));
            o.push(obs(1.0, 4.0, 110.0));
            o.push(obs(-3.0, 4.0, 110.0));
            ball.push((f, bx, bz));
        } else if t < 3.0 {
            let (cx, cz) = (1.0, 4.0);
            o.push(obs(0.0, 5.0, 10.0));
            o.push(obs(0.8, 7.0, 10.0));
            o.push(obs(cx, cz, 110.0));
            o.push(obs(-3.0, 4.0, 110.0));
            ball.push((f, cx, cz));
        } else if t < 4.0 {
            let (cx, cz) = (1.0, 4.0);
            o.push(obs(0.0, 5.0, 10.0));
            o.push(obs(0.8, 7.0, 10.0));
            o.push(obs(cx, cz, 110.0));
            o.push(obs(-3.0, 4.0, 110.0));
            ball.push((f, cx, cz));
        } else if t < 4.6 {
            o.push(obs(0.0, 5.0, 10.0));
            o.push(obs(0.8, 7.0, 10.0));
            o.push(obs(7.0, 6.0, 110.0));
            o.push(obs(-3.0, 4.0, 110.0));
            ball.push((f, 8.2, 6.0));
        } else if t < 5.6 {
            let (dx, dz) = (2.0, 5.0);
            o.push(obs(0.0, 5.0, 10.0));
            o.push(obs(0.8, 7.0, 10.0));
            o.push(obs(7.0, 6.0, 110.0));
            o.push(obs(dx, dz, 110.0));
            ball.push((f, dx, dz));
        } else if t < 6.1 {
            o.push(obs(0.0, 5.0, 10.0));
            o.push(obs(0.8, 7.0, 10.0));
            o.push(obs(2.0, 5.0, 110.0));
            o.push(obs(-3.0, 4.0, 110.0));
            ball.push((f, 0.0, -0.6));
        } else {
            let (ax, az) = (0.0, 6.0);
            o.push(obs(ax, az, 10.0));
            o.push(obs(0.8, 7.0, 10.0));
            o.push(obs(2.0, 5.0, 110.0));
            o.push(obs(-3.0, 4.0, 110.0));
            ball.push((f, ax, az));
        }
        persons.push((f, o));
    }
    let shots = vec![json!({
        "type": "shot",
        "team": "home",
        "outcome": "miss",
        "releaseFrame": (2.0 * FPS) as i64,
        "endFrame": (2.3 * FPS) as i64,
        "courtX": 0.0,
        "courtZ": 5.0,
        "t": 2.0,
    })];
    (ball, persons, shots)
}

fn run() -> Vec<Value> {
    let (ball, persons, shots) = build_scenario();
    let mut cam = FlatCam;
    detect_actions(
        &ball, &persons, &mut cam, &shots, FPS, STRIDE, 600.0, 4, "home", false, 600.0,
    )
}

#[test]
fn detects_attack_and_pick_and_roll() {
    let actions = run();
    let kinds: Vec<&str> = actions
        .iter()
        .map(|a| a["kind"].as_str().unwrap())
        .collect();
    assert!(kinds.contains(&"ataque"));
    assert!(kinds.contains(&"bloqueo_directo"));
    let atk: Vec<&Value> = actions.iter().filter(|a| a["kind"] == "ataque").collect();
    assert!(!atk.is_empty() && atk.iter().all(|a| a["type"] == "action"));
    assert!(atk.iter().any(|a| a["team"] == "home"));
    assert!(atk.iter().any(|a| a["team"] == "away"));
    let blk = actions
        .iter()
        .find(|a| a["kind"] == "bloqueo_directo")
        .unwrap();
    assert_eq!(blk["team"], "home");
    let t = blk["t"].as_f64().unwrap();
    assert!((0.3..=1.6).contains(&t), "t={t}");
}

#[test]
fn detects_sideline_and_baseline_inbounds() {
    let actions = run();
    let bandas: Vec<&Value> = actions.iter().filter(|a| a["kind"] == "banda").collect();
    let fondos: Vec<&Value> = actions.iter().filter(|a| a["kind"] == "fondo").collect();
    assert!(!bandas.is_empty(), "saque de banda no detectado");
    assert!(!fondos.is_empty(), "saque de fondo no detectado");
    let tb = bandas[0]["t"].as_f64().unwrap();
    let tf = fondos[0]["t"].as_f64().unwrap();
    assert!((4.0..=4.7).contains(&tb), "tb={tb}");
    assert!((5.5..=6.2).contains(&tf), "tf={tf}");
    assert_eq!(bandas[0]["detail"], "Saque de banda");
    assert_eq!(fondos[0]["detail"], "Saque de fondo");
}

#[test]
fn detects_rebound_after_miss() {
    let actions = run();
    let reb: Vec<&Value> = actions.iter().filter(|a| a["kind"] == "rebote").collect();
    assert!(!reb.is_empty(), "rebote no detectado");
    assert_eq!(reb[0]["team"], "away");
    assert!(reb[0]["detail"].as_str().unwrap().contains("defensivo"));
    let t = reb[0]["t"].as_f64().unwrap();
    assert!((2.2..=3.2).contains(&t), "t={t}");
}

#[test]
fn events_are_sorted_and_well_formed() {
    let actions = run();
    let mut sorted = actions.clone();
    sorted.sort_by(|a, b| {
        let ta = a["t"].as_f64().unwrap();
        let tb = b["t"].as_f64().unwrap();
        ta.partial_cmp(&tb)
            .unwrap()
            .then_with(|| a["kind"].as_str().unwrap().cmp(b["kind"].as_str().unwrap()))
    });
    assert_eq!(actions, sorted);
    for a in &actions {
        assert_eq!(a["type"], "action");
        let team = a["team"].as_str().unwrap();
        assert!(team == "home" || team == "away");
        assert_eq!(a["player"].as_str().unwrap(), format!("{team}-unassigned"));
        let conf = a["confidence"].as_f64().unwrap();
        assert!((0.0..=1.0).contains(&conf));
        assert!(a["tEnd"].as_f64().unwrap() >= a["t"].as_f64().unwrap());
        assert!(a["q"].as_i64().unwrap() >= 1);
        assert!(a.get("scoreAfter").is_some());
    }
}

#[test]
fn detects_on_ball_defence() {
    let actions = run();
    let def: Vec<&Value> = actions.iter().filter(|a| a["kind"] == "defensa").collect();
    assert!(!def.is_empty(), "defensa al balón no detectada");
    assert_eq!(def[0]["detail"], "Defensa al balón");
    assert_eq!(def[0]["confidence"], 0.45);
    let team = def[0]["team"].as_str().unwrap();
    assert!(team == "home" || team == "away");
    assert!(def[0].get("courtX").is_some() && def[0].get("courtZ").is_some());
}

#[test]
fn no_actions_without_ball() {
    let mut cam = FlatCam;
    let actions = detect_actions(
        &[],
        &[],
        &mut cam,
        &[],
        FPS,
        STRIDE,
        600.0,
        4,
        "home",
        false,
        600.0,
    );
    assert!(actions.is_empty());
}

#[test]
fn ball_only_run_still_produces_possessions() {
    let mut cam = FlatCam;
    let ball: Vec<(i64, f64, f64)> = (0..100)
        .map(|f| (f, (f as f64) * 0.04, 8.0 - (f as f64) * 0.03))
        .collect();
    let actions = detect_actions(
        &ball,
        &[],
        &mut cam,
        &[],
        FPS,
        STRIDE,
        4.0,
        4,
        "home",
        false,
        4.0,
    );
    assert!(!actions.is_empty(), "sin acciones en modo solo balón");
    assert!(actions.iter().any(|a| a["kind"] == "ataque"));
    for a in &actions {
        assert!(a["team"] == "home" || a["team"] == "away");
    }
}
