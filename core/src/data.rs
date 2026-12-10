//! Loading the randomizer's own data files from `diste/Base`.
//!
//! - `annotations.txt`: areas, events, config switches and their `Req` expressions.
//! - `itemslots.txt`: every item location, its area, tags and vanilla sources.

use crate::expr::Expr;
use anyhow::{anyhow, Context, Result};
use regex::Regex;
use serde_yaml::Value;
use std::collections::HashMap;
use std::path::Path;

#[derive(Debug, Clone)]
pub struct Area {
    pub name: String,
    /// Short display name, e.g. "Limgrave" or "Limgrave - Fringefolk Hero's Grave".
    pub text: String,
    pub full_text: Option<String>,
    pub req: Expr,
    pub maps: Vec<String>,
    pub tags: Vec<String>,
}

impl Area {
    /// The top-level region, e.g. "Limgrave" for "Limgrave - Fringefolk Hero's Grave".
    pub fn region(&self) -> &str {
        self.text.split(" - ").next().unwrap_or(&self.text)
    }
}

#[derive(Debug, Clone)]
pub struct Event {
    pub name: String,
    pub text: Option<String>,
    pub req: Expr,
}

#[derive(Debug, Clone)]
pub enum ConfigSwitch {
    /// A plain on/off option, false unless named in the options line.
    Opt(String),
    /// Exactly one of these is true; the first is the default.
    OneOf(Vec<String>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LotParam {
    /// ItemLotParam_map: pickups, chests, boss drops given by events.
    Map,
    /// ItemLotParam_enemy: regular enemy drops.
    Enemy,
}

/// One vanilla item at a location. Used to tell whether the location was looted.
#[derive(Debug, Clone)]
pub enum Source {
    Lot { param: LotParam, id: u32 },
    /// `item` is the vanilla item on this shop row, as `Slot::items` writes it.
    /// `sellers` are the entity IDs of the NPCs that sell the row.
    Shop { id: u32, flag: Option<u32>, item: String, sellers: Vec<u32> },
}

#[derive(Debug, Clone)]
pub struct Slot {
    pub key: String,
    /// Description written by the randomizer author, e.g. "Dropped by Godrick the Grafted".
    pub text: String,
    pub area: String,
    pub quest_reqs: Vec<String>,
    pub event: Option<String>,
    pub tags: Vec<String>,
    pub sources: Vec<Source>,
    /// Vanilla item names at this location, as the spoiler log's "Replaces X" writes them.
    pub items: Vec<String>,
    /// Entity IDs of the enemies or objects involved; the spoiler log names them as `(#ID)`.
    pub entities: Vec<u32>,
    /// Nearby grace from the debug text, e.g. "Liftside Chamber (Stormveil Castle)".
    pub near: Option<String>,
}

impl Slot {
    /// A readable description. Auto-generated slots have placeholder text, so those
    /// are described by their vanilla item and nearest grace instead.
    pub fn label(&self) -> String {
        let placeholder = self.text.is_empty() || self.text.chars().all(|c| c == 'a');
        if !placeholder {
            return self.text.clone();
        }
        let what = self.items.first().map(|i| format!("Where {i} was")).unwrap_or_else(|| "Unnamed location".into());
        match &self.near {
            Some(n) => format!("{what}, by {n}"),
            None => what,
        }
    }

    pub fn has_tag(&self, t: &str) -> bool {
        self.tags.iter().any(|x| x == t)
    }
}

#[derive(Debug, Default)]
pub struct GameData {
    pub areas: Vec<Area>,
    pub events: Vec<Event>,
    pub config: Vec<ConfigSwitch>,
    pub config_vars: HashMap<String, Expr>,
    pub slots: Vec<Slot>,
    pub area_index: HashMap<String, usize>,
}

impl GameData {
    /// `base_dir` is `<randomizer>/diste/Base`.
    pub fn load(base_dir: &Path) -> Result<GameData> {
        let ann_path = base_dir.join("annotations.txt");
        let ann_src = std::fs::read_to_string(&ann_path).with_context(|| format!("reading {}", ann_path.display()))?;
        let mut data = parse_annotations(&ann_src)?;

        let slots_path = base_dir.join("itemslots.txt");
        let slots_src = std::fs::read_to_string(&slots_path).with_context(|| format!("reading {}", slots_path.display()))?;
        data.slots = parse_slots(&slots_src)?;
        Ok(data)
    }

    pub fn area(&self, name: &str) -> Option<&Area> {
        self.area_index.get(name).map(|&i| &self.areas[i])
    }
}

fn str_of<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(|x| x.as_str())
}

fn words(v: &Value, key: &str) -> Vec<String> {
    str_of(v, key).map(|s| s.split_whitespace().map(String::from).collect()).unwrap_or_default()
}

fn parse_req(v: &Value, what: &str) -> Result<Expr> {
    match v.get("Req") {
        None => Ok(Expr::True),
        Some(r) => {
            let s = r.as_str().ok_or_else(|| anyhow!("{what}: Req is not a string"))?;
            Expr::parse(s).with_context(|| format!("{what}: bad Req"))
        }
    }
}

pub fn parse_annotations(src: &str) -> Result<GameData> {
    let root: Value = serde_yaml::from_str(src).context("annotations.txt is not valid YAML")?;
    let mut data = GameData::default();

    if let Some(list) = root.get("Config").and_then(|c| c.as_sequence()) {
        for entry in list {
            if let Some(o) = str_of(entry, "Opt") {
                data.config.push(ConfigSwitch::Opt(o.to_string()));
            } else if let Some(seq) = entry.get("Oneof").and_then(|x| x.as_sequence()) {
                let names = seq.iter().filter_map(|x| x.as_str().map(String::from)).collect();
                data.config.push(ConfigSwitch::OneOf(names));
            }
        }
    }

    if let Some(map) = root.get("ConfigVars").and_then(|c| c.as_mapping()) {
        for (k, v) in map {
            let Some(k) = k.as_str() else { continue };
            // YAML reads `runes_randomania: true` as a boolean, not a string.
            let v = match v {
                Value::Bool(b) => b.to_string(),
                Value::String(s) => s.clone(),
                _ => continue,
            };
            // Some defaults are plain lists of names ("runegodrick runerennala"); those are
            // overridden by the rune logic in `logic.rs`, so only keep parseable ones.
            if let Ok(e) = Expr::parse(&v) {
                data.config_vars.insert(k.to_string(), e);
            }
        }
    }

    if let Some(list) = root.get("Events").and_then(|c| c.as_sequence()) {
        for ev in list {
            let Some(name) = str_of(ev, "Name") else { continue };
            data.events.push(Event {
                name: name.to_string(),
                text: str_of(ev, "Text").map(String::from),
                req: parse_req(ev, name)?,
            });
        }
    }

    if let Some(list) = root.get("Areas").and_then(|c| c.as_sequence()) {
        for a in list {
            let Some(name) = str_of(a, "Name") else { continue };
            let tags = words(a, "Tags");
            let mut req = parse_req(a, name)?;
            // The randomizer gates every DLC-tagged area behind the dlc option.
            if tags.iter().any(|t| t == "dlc") {
                req = Expr::And(vec![Expr::Name("dlc".into()), req]);
            }
            data.area_index.insert(name.to_string(), data.areas.len());
            data.areas.push(Area {
                name: name.to_string(),
                text: str_of(a, "Text").unwrap_or(name).to_string(),
                full_text: str_of(a, "FullText").map(String::from),
                req,
                maps: words(a, "Maps"),
                tags,
            });
        }
    }

    Ok(data)
}

pub fn parse_slots(src: &str) -> Result<Vec<Slot>> {
    let root: Value = serde_yaml::from_str(src).context("itemslots.txt is not valid YAML")?;
    // "X - lot N[...]" is ItemLotParam_map, including lots tied to an NPC
    // ("lot N[enemy ... [Old Albus]]"), which events award on talk or death.
    // "X - enemy lot N[...]" is an ordinary drop from ItemLotParam_enemy.
    // A line can list more lots after the first: "..., lot M[...]".
    let lot_re = Regex::new(r"(?: - (enemy )?|, )lot (\d+)\[").unwrap();
    let shop_re = Regex::new(r" - shop (\d+)\[").unwrap();
    let flag_re = Regex::new(r" - flag (\d+)").unwrap();
    let entity_re = Regex::new(r" - id (\d+)").unwrap();

    let mut out = Vec::new();
    let Some(list) = root.get("Slots").and_then(|s| s.as_sequence()) else {
        return Ok(out);
    };
    for s in list {
        let Some(area) = str_of(s, "Area") else { continue };
        let mut sources = Vec::new();
        let mut items = Vec::new();
        let mut entities = Vec::new();
        let mut near = None;
        if let Some(lines) = s.get("DebugText").and_then(|d| d.as_sequence()) {
            for line in lines.iter().filter_map(|l| l.as_str()) {
                if let Some(rest) = line.strip_prefix("By ").or_else(|| line.strip_prefix("Near ")) {
                    near.get_or_insert_with(|| rest.split(" - ").next().unwrap_or(rest).to_string());
                }
                if let Some(pos) = line.find(" - lot ").or_else(|| line.find(" - enemy lot ")).or_else(|| line.find(" - shop ")) {
                    items.push(normalize_item(&line[..pos]));
                    entities.extend(entity_re.captures_iter(line).filter_map(|c| c[1].parse::<u32>().ok()));
                }
                let mut lots = lot_re.captures_iter(line).peekable();
                if lots.peek().is_some() {
                    for c in lots {
                        let param = if c.get(1).is_some() { LotParam::Enemy } else { LotParam::Map };
                        sources.push(Source::Lot { param, id: c[2].parse().unwrap_or(0) });
                    }
                } else if let Some(c) = shop_re.captures(line) {
                    let flag = flag_re.captures_iter(line).last().and_then(|f| f[1].parse().ok());
                    let item = line.find(" - shop ").map(|pos| normalize_item(&line[..pos])).unwrap_or_default();
                    let sellers = entity_re.captures_iter(line).filter_map(|c| c[1].parse::<u32>().ok()).collect();
                    sources.push(Source::Shop { id: c[1].parse().unwrap_or(0), flag, item, sellers });
                }
            }
        }
        out.push(Slot {
            key: str_of(s, "Key").unwrap_or_default().to_string(),
            text: str_of(s, "Text").unwrap_or_default().to_string(),
            area: area.to_string(),
            quest_reqs: words(s, "QuestReqs"),
            event: str_of(s, "Event").map(String::from),
            tags: words(s, "Tags"),
            sources,
            items,
            entities,
            near,
        });
    }
    Ok(out)
}

/// "Smithing Stone [2] 3x" and "Smithing Stone [2]" name the same item.
pub fn normalize_item(name: &str) -> String {
    let name = name.trim().trim_matches('\'');
    match name.rsplit_once(' ') {
        Some((head, tail)) if tail.ends_with('x') && tail[..tail.len() - 1].chars().all(|c| c.is_ascii_digit()) && tail.len() > 1 => {
            head.to_string()
        }
        _ => name.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sources(debug: &str) -> Vec<String> {
        let src = format!("Slots:\n- Key: k\n  DebugText:\n  - '{debug}'\n  Area: a\n");
        let slots = parse_slots(&src).unwrap();
        slots[0]
            .sources
            .iter()
            .map(|s| match s {
                Source::Lot { param, id } => format!("{param:?} {id}"),
                Source::Shop { id, flag, item, .. } => format!("Shop {id} {flag:?} {item}"),
            })
            .collect()
    }

    #[test]
    fn npc_lots_are_map_lots() {
        // Albus: talk and death lots, both in ItemLotParam_map.
        let line = "Medallion - lot 101300[enemy c3670_9000 (Elder Albinauric - id 1035420700 - [Old Albus]) in m60], lot 111300[enemy c3670_9000 (x)] Medallion";
        assert_eq!(sources(line), ["Map 101300", "Map 111300"]);
    }

    #[test]
    fn enemy_and_event_lots() {
        assert_eq!(sources("Glovewort - enemy lot 402022001[enemy c4020_9001 (Royal Revenant - id 1)] Glovewort"), ["Enemy 402022001"]);
        assert_eq!(sources("Seed - lot 12345[event enemy c1 (Boss - id 2)] Seed"), ["Map 12345"]);
        assert_eq!(sources("Arc - shop 100937[enemy c1 (Merchant)] 1x for 10 runes - flag 190370"), ["Shop 100937 Some(190370) Arc"]);
    }
}
