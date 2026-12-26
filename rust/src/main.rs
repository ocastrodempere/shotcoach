//! ShotCoach CLI: `shotcoach` (serve) or `shotcoach analyze <video> <out> <config.json>`.

use std::path::PathBuf;
use std::sync::Arc;

use shotcoach::config::MatchConfig;
use shotcoach::pipeline::{process_match, Observer};
use shotcoach::server::{serve, AppState};

struct CliObserver;
impl Observer for CliObserver {
    fn progress(&mut self, stage: &str, fraction: f64, detail: &str) {
        eprint!("\r[{stage}] {:>5.1}%  {detail:<45}", fraction * 100.0);
        use std::io::Write;
        let _ = std::io::stderr().flush();
    }
    fn partial(&mut self, _dataset: &serde_json::Value) {}
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let cmd = args.get(1).map(|s| s.as_str()).unwrap_or("serve");
    match cmd {
        "analyze" => {
            if args.len() < 5 {
                eprintln!("Uso: shotcoach analyze <video> <salida> <config.json>");
                std::process::exit(2);
            }
            let video = PathBuf::from(&args[2]);
            let out = PathBuf::from(&args[3]);
            let cfg_text = std::fs::read_to_string(&args[4]).unwrap_or_else(|e| {
                eprintln!("No se pudo leer {}: {e}", args[4]);
                std::process::exit(2);
            });
            let config: MatchConfig = serde_json::from_str(&cfg_text).unwrap_or_else(|e| {
                eprintln!("Configuración inválida: {e}");
                std::process::exit(2);
            });
            let mut obs = CliObserver;
            match process_match(&video, &out, &config, Some(&mut obs)) {
                Ok(ds) => {
                    eprintln!();
                    println!(
                        "match.json listo: {} tiros ({} anotados, {} fallados), {} acciones",
                        ds["meta"]["shots"], ds["meta"]["made"], ds["meta"]["miss"], ds["meta"]["actions"]["count"]
                    );
                }
                Err(e) => {
                    eprintln!("\nError: {e}");
                    std::process::exit(1);
                }
            }
        }
        "serve" | "" => {
            let host = std::env::var("HOST").unwrap_or_else(|_| "0.0.0.0".to_string());
            let port: u16 = std::env::var("PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(8000);
            let data_dir = PathBuf::from(std::env::var("SHOTCOACH_DATA").unwrap_or_else(|_| "data".to_string()));
            let dist_dir = PathBuf::from(std::env::var("SHOTCOACH_DIST").unwrap_or_else(|_| "dist".to_string()));
            let state = Arc::new(AppState { data_dir, dist_dir });
            let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("tokio runtime");
            if let Err(e) = rt.block_on(serve(&host, port, state)) {
                eprintln!("Error del servidor: {e}");
                std::process::exit(1);
            }
        }
        "-h" | "--help" | "help" => {
            println!("ShotCoach (Rust)\n\n  shotcoach [serve]                          inicia el servidor web (HOST, PORT, SHOTCOACH_DATA, SHOTCOACH_DIST)\n  shotcoach analyze <video> <out> <config>   analiza un partido y escribe match.json\n");
        }
        "--version" => println!("shotcoach {}", env!("CARGO_PKG_VERSION")),
        other => {
            eprintln!("Comando desconocido: {other}. Usa --help.");
            std::process::exit(2);
        }
    }
}
