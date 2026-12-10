//! Key item icons, taken from the player's own game files.
//!
//! The first time, the game task records each key item's icon ID from
//! EquipParamGoods (`set_icon_ids`), and a background thread pulls those icons out of
//! the game archives. They are cached as PNGs in `er_key_tracker_icons/` next to the
//! DLL, so later sessions (and the debug-file mode) load them straight away.

use er_archive::{greyed, read_png, write_png, Image};
use er_tracker_core::items::KEY_ITEMS;
use hudhook::imgui::TextureId;
use hudhook::RenderContext;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

const ICON_SIZE: u32 = 96;

static ICON_IDS: OnceLock<HashMap<&'static str, u16>> = OnceLock::new();

/// Called from the game task once params are loaded: key item config name -> icon ID.
pub fn set_icon_ids(ids: HashMap<&'static str, u16>) {
    let _ = ICON_IDS.set(ids);
}

/// The goods ID whose icon represents a key item. For Great Runes that's the restored
/// one, which is the brighter icon.
pub fn icon_goods(def: &er_tracker_core::items::KeyItemDef) -> u32 {
    *def.goods.last().unwrap_or(&0)
}

pub struct Icon {
    pub color: TextureId,
    pub grey: TextureId,
}

pub struct Icons {
    rx: Mutex<Receiver<(&'static str, Image)>>,
    status: std::sync::Arc<Mutex<String>>,
    pub loaded: HashMap<&'static str, Icon>,
}

impl Icons {
    pub fn start(cache: PathBuf, game_dir: PathBuf, randomizer_exe: PathBuf) -> Icons {
        let (tx, rx) = channel();
        let status = std::sync::Arc::new(Mutex::new("loading icons".to_string()));
        let st = status.clone();
        std::thread::spawn(move || {
            let msg = match load(&cache, &game_dir, &randomizer_exe, &tx) {
                Ok(m) => m,
                Err(e) => format!("icons unavailable: {e:#}"),
            };
            crate::log(&msg);
            if let Ok(mut s) = st.lock() {
                *s = msg;
            }
        });
        Icons { rx: Mutex::new(rx), status, loaded: HashMap::new() }
    }

    pub fn status(&self) -> String {
        self.status.lock().map(|s| s.clone()).unwrap_or_default()
    }

    /// Uploads icons that finished loading. Call from `before_render`.
    pub fn upload(&mut self, ctx: &mut dyn RenderContext) {
        let ready: Vec<_> = match self.rx.lock() {
            Ok(rx) => rx.try_iter().collect(),
            Err(_) => return,
        };
        for (config, img) in ready {
            let grey = greyed(&img);
            let color = ctx.load_texture(&img.rgba, img.width, img.height);
            let grey = ctx.load_texture(&grey.rgba, grey.width, grey.height);
            match (color, grey) {
                (Ok(color), Ok(grey)) => {
                    self.loaded.insert(config, Icon { color, grey });
                }
                (Err(e), _) | (_, Err(e)) => crate::log(&format!("could not upload icon {config}: {e:?}")),
            }
        }
    }
}

fn load(cache: &Path, game_dir: &Path, randomizer_exe: &Path, tx: &Sender<(&'static str, Image)>) -> anyhow::Result<String> {
    std::fs::create_dir_all(cache)?;
    let mut missing = Vec::new();
    for def in KEY_ITEMS {
        match read_png(&cache.join(format!("{}.png", def.config))) {
            Ok(img) => {
                let _ = tx.send((def.config, img));
            }
            Err(_) => missing.push(def.config),
        }
    }
    if missing.is_empty() {
        return Ok(format!("{} icons from cache", KEY_ITEMS.len()));
    }

    // Icon IDs come from the game's params, which the game task reads once a save is
    // loaded. In debug-file mode that never happens; the text tiles stay.
    let ids = loop {
        if let Some(ids) = ICON_IDS.get() {
            break ids;
        }
        std::thread::sleep(Duration::from_secs(1));
    };
    let wanted: Vec<u16> = missing.iter().filter_map(|c| ids.get(c).copied()).filter(|&i| i != 0).collect();
    let images = er_archive::extract_icons(game_dir, randomizer_exe, &wanted, ICON_SIZE)?;
    let mut found = 0;
    for config in &missing {
        let Some(img) = ids.get(config).and_then(|id| images.get(id)) else {
            crate::log(&format!("no icon for {config} (icon id {:?})", ids.get(config)));
            continue;
        };
        if let Err(e) = write_png(img, &cache.join(format!("{config}.png"))) {
            crate::log(&format!("could not cache icon {config}: {e:#}"));
        }
        let _ = tx.send((config, Image { width: img.width, height: img.height, rgba: img.rgba.clone() }));
        found += 1;
    }
    Ok(format!("{} icons from cache, {found} of {} extracted from the game files", KEY_ITEMS.len() - missing.len(), missing.len()))
}
