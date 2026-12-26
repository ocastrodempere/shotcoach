use shotcoach_core::match_pipeline::process_match;
use shotcoach_core::pipeline::{process_session, Rim};
use std::time::Instant;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mode = args.get(1).map(|s| s.as_str()).unwrap_or("match");
    match mode {
        "match" => {
            let input = &args[2];
            let out = &args[3];
            let config: serde_json::Value =
                serde_json::from_str(&std::fs::read_to_string(&args[4]).expect("config")).expect("json");
            let t0 = Instant::now();
            let ds = process_match(
                std::path::Path::new(input),
                std::path::Path::new(out),
                &config,
                None,
                None,
            )
            .expect("process_match");
            println!(
                "elapsed={:.2}s shots={} events={} detector={}",
                t0.elapsed().as_secs_f64(),
                ds["meta"]["shots"],
                ds["events"].as_array().map(|a| a.len()).unwrap_or(0),
                ds["meta"]["detector"]
            );
        }
        "session" => {
            let input = &args[2];
            let out = &args[3];
            let rim = args.get(4).and_then(|s| Rim::parse(s));
            let t0 = Instant::now();
            let manifest = process_session(
                std::path::Path::new(input),
                std::path::Path::new(out),
                rim.as_ref(),
                3,
                1280,
                1280,
                0.045,
                None,
            )
            .expect("process_session");
            println!(
                "elapsed={:.2}s counts={} shots={}",
                t0.elapsed().as_secs_f64(),
                manifest["counts"],
                manifest["shots"].as_array().map(|a| a.len()).unwrap_or(0)
            );
        }
        _ => eprintln!("usage: bench match <input> <out> <config.json> | bench session <input> <out> [rim]"),
    }
}
