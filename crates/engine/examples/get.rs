//! Minimal command line client: `cargo run --release --example get -- <url> <folder> [connections]`

use downdraft_engine::{Engine, NewDownload, Settings, Status};
use std::time::{Duration, Instant};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [url, dir, rest @ ..] = &args[..] else { return Err("usage: get <url> <folder> [connections]".into()) };
    let dir = std::path::absolute(dir)?;
    let engine = Engine::start(dir.join(".downdraft.json"), dir.clone())?;
    engine.set_settings(Settings { use_category_dirs: false, ..engine.settings() })?;

    let start = Instant::now();
    let connections = rest.first().map(|c| c.parse()).transpose()?;
    let id = engine.add(vec![NewDownload { url: url.clone(), connections, ..Default::default() }], true)?[0];
    let item = loop {
        let item = engine.item(id)?;
        if matches!(item.status, Status::Completed | Status::Failed) {
            break item;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    };
    let secs = start.elapsed().as_secs_f64();
    match item.error {
        Some(e) => return Err(e.message.into()),
        None => println!("{} in {secs:.2} s, {:.1} MB/s", item.file_name, item.downloaded as f64 / secs / 1e6),
    }
    engine.shutdown().await?;
    Ok(())
}
