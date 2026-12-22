//! How an agent's requests reach a running app: a socket only this computer
//! can reach, opened only while agents are allowed.
//!
//! The port and a secret made for this run are written beside the settings, in
//! a folder only the user (and administrators) can read. A request without the
//! secret is turned away.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::time::Duration;

use serde_json::{Value, json};

const FILE: &str = "agent.json";
/// Far more than any document.
const LARGEST: u64 = 64 << 20;
const PATIENCE: Duration = Duration::from_secs(20);

/// Something an agent asked, waiting for the app to do it.
pub struct Request {
    pub tool: String,
    pub args: Value,
    pub who: String,
    taken: Arc<AtomicBool>,
    reply: Sender<Result<Value, String>>,
}

impl Request {
    /// Do it and answer, unless whoever asked has given up.
    pub fn serve(self, act: impl FnOnce(&str, &Value, &str) -> Result<Value, String>) {
        if !self.taken.swap(true, Ordering::SeqCst) {
            let _ = self.reply.send(act(&self.tool, &self.args, &self.who));
        }
    }
}

type Deliver = dyn Fn(Request) + Send + Sync;

pub struct Server {
    address: SocketAddr,
    token: String,
    file: PathBuf,
    stop: Arc<AtomicBool>,
}

impl Server {
    /// Listen, and say where in `folder`. `deliver` gets each request on a
    /// thread of its own.
    pub fn start(folder: &Path, deliver: impl Fn(Request) + Send + Sync + 'static) -> io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let address = listener.local_addr()?;
        let token = secret()?;
        let stop = Arc::new(AtomicBool::new(false));
        let server = Self { address, token: token.clone(), file: folder.join(FILE), stop: stop.clone() };
        server.announce()?;
        let deliver: Arc<Deliver> = Arc::new(deliver);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                if stop.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(stream) = stream else { continue };
                let (token, deliver, stop) = (token.clone(), deliver.clone(), stop.clone());
                std::thread::spawn(move || answer(stream, &token, &stop, &*deliver));
            }
        });
        Ok(server)
    }

    /// Write where to find this app. The last to do so is the one agents reach.
    pub fn announce(&self) -> io::Result<()> {
        if let Some(folder) = self.file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let found = json!({ "port": self.address.port(), "token": self.token });
        std::fs::write(&self.file, found.to_string())
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // Wake the listener so that it ends.
        let _ = TcpStream::connect(self.address);
        // Another window's announcement stays.
        if std::fs::read_to_string(&self.file).is_ok_and(|s| s.contains(&self.token)) {
            let _ = std::fs::remove_file(&self.file);
        }
    }
}

fn answer(stream: TcpStream, token: &str, stop: &AtomicBool, deliver: &Deliver) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let mut line = String::new();
    if BufReader::new((&stream).take(LARGEST)).read_line(&mut line).is_err() {
        return;
    }
    let Ok(mut asked) = serde_json::from_str::<Value>(&line) else { return };
    // Without the secret, not a word.
    if asked["token"].as_str() != Some(token) || stop.load(Ordering::SeqCst) {
        return;
    }
    let (reply, result) = channel();
    let taken = Arc::new(AtomicBool::new(false));
    let text = |v: &Value| v.as_str().unwrap_or_default().to_owned();
    deliver(Request {
        tool: text(&asked["tool"]),
        who: text(&asked["who"]),
        args: asked["args"].take(),
        taken: taken.clone(),
        reply,
    });
    let result = result.recv_timeout(PATIENCE).or_else(|_| {
        // Not started yet: make sure it never is. Otherwise wait for it.
        if taken.swap(true, Ordering::SeqCst) {
            result.recv()
        } else {
            Ok(Err("MarkDown is busy, perhaps with a question on screen. Nothing was done.".into()))
        }
    });
    let Ok(result) = result else { return };
    let said = match result {
        Ok(ok) => json!({ "ok": ok }),
        Err(error) => json!({ "error": error }),
    };
    let _ = writeln!(&stream, "{said}");
}

/// Ask the running app to do something.
pub fn call(folder: &Path, tool: &str, args: &Value, who: &str) -> Result<Value, String> {
    let off = "MarkDown is not running, or agents are not allowed. Ask the user to open it \
               and turn on View > Allow Agents.";
    let found = std::fs::read_to_string(folder.join(FILE)).map_err(|_| off)?;
    let found: Value = serde_json::from_str(&found).map_err(|_| off)?;
    let port = found["port"].as_u64().and_then(|p| u16::try_from(p).ok()).ok_or(off)?;
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let stream = TcpStream::connect_timeout(&address, Duration::from_secs(2)).map_err(|_| off)?;
    let asked = json!({ "token": found["token"], "tool": tool, "args": args, "who": who });
    writeln!(&stream, "{asked}").map_err(|_| off)?;
    let mut line = String::new();
    let _ = stream.set_read_timeout(Some(PATIENCE * 3));
    BufReader::new(&stream).read_line(&mut line).map_err(|e| format!("No answer: {e}"))?;
    let mut said: Value = serde_json::from_str(&line).map_err(|_| off)?;
    match said["error"].as_str() {
        Some(error) => Err(error.to_owned()),
        None => Ok(said["ok"].take()),
    }
}

/// Thirty-two bytes from Windows' random source, as hex.
fn secret() -> io::Result<String> {
    use windows::Win32::Security::Cryptography::{
        BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom,
    };
    let mut bytes = [0u8; 32];
    // SAFETY: fills the buffer it is given.
    unsafe { BCryptGenRandom(None, &mut bytes, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }
        .ok()
        .map_err(io::Error::other)?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}
