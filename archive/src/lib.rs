//! Reads the player's own Elden Ring archives. Only used to show the game's item icons:
//! nothing from the game is shipped with the tracker.

pub mod bhd;
pub mod formats;

pub use bhd::{keys_from_exe, path_hash, Archives};
pub use formats::{decode_dds, greyed, read_png, resize, write_png, Image};

use anyhow::{Context, Result};
use std::collections::HashMap;
use std::path::Path;

/// Extracts item icons (`MENU_Knowledge_<id>`) from the game's low-resolution menu
/// textures, scaled to `size` pixels. Icons that aren't found are left out.
pub fn extract_icons(game_dir: &Path, randomizer_exe: &Path, ids: &[u16], size: u32) -> Result<HashMap<u16, Image>> {
    let keys = keys_from_exe(randomizer_exe)?;
    let archives = Archives::open(game_dir, &keys)?;
    formats::init_oodle(game_dir);
    let header = formats::maybe_dcx(archives.read("/menu/low/00_solo.tpfbhd")?)?;
    let entries = formats::bnd4_entries(&header)?;

    let mut out = HashMap::new();
    for &id in ids {
        let want = format!("MENU_Knowledge_{id:05}.tpf.dcx");
        let Some(e) = entries.iter().find(|e| formats::base_name(&e.name).eq_ignore_ascii_case(&want)) else { continue };
        let tpf = formats::maybe_dcx(archives.read_range("/menu/low/00_solo.tpfbdt", e.offset, e.size)?)
            .with_context(|| format!("reading {want}"))?;
        if let Some(tex) = formats::tpf_textures(&tpf)?.into_iter().next() {
            let img = decode_dds(&tex.dds).with_context(|| format!("decoding {want}"))?;
            out.insert(id, resize(&img, size));
        }
    }
    Ok(out)
}
