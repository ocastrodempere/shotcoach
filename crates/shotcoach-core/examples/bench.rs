use shotcoach_core::match_pipeline::process_match;
use std::time::Instant;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mode = args.get(1).map(|s| s.as_str()).unwrap_or("match");
    match mode {
        "match" => {
            let input = &args[2];
            let out = &args[3];
            let config: serde_json::Value =
                serde_json::from_str(&std::fs::read_to_string(&args[4]).expect("config"))
                    .expect("json");
            let t0 = Instant::now();
            let ds = process_match(
                std::path::Path::new(input),
                std::path::Path::new(out),
                &config,
                None,
                None,
            )
            .expect("process_match");
            let elapsed = t0.elapsed().as_secs_f64();
            if let Some(seconds) = ds["meta"]["video"]["durationS"]
                .as_f64()
                .filter(|s| *s > 0.0)
            {
                println!("seconds_per_video_minute={:.2}", 60.0 * elapsed / seconds);
            }
            println!(
                "elapsed={:.2}s shots={} events={} detector={}",
                elapsed,
                ds["meta"]["shots"],
                ds["events"].as_array().map(|a| a.len()).unwrap_or(0),
                ds["meta"]["detector"]
            );
        }
        _ => eprintln!("usage: bench match <input> <out> <config.json>"),
    }
}
