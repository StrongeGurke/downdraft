//! Native messaging: the browser starts this program as a helper and talks to
//! it through stdin and stdout. The helper passes messages on to the running
//! app and starts it if necessary. No pairing is needed, because browsers only
//! let the extensions named in the manifest do that.

use crate::bridge::{address_file, proof, Address, MAX_BODY};
use downdraft_engine::random_hex;
use serde_json::{json, Value};
use std::{
    io::{Read, Write},
    net::TcpStream,
    path::Path,
    time::{Duration, Instant},
};

pub const HOST: &str = "io.github.strongegurke.downdraft";
pub const FIREFOX_ID: &str = "downdraft@strongegurke.github.io";
/// Follows from the public key in the extension's manifest.
pub const CHROME_ID: &str = "cbpfmiefindkgdbenkjngjljoilpdmea";

/// Firefox passes the manifest and the id of the extension, Chrome its origin.
pub fn is_call(args: &[String]) -> bool {
    args.get(1).is_some_and(|a| a == &chrome_origin()) || args.get(2).is_some_and(|a| a == FIREFOX_ID)
}

fn chrome_origin() -> String {
    format!("chrome-extension://{CHROME_ID}/")
}

pub fn run(data: &Path) {
    keep_handles_private();
    let (mut input, mut output) = (std::io::stdin().lock(), std::io::stdout().lock());
    while let Some(message) = read_message(&mut input) {
        let reply = answer(data, &message).unwrap_or_else(|| json!({ "ok": false }));
        if write_message(&mut output, &reply).is_err() {
            return;
        }
    }
}

fn read_message(input: &mut impl Read) -> Option<Vec<u8>> {
    let mut len = [0; 4];
    input.read_exact(&mut len).ok()?;
    let len = u32::from_ne_bytes(len) as usize;
    if len > MAX_BODY {
        return None;
    }
    let mut body = vec![0; len];
    input.read_exact(&mut body).ok()?;
    Some(body)
}

fn write_message(output: &mut impl Write, v: &Value) -> std::io::Result<()> {
    let body = serde_json::to_vec(v)?;
    output.write_all(&(body.len() as u32).to_ne_bytes())?;
    output.write_all(&body)?;
    output.flush()
}

fn answer(data: &Path, message: &[u8]) -> Option<Value> {
    if let Some(reply) = forward(data, message) {
        return Some(reply);
    }
    let kind = serde_json::from_slice::<Value>(message).ok()?;
    if kind["type"] != "add" {
        // Looking at the popup is no reason to start the app.
        return Some(json!({ "ok": true, "idle": true, "version": env!("CARGO_PKG_VERSION") }));
    }
    start_app()?;
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(20) {
        std::thread::sleep(Duration::from_millis(100));
        if let Some(reply) = forward(data, message) {
            return Some(reply);
        }
    }
    None
}

/// Delivers the message to the app, provided that it is the app.
fn forward(data: &Path, message: &[u8]) -> Option<Value> {
    let address: Address = serde_json::from_slice(&std::fs::read(address_file(data)).ok()?).ok()?;
    let nonce = random_hex(16);
    let hello = request(address.port, "GET /hello", &format!("X-Nonce: {nonce}\r\n"), b"")?;
    if hello != proof(&address.token, &nonce) {
        return None;
    }
    let auth = format!("Authorization: Bearer {}\r\n", address.token);
    serde_json::from_str(&request(address.port, "POST /message", &auth, message)?).ok()
}

fn request(port: u16, line: &str, headers: &str, body: &[u8]) -> Option<String> {
    let to = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    let mut s = TcpStream::connect_timeout(&to, Duration::from_secs(2)).ok()?;
    s.set_read_timeout(Some(Duration::from_secs(10))).ok()?;
    let len = body.len();
    s.write_all(format!("{line} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n{headers}Content-Length: {len}\r\n\r\n").as_bytes())
        .ok()?;
    s.write_all(body).ok()?;
    let mut answer = String::new();
    s.take(1 << 20).read_to_string(&mut answer).ok()?;
    let (head, body) = answer.split_once("\r\n\r\n")?;
    head.starts_with("HTTP/1.1 200").then(|| body.to_owned())
}

#[cfg(windows)]
fn start_app() -> Option<()> {
    use std::{os::windows::process::CommandExt, process::Stdio};
    const DETACHED: u32 = 0x8;
    // Browsers end all processes of a helper together with it.
    const BREAKAWAY: u32 = 0x0100_0000;
    let mut c = std::process::Command::new(std::env::current_exe().ok()?);
    c.arg("--hidden").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    let started = c.creation_flags(DETACHED | BREAKAWAY).spawn().or_else(|_| c.creation_flags(DETACHED).spawn());
    started.ok().map(drop)
}

#[cfg(not(windows))]
fn start_app() -> Option<()> {
    std::process::Command::new(std::env::current_exe().ok()?).arg("--hidden").spawn().ok().map(drop)
}

/// The app must not inherit the pipes to the browser.
#[cfg(windows)]
fn keep_handles_private() {
    use windows_sys::Win32::{
        Foundation::{SetHandleInformation, HANDLE_FLAG_INHERIT},
        System::Console::{GetStdHandle, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE},
    };
    for which in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE] {
        // SAFETY: only changes a flag of our own handles; invalid ones fail.
        unsafe { SetHandleInformation(GetStdHandle(which), HANDLE_FLAG_INHERIT, 0) };
    }
}

#[cfg(not(windows))]
fn keep_handles_private() {}

const BROWSERS: [(&str, &str); 2] =
    [("firefox", r"Software\Mozilla\NativeMessagingHosts"), ("chrome", r"Software\Google\Chrome\NativeMessagingHosts")];

/// Tells the browsers where to find the helper, or takes that back.
#[cfg(windows)]
pub fn register(data: &Path, on: bool) -> std::io::Result<()> {
    let user = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
    for (browser, key) in BROWSERS {
        let key = format!(r"{key}\{HOST}");
        let file = data.join(format!("native-{browser}.json"));
        if on {
            std::fs::write(&file, manifest(browser, &std::env::current_exe()?))?;
            user.create_subkey(key)?.0.set_value("", &file.as_os_str())?;
        } else {
            let _ = user.delete_subkey(key);
            let _ = std::fs::remove_file(file);
        }
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn register(_: &Path, _: bool) -> std::io::Result<()> {
    Ok(())
}

fn manifest(browser: &str, program: &Path) -> String {
    let (key, id) = match browser {
        "firefox" => ("allowed_extensions", FIREFOX_ID.to_owned()),
        _ => ("allowed_origins", chrome_origin()),
    };
    json!({ "name": HOST, "description": "Downdraft", "path": program, "type": "stdio", key: [id] }).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge;

    #[test]
    fn recognizes_browsers() {
        let args = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(is_call(&args(&["d.exe", r"C:\x\native-firefox.json", FIREFOX_ID])));
        assert!(is_call(&args(&["d.exe", &chrome_origin(), "--parent-window=0"])));
        for other in
            [&["d.exe"][..], &["d.exe", "--hidden"], &["d.exe", "chrome-extension://other/"], &["d.exe", "https://x", "y"]]
        {
            assert!(!is_call(&args(other)));
        }
    }

    #[test]
    fn messages_are_framed() {
        let mut wire = Vec::new();
        write_message(&mut wire, &json!({ "a": 1 })).unwrap();
        assert_eq!(read_message(&mut wire.as_slice()).unwrap(), br#"{"a":1}"#);
        assert!(read_message(&mut &wire[..6]).is_none());
        assert!(read_message(&mut &u32::MAX.to_ne_bytes()[..]).is_none());
    }

    #[test]
    fn reaches_the_app_but_not_an_impostor() {
        let dir = std::env::temp_dir().join(format!("dd-native-{}", random_hex(6)));
        std::fs::create_dir(&dir).unwrap();
        let add = br#"{"type":"add","downloads":[{"url":"https://x.example/a"}]}"#;
        assert!(forward(&dir, add).is_none());
        let rt = tokio::runtime::Runtime::new().unwrap();
        let (on_message, got) = bridge::tests::counter();
        let data = dir.clone();
        rt.spawn(async move { bridge::serve(&data, on_message).await });
        let start = Instant::now();
        while !address_file(&dir).exists() && start.elapsed().as_secs() < 5 {
            std::thread::sleep(Duration::from_millis(10));
        }
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(forward(&dir, add).unwrap()["taken"], true);
        // Someone else listens on the port and does not know the token.
        let mut address: Address = serde_json::from_slice(&std::fs::read(address_file(&dir)).unwrap()).unwrap();
        address.token = "old".into();
        std::fs::write(address_file(&dir), serde_json::to_vec(&address).unwrap()).unwrap();
        assert!(forward(&dir, add).is_none());
        assert_eq!(*got.lock().unwrap(), 1);
        rt.shutdown_background();
        std::fs::remove_dir_all(dir).unwrap();
    }
}
