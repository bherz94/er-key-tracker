//! The pop-out: the tracker as a web page served by the DLL, for a second monitor or
//! an OBS Browser Source. Listens on 127.0.0.1 only, so nothing outside this PC can
//! reach it.
//!
//! Routes:
//! - `/`: the page (`popout.html`). Panels and their options are chosen in the page
//!   and kept in the browser's localStorage.
//! - `/state.json?spoilers=off|hints|full&reach=0|1`: the view, computed per request
//!   at the spoiler level the page asks for. The default is `off`, which never names
//!   what is where.
//! - `/icons/<config>.png`: icons from the cache. Only known item names are accepted.

use er_tracker_core::items::{KeyGroup, KEY_ITEMS};
use er_tracker_core::{Seed, Snapshot, SpoilerLevel, Status};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

const PAGE: &str = include_str!("popout.html");

#[derive(Clone)]
pub struct Found {
    pub config: &'static str,
    pub name: String,
    pub region: Option<String>,
    pub at: SystemTime,
}

#[derive(Default)]
struct Shared {
    seed: Option<Arc<Seed>>,
    snapshot: Option<Snapshot>,
    history: Vec<Found>,
    show_dlc: bool,
}

#[derive(Clone)]
pub struct Popout {
    shared: Arc<Mutex<Shared>>,
}

impl Popout {
    pub fn start(port: u16, icon_dir: PathBuf) -> Popout {
        let shared = Arc::new(Mutex::new(Shared::default()));
        let s = shared.clone();
        std::thread::spawn(move || {
            let listener = match TcpListener::bind(("127.0.0.1", port)) {
                Ok(l) => l,
                Err(e) => {
                    crate::log(&format!("pop-out: could not listen on port {port}: {e}"));
                    return;
                }
            };
            crate::log(&format!("pop-out: http://localhost:{port}"));
            for stream in listener.incoming().flatten() {
                let s = s.clone();
                let icon_dir = icon_dir.clone();
                std::thread::spawn(move || {
                    let _ = serve(stream, &s, &icon_dir);
                });
            }
        });
        Popout { shared }
    }

    /// Called whenever the overlay's state changes.
    pub fn update(&self, seed: &Arc<Seed>, snapshot: Option<&Snapshot>, history: &[Found], show_dlc: bool) {
        if let Ok(mut s) = self.shared.lock() {
            s.seed = Some(seed.clone());
            s.snapshot = snapshot.cloned();
            s.history = history.to_vec();
            s.show_dlc = show_dlc;
        }
    }
}

fn unix(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn query<'a>(q: &'a str, key: &str) -> Option<&'a str> {
    q.split('&').find_map(|kv| kv.strip_prefix(key).and_then(|r| r.strip_prefix('=')))
}

fn state_json(shared: &Mutex<Shared>, q: &str) -> Value {
    let (seed, snapshot, history, show_dlc) = match shared.lock() {
        Ok(s) => match &s.seed {
            Some(seed) => (seed.clone(), s.snapshot.clone(), s.history.clone(), s.show_dlc),
            None => return json!({ "status": "loading" }),
        },
        Err(_) => return json!({ "status": "loading" }),
    };
    let level = match query(q, "spoilers") {
        Some("full") => SpoilerLevel::Full,
        Some("hints") => SpoilerLevel::AreaHints,
        _ => SpoilerLevel::LogicOnly,
    };
    let reach = query(q, "reach") == Some("1");
    let in_game = snapshot.is_some();
    let view = seed.view(&snapshot.unwrap_or_default(), level);

    let keys: Vec<Value> = view
        .keys
        .iter()
        .filter(|k| show_dlc || k.def.group != KeyGroup::Dlc)
        .map(|k| {
            // Hints only above "off": at logic-only every item says "any important location".
            let hints: Vec<Value> = if level == SpoilerLevel::LogicOnly || k.status == Status::Owned {
                Vec::new()
            } else {
                k.locations
                    .iter()
                    .map(|l| {
                        json!({
                            "title": l.title,
                            "detail": l.detail,
                            "remaining": l.remaining,
                            "reachable": reach && l.reachable,
                            "blocker": if reach { l.blocker.as_str() } else { "" },
                        })
                    })
                    .collect()
            };
            json!({
                "config": k.def.config,
                "name": k.def.name,
                "group": match k.def.group { KeyGroup::GreatRune => "rune", KeyGroup::Base => "key", KeyGroup::Dlc => "dlc" },
                "owned": k.owned,
                "copies": k.copies,
                "have": k.status == Status::Owned,
                "reachable": reach && k.status == Status::Reachable,
                "hints": hints,
            })
        })
        .collect();
    let regions: Vec<Value> = view
        .regions
        .iter()
        .map(|r| {
            json!({
                "name": r.name,
                "total": r.total,
                "checked": r.checked,
                "open": if reach { r.open } else { 0 },
                "locked_by": if reach { r.locked_by.clone() } else { Vec::new() },
                "locations": r.locations.iter().map(|l| json!({
                    "label": l.label,
                    "checked": l.checked,
                    "reachable": !reach || l.reachable,
                    "stock": l.stock.as_ref().map(|st| st.iter().map(|it| json!({
                        "name": it.name,
                        "bought": it.bought,
                        "key": it.key,
                    })).collect::<Vec<_>>()),
                })).collect::<Vec<_>>(),
            })
        })
        .collect();
    let history: Vec<Value> = history
        .iter()
        .rev()
        .map(|f| json!({ "config": f.config, "name": f.name, "region": f.region, "at": unix(f.at) }))
        .collect();
    json!({
        "status": if in_game { "live" } else { "waiting" },
        "seed": view.seed,
        "runes_owned": view.runes_owned,
        "runes_needed": view.runes_needed,
        "current_region": view.current_region,
        "gates": view.gates.iter().map(|g| json!({ "label": g.label, "open": g.open, "detail": g.detail })).collect::<Vec<_>>(),
        "keys": keys,
        "regions": regions,
        "history": history,
    })
}

fn serve(mut stream: TcpStream, shared: &Mutex<Shared>, icon_dir: &Path) -> std::io::Result<()> {
    stream.set_read_timeout(Some(std::time::Duration::from_secs(5)))?;
    let mut line = String::new();
    BufReader::new(&stream).read_line(&mut line)?;
    let target = line.split_whitespace().nth(1).unwrap_or("/");
    let (path, q) = target.split_once('?').unwrap_or((target, ""));

    let (status, ctype, body): (&str, &str, Vec<u8>) = if path == "/" || path == "/index.html" {
        ("200 OK", "text/html; charset=utf-8", PAGE.as_bytes().to_vec())
    } else if path == "/state.json" {
        ("200 OK", "application/json", state_json(shared, q).to_string().into_bytes())
    } else if let Some(name) = path.strip_prefix("/icons/").and_then(|p| p.strip_suffix(".png")) {
        // Only known item names: never a path from the request.
        match KEY_ITEMS.iter().find(|k| k.config == name).and_then(|k| std::fs::read(icon_dir.join(format!("{}.png", k.config))).ok()) {
            Some(png) => ("200 OK", "image/png", png),
            None => ("404 Not Found", "text/plain", b"no icon".to_vec()),
        }
    } else {
        ("404 Not Found", "text/plain", b"not found".to_vec())
    };
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes())?;
    stream.write_all(&body)?;
    stream.flush()
}
