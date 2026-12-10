//! Reading the randomizer's spoiler log (`spoiler_logs/*.txt`).
//!
//! Three parts are used:
//! - the options line, which says which locations can hold key items and how many
//!   Great Runes each gate needs,
//! - the hints ("Rold Medallion: In Nokron, Eternal City"),
//! - the full spoilers, only shown when the player turns spoilers all the way up.

use anyhow::{Context, Result};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

#[derive(Debug, Default, Clone)]
pub struct SeedOptions {
    /// Bare words such as `dlc`, `raceloc_shops`, `racemode_key`.
    pub flags: HashSet<String>,
    /// `key:value` entries such as `runes_leyndell:3`, `bias:20`, `seed:123`.
    pub values: HashMap<String, String>,
}

impl SeedOptions {
    pub fn parse(line: &str) -> SeedOptions {
        let mut o = SeedOptions::default();
        for tok in line.split_whitespace() {
            match tok.split_once(':') {
                Some((k, v)) => {
                    o.values.insert(k.to_string(), v.to_string());
                }
                None => {
                    o.flags.insert(tok.to_string());
                }
            }
        }
        o
    }

    pub fn has(&self, flag: &str) -> bool {
        self.flags.contains(flag)
    }

    pub fn int(&self, key: &str) -> Option<i64> {
        self.values.get(key).and_then(|v| v.parse().ok())
    }

    pub fn seed(&self) -> Option<&str> {
        self.values.get("seed").map(|s| s.as_str())
    }
}

#[derive(Debug, Clone)]
pub struct Placement {
    pub item: String,
    /// Area text as the log writes it, e.g. "Limgrave" or "Liurnia of the Lakes - ...".
    pub area: String,
    pub description: String,
    /// The vanilla item at this location ("Replaces X."), quantity removed.
    pub replaces: String,
    /// Entity ID written as `(#1044360700)` in auto-generated descriptions.
    pub entity: Option<u32>,
}

#[derive(Debug, Default, Clone)]
pub struct SpoilerLog {
    pub path: PathBuf,
    pub options: SeedOptions,
    pub version: Option<String>,
    /// Item name to hinted area names (an item can have several copies).
    pub hints: HashMap<String, Vec<String>>,
    pub placements: Vec<Placement>,
}

impl SpoilerLog {
    pub fn load(path: &Path) -> Result<SpoilerLog> {
        let src = std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        let mut log = SpoilerLog::parse(&src);
        log.path = path.to_path_buf();
        Ok(log)
    }

    /// The most recently written log in `<randomizer>/spoiler_logs`.
    pub fn newest_in(dir: &Path) -> Result<PathBuf> {
        let mut best: Option<(std::time::SystemTime, PathBuf)> = None;
        for entry in std::fs::read_dir(dir).with_context(|| format!("listing {}", dir.display()))? {
            let entry = entry?;
            let p = entry.path();
            if p.extension().and_then(|e| e.to_str()) != Some("txt") {
                continue;
            }
            let t = entry.metadata()?.modified()?;
            if best.as_ref().map_or(true, |(bt, _)| t > *bt) {
                best = Some((t, p));
            }
        }
        best.map(|(_, p)| p).context("no spoiler logs found; generate a seed in the randomizer first")
    }

    pub fn parse(src: &str) -> SpoilerLog {
        #[derive(PartialEq)]
        enum Section {
            None,
            Hints,
            Spoilers,
        }
        let mut log = SpoilerLog::default();
        let mut section = Section::None;

        for raw in src.lines() {
            let line = raw.trim_end();
            if let Some(rest) = line.strip_prefix("Options and seed: ") {
                log.options = SeedOptions::parse(rest);
                continue;
            }
            if let Some(rest) = line.strip_prefix("Version: ") {
                log.version = Some(rest.trim().to_string());
                continue;
            }
            if line.starts_with("-- ") {
                section = if line.starts_with("-- Hints for") {
                    Section::Hints
                } else if line == "-- Spoilers:" {
                    Section::Spoilers
                } else {
                    Section::None
                };
                continue;
            }
            match section {
                Section::Hints => {
                    // "Rold Medallion: In Nokron, Eternal City"
                    if let Some((item, area)) = line.rsplit_once(": In ") {
                        log.hints.entry(item.to_string()).or_default().push(area.to_string());
                    }
                }
                Section::Spoilers => {
                    // "Rold Medallion in Nokron, Eternal City: Dropped by ... Replaces X."
                    if line.starts_with(' ') || line.is_empty() {
                        continue;
                    }
                    let Some((head, desc)) = split_head(line) else { continue };
                    let Some((item, area)) = head.split_once(" in ") else { continue };
                    log.placements.push(Placement {
                        item: item.to_string(),
                        area: area.to_string(),
                        description: desc.to_string(),
                        replaces: replaced_item(desc),
                        entity: entity_id(desc),
                    });
                }
                Section::None => {}
            }
        }
        log
    }

    pub fn placements_of<'a>(&'a self, item: &'a str) -> impl Iterator<Item = &'a Placement> + 'a {
        self.placements.iter().filter(move |p| p.item == item)
    }
}

/// "... Replaces Smithing Stone [2] 3x." -> "Smithing Stone [2]".
fn replaced_item(desc: &str) -> String {
    let tail = desc.rsplit_once("Replaces ").map(|(_, t)| t).unwrap_or("");
    crate::data::normalize_item(tail.trim().trim_end_matches('.'))
}

/// "From Sorceress Sellen (#1044360700). Near ..." -> 1044360700.
fn entity_id(desc: &str) -> Option<u32> {
    let start = desc.find("(#")? + 2;
    let end = desc[start..].find(')')? + start;
    desc[start..end].parse().ok()
}

/// Splits "<item> in <area>: <description>" at the colon after the area.
/// Item names may contain ": " themselves ("Ash of War: Glintstone Pebble"), so the
/// split happens at the first ": " after " in ".
fn split_head(line: &str) -> Option<(&str, &str)> {
    let in_pos = line.find(" in ")?;
    let colon = line[in_pos..].find(": ")? + in_pos;
    Some((&line[..colon], &line[colon + 2..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_options_hints_and_spoilers() {
        let src = "Options and seed: dlc raceloc_shops runes_leyndell:3 bias:20 seed:42\n\
                   Version: v0.12.2\n\
                   -- Hints for key items:\n\
                   Rold Medallion: In Nokron, Eternal City\n\
                   Imbued Sword Key: In Altus Plateau\n\
                   Imbued Sword Key: In Haligtree\n\
                   -- End of hints\n\
                   -- Spoilers:\n\
                   Ash of War: Spinning Weapon in Limgrave: Sold by Rogier. Replaces X.\n\
                   \x20 (cost: 1000)\n\
                   -- End of item spoilers\n";
        let log = SpoilerLog::parse(src);
        assert!(log.options.has("dlc"));
        assert_eq!(log.options.int("runes_leyndell"), Some(3));
        assert_eq!(log.options.seed(), Some("42"));
        assert_eq!(log.hints["Imbued Sword Key"].len(), 2);
        assert_eq!(log.placements[0].item, "Ash of War: Spinning Weapon");
        assert_eq!(log.placements[0].area, "Limgrave");
    }
}
