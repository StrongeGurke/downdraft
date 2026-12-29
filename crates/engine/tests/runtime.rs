//! UI toolkits call the engine from threads without a Tokio runtime.

mod common;

use downdraft_engine::*;

#[test]
fn can_be_driven_from_outside_the_runtime() {
    let dir = tempfile::tempdir().unwrap();
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (engine, server) = rt.block_on(async {
        (Engine::start(dir.path().join("s.json"), dir.path().join("dl")).unwrap(), common::Server::start().await)
    });
    engine.set_settings(Settings { use_system_proxy: false, scan: ScanMode::Off, ..engine.settings() }).unwrap();
    let url = server.put("/a.bin", common::Page::new(common::sample(10)));
    engine.add(vec![NewDownload { url, ..Default::default() }], true).unwrap();
    let start = std::time::Instant::now();
    while engine.items()[0].status != Status::Completed {
        assert!(start.elapsed().as_secs() < 10, "{:?}", engine.items());
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}
