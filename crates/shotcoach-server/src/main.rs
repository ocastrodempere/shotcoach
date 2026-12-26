use shotcoach_server::{serve, AppState};

fn main() {
    let state = AppState::from_env();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("tokio runtime");
    if let Err(e) = rt.block_on(serve(state)) {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}
