//! The tracker's view of a run: key items, gates, and which locations are left.
//!
//! `Seed` is built once from the randomizer files. `Seed::view` turns a snapshot of
//! the game (inventory and looted locations) into everything the overlay draws.

use crate::data::{GameData, LotParam, Slot, Source};
use crate::items::{copies_with_dlc, KeyGroup, KeyItemDef, KEY_ITEMS};
use crate::logic::{rune_counts, Costs, Logic, Owned, Reach};
use crate::spoiler::SpoilerLog;
use anyhow::Result;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SpoilerLevel {
    /// Only which areas could hold key items, from the logic.
    LogicOnly,
    /// The spoiler log's area hints ("Rold Medallion: In Nokron").
    #[default]
    AreaHints,
    /// Exact locations.
    Full,
}

/// What the game layer reports each poll.
#[derive(Debug, Default, Clone)]
pub struct Snapshot {
    /// Goods ID to quantity.
    pub goods: HashMap<u32, u32>,
    /// Indices into `Seed::data.slots` that have been looted.
    pub checked: HashSet<usize>,
    /// Current map, as `mAA_BB_CC_DD`, if known.
    pub map: Option<String>,
    /// ShopLineupParam rows whose stock flag is set: limited items already bought.
    pub shop_bought: HashSet<u32>,
    /// Bell bearing slots (see `Shop::bearing_slots`) whose bearing is in the inventory.
    pub bearings: HashSet<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Owned,
    Reachable,
    Locked,
}

#[derive(Debug, Clone)]
pub struct Gate {
    pub label: &'static str,
    pub open: bool,
    /// What's missing, when closed.
    pub detail: String,
}

#[derive(Debug, Clone)]
pub struct LocView {
    pub title: String,
    /// Where exactly, with full spoilers; otherwise empty.
    pub detail: String,
    pub reachable: bool,
    /// What it takes to get there, like "Needs Rold Medallion". Empty when reachable.
    pub blocker: String,
    /// Important locations not yet looted in this area.
    pub remaining: usize,
}

#[derive(Debug, Clone)]
pub struct KeyView {
    pub def: KeyItemDef,
    pub owned: u32,
    pub copies: u32,
    pub status: Status,
    pub locations: Vec<LocView>,
}

#[derive(Debug, Clone)]
pub struct RegionView {
    pub name: String,
    pub total: usize,
    pub checked: usize,
    /// Unlooted important locations you can get to right now.
    pub open: usize,
    /// The fewest key items that would open more of this region.
    pub locked_by: Vec<String>,
    /// Every tracked location in the region, in data order.
    pub locations: Vec<LocRow>,
}

#[derive(Debug, Clone)]
pub struct LocRow {
    pub label: String,
    pub checked: bool,
    pub reachable: bool,
    /// A merchant's stock, once the player has seen it: they own the merchant's bell
    /// bearing or bought something there. `None` for other locations and unseen shops.
    pub stock: Option<Vec<StockRow>>,
}

#[derive(Debug, Clone)]
pub struct StockRow {
    /// What this seed sells here, as the spoiler log names it ("Golden Sunflower 10x").
    pub name: String,
    pub bought: bool,
    /// The key item's config name, when this is one.
    pub key: Option<&'static str>,
}

/// A tracked merchant slot and what this seed put in it.
#[derive(Debug, Clone)]
pub struct Shop {
    pub slot: usize,
    /// Slots that drop this merchant's bell bearing. The randomizer keeps each
    /// merchant's bearing with its merchant, and the bearing sells the same stock.
    pub bearing_slots: Vec<usize>,
    pub stock: Vec<StockItem>,
}

#[derive(Debug, Clone)]
pub struct StockItem {
    pub name: String,
    /// The ShopLineupParam row, to tell whether it was bought.
    pub shop_id: Option<u32>,
    pub key: Option<&'static str>,
}

#[derive(Debug, Clone, Default)]
pub struct View {
    pub seed: String,
    pub runes_owned: usize,
    pub runes_needed: usize,
    pub gates: Vec<Gate>,
    pub keys: Vec<KeyView>,
    pub regions: Vec<RegionView>,
    pub current_region: Option<String>,
    /// Names the logic didn't recognise; shown in the settings window for debugging.
    pub unknown_names: Vec<String>,
}

pub struct Seed {
    pub data: GameData,
    pub log: SpoilerLog,
    pub logic: Logic,
    /// Indices of slots that can hold key items with this seed's options.
    pub important: Vec<usize>,
    pub dlc: bool,
    /// Where this seed actually put each key item: (slot index, key item config name).
    /// Always tracked, so a key item on an ordinary enemy still counts.
    pub key_slots: Vec<(usize, &'static str)>,
    /// Key item placements from the spoiler log that matched no slot.
    /// Key item slots outside the usual pool (custom placements). Below full spoilers
    /// their names stay hidden, since naming one would give the placement away.
    pub extra: Vec<usize>,
    pub unmatched: Vec<String>,
    /// Tracked merchant slots and their stock in this seed.
    pub shops: Vec<Shop>,
    map_regions: HashMap<String, String>,
}

/// Slot tags that make a location "important", from the randomizer's
/// `DefaultPreset.LocationGroups`, keyed by the option that turns them on.
const RACE_TAGS: &[(&str, &[&str])] = &[
    ("always", &["racemode", "boss"]),
    ("raceloc_health", &["seedtree", "church"]),
    ("raceloc_shops", &["raceshop"]),
    ("raceloc_scadu", &["cross", "fragment", "revered"]),
    ("raceloc_altboss", &["altboss"]),
];

const GATES: &[(&str, &str)] = &[
    ("Leyndell", "leyndell"),
    ("Mountaintops", "mountaintops"),
    ("Haligtree", "haligtree"),
    ("Farum Azula", "farumazula_start"),
    ("Ashen Capital", "leyndell2"),
];

impl Seed {
    /// `randomizer_dir` is the folder holding `EldenRingRandomizer.exe`.
    /// `log_path` defaults to the newest spoiler log.
    pub fn load(randomizer_dir: &Path, log_path: Option<&Path>) -> Result<Seed> {
        let data = GameData::load(&randomizer_dir.join("diste").join("Base"))?;
        let log_path = match log_path {
            Some(p) => p.to_path_buf(),
            None => SpoilerLog::newest_in(&randomizer_dir.join("spoiler_logs"))?,
        };
        let log = SpoilerLog::load(&log_path)?;
        Ok(Seed::from_parts(data, log))
    }

    pub fn from_parts(data: GameData, log: SpoilerLog) -> Seed {
        let logic = Logic::new(&data, &log.options);
        let dlc = log.options.has("dlc");
        let nocaves = log.options.has("nocaves");

        let mut tags: HashSet<&str> = HashSet::new();
        for (switch, ts) in RACE_TAGS {
            let on = *switch == "always" || log.options.has(switch);
            let dlc_only = *switch == "raceloc_scadu";
            if on && (!dlc_only || dlc) {
                tags.extend(ts.iter().copied());
            }
        }

        let mut important: Vec<usize> = data
            .slots
            .iter()
            .enumerate()
            .filter(|(_, s)| {
                let Some(area) = data.area(&s.area) else { return false };
                let area_dlc = area.tags.iter().any(|t| t == "dlc");
                s.tags.iter().any(|t| tags.contains(t.as_str()))
                    && !s.has_tag("missable")
                    // annotations.txt ItemExcludes: key items never go to these slots.
                    && !["norandom", "nokey", "end"].iter().any(|t| s.has_tag(t))
                    && !(nocaves && (s.has_tag("minidungeon") || area.tags.iter().any(|t| t == "minidungeon")))
                    && (dlc || !area_dlc)
            })
            .map(|(i, _)| i)
            .collect();

        let mut map_regions = HashMap::new();
        for a in &data.areas {
            for m in &a.maps {
                map_regions.entry(m.clone()).or_insert_with(|| a.region().to_string());
            }
        }

        let mut key_slots = Vec::new();
        let mut unmatched = Vec::new();
        for def in KEY_ITEMS.iter().filter(|k| dlc || k.group != KeyGroup::Dlc) {
            for p in log.placements_of(def.name) {
                match match_slot(&data, p) {
                    Some(i) => key_slots.push((i, def.config)),
                    None => unmatched.push(format!("{} in {}", p.item, p.area)),
                }
            }
        }
        // Custom placements can put key items outside the usual important locations
        // (ordinary enemies, any pickup). Track those slots too.
        let extra: Vec<usize> = key_slots.iter().map(|(i, _)| *i).filter(|i| important.binary_search(i).is_err()).collect();
        important.extend(key_slots.iter().map(|(i, _)| *i));
        important.sort_unstable();
        important.dedup();

        let shops = find_shops(&data, &log, &important);
        Seed { data, log, logic, important, dlc, key_slots, unmatched, extra, shops, map_regions }
    }

    /// Adds the slots whose key item the player already owns to `checked`.
    /// This covers locations the game sets no flag for, like ordinary enemy drops.
    /// Items with several copies only count once all copies are owned, since the
    /// inventory can't say which copy came from where.
    fn infer_looted(&self, snap: &Snapshot, owned: &Owned) -> Snapshot {
        let mut out = snap.clone();
        for &(slot, config) in &self.key_slots {
            let Some(def) = KEY_ITEMS.iter().find(|k| k.config == config) else { continue };
            if owned.get(config).copied().unwrap_or(0) >= copies_with_dlc(def, self.dlc) {
                out.checked.insert(slot);
            }
        }
        out
    }

    pub fn owned(&self, snap: &Snapshot) -> Owned {
        KEY_ITEMS
            .iter()
            .map(|k| (k.config, k.goods.iter().map(|g| snap.goods.get(g).copied().unwrap_or(0)).sum()))
            .collect()
    }

    fn slot_reachable(&self, slot: &Slot, reach: &Reach) -> bool {
        reach.areas.contains(&slot.area) && slot.quest_reqs.iter().all(|q| reach.has(q))
    }

    /// Areas whose display text matches an area name as written in the spoiler log.
    fn areas_named(&self, text: &str) -> Vec<&str> {
        self.data
            .areas
            .iter()
            .filter(|a| a.text == text || a.region() == text || a.full_text.as_deref() == Some(text))
            .map(|a| a.name.as_str())
            .collect()
    }

    /// The smallest missing-item set over several requirements.
    fn cheapest<'a>(&self, reqs: impl Iterator<Item = &'a crate::expr::Expr>, owned: &Owned, reach: &Reach, costs: &Costs) -> Option<Vec<String>> {
        reqs.filter_map(|r| self.logic.missing(r, owned, reach, costs)).min_by_key(|m| m.len())
    }

    fn loc_for_area_text(&self, title: &str, detail: String, reach: &Reach, costs: &Costs, snap: &Snapshot, owned: &Owned) -> LocView {
        let names = self.areas_named(title);
        let reachable = names.iter().any(|n| reach.areas.contains(*n));
        let remaining = self
            .important
            .iter()
            .filter(|&&i| names.contains(&self.data.slots[i].area.as_str()) && !snap.checked.contains(&i))
            .count();
        let blocker = if reachable {
            String::new()
        } else {
            match self.cheapest(names.iter().filter_map(|n| self.logic.area_req(n)), owned, reach, costs) {
                Some(m) if !m.is_empty() => format!("Needs {}", m.join(", ")),
                _ => "Not reachable yet".into(),
            }
        };
        LocView { title: title.to_string(), detail, reachable, blocker, remaining }
    }

    /// Shop slots whose stock the player has seen: they own the merchant's bell bearing
    /// or bought something from that merchant. Slots with the same text are one
    /// merchant (Kale's Crafting Kit is its own slot).
    fn revealed_shops(&self, snap: &Snapshot) -> HashSet<usize> {
        let seen = |sh: &Shop| {
            sh.bearing_slots.iter().any(|b| snap.bearings.contains(b))
                || sh.stock.iter().any(|it| it.shop_id.map_or(false, |id| snap.shop_bought.contains(&id)))
        };
        let texts: HashSet<&str> = self.shops.iter().filter(|sh| seen(sh)).map(|sh| self.data.slots[sh.slot].text.as_str()).collect();
        self.shops.iter().filter(|sh| texts.contains(self.data.slots[sh.slot].text.as_str())).map(|sh| sh.slot).collect()
    }

    pub fn view(&self, game: &Snapshot, level: SpoilerLevel) -> View {
        let owned = self.owned(game);
        let snap = &self.infer_looted(game, &owned);
        let (reach, unknown) = self.logic.reach(&owned);
        let costs = self.logic.costs(&owned, &reach);
        let (runes_needed, _) = rune_counts(&self.log.options);

        let runes_owned = KEY_ITEMS
            .iter()
            .filter(|k| k.group == KeyGroup::GreatRune && owned.get(k.config).copied().unwrap_or(0) > 0)
            .count();

        let mut gates: Vec<Gate> = GATES
            .iter()
            .filter(|(_, area)| self.data.area(area).is_some())
            .map(|(label, area)| {
                let open = reach.areas.contains(*area);
                let detail = if open {
                    String::new()
                } else {
                    match self.cheapest(self.logic.area_req(area).into_iter(), &owned, &reach, &costs) {
                        Some(m) if !m.is_empty() => format!("Needs {}", m.join(", ")),
                        _ => "Route not open yet".into(),
                    }
                };
                Gate { label, open, detail }
            })
            .collect();
        if self.dlc {
            let open = reach.events.contains("dlcopen");
            gates.push(Gate {
                label: "Shadow Realm",
                open,
                detail: if open {
                    String::new()
                } else {
                    match self.cheapest(self.logic.req_of("dlcopen").into_iter(), &owned, &reach, &costs) {
                        Some(m) if !m.is_empty() => format!("Needs {}, then Mohg and Radahn", m.join(", ")),
                        _ => "Defeat Mohg and Radahn".into(),
                    }
                },
            });
        }

        let open_important: Vec<usize> = self
            .important
            .iter()
            .copied()
            .filter(|i| !snap.checked.contains(i) && self.slot_reachable(&self.data.slots[*i], &reach))
            .collect();

        let keys = KEY_ITEMS
            .iter()
            .filter(|k| self.dlc || k.group != KeyGroup::Dlc)
            .map(|def| {
                let copies = copies_with_dlc(def, self.dlc);
                let have = owned.get(def.config).copied().unwrap_or(0);
                let locations: Vec<LocView> = match level {
                    SpoilerLevel::LogicOnly => vec![LocView {
                        title: "Any important location".into(),
                        detail: format!("{} reachable and not looted", open_important.len()),
                        reachable: !open_important.is_empty(),
                        blocker: String::new(),
                        remaining: open_important.len(),
                    }],
                    SpoilerLevel::AreaHints => self
                        .log
                        .hints
                        .get(def.name)
                        .map(|areas| areas.iter().map(|a| self.loc_for_area_text(a, String::new(), &reach, &costs, snap, &owned)).collect())
                        .unwrap_or_default(),
                    SpoilerLevel::Full => self
                        .log
                        .placements_of(def.name)
                        .map(|p| self.loc_for_area_text(&p.area, p.description.clone(), &reach, &costs, snap, &owned))
                        .collect(),
                };
                let status = if have >= copies {
                    Status::Owned
                } else if locations.iter().any(|l| l.reachable) {
                    Status::Reachable
                } else {
                    Status::Locked
                };
                KeyView { def: *def, owned: have, copies, status, locations }
            })
            .collect();

        let revealed = self.revealed_shops(snap);
        let mut by_region: BTreeMap<String, RegionView> = BTreeMap::new();
        for &i in &self.important {
            let slot = &self.data.slots[i];
            let Some(area) = self.data.area(&slot.area) else { continue };
            let r = by_region.entry(area.region().to_string()).or_insert_with(|| RegionView {
                name: area.region().to_string(),
                total: 0,
                checked: 0,
                open: 0,
                locked_by: Vec::new(),
                locations: Vec::new(),
            });
            r.total += 1;
            let checked = snap.checked.contains(&i);
            let label = if !checked && level != SpoilerLevel::Full && self.extra.contains(&i) {
                "A custom-placed location".to_string()
            } else {
                slot.label()
            };
            let stock = self.shops.iter().find(|sh| sh.slot == i && revealed.contains(&i)).map(|sh| {
                sh.stock
                    .iter()
                    .map(|it| StockRow {
                        name: it.name.clone(),
                        bought: it.shop_id.map_or(false, |id| snap.shop_bought.contains(&id)),
                        key: it.key,
                    })
                    .collect()
            });
            r.locations.push(LocRow { label, checked, reachable: checked || self.slot_reachable(slot, &reach), stock });
            if snap.checked.contains(&i) {
                r.checked += 1;
            } else if self.slot_reachable(slot, &reach) {
                r.open += 1;
            } else if let Some(m) = self.cheapest(self.logic.area_req(&slot.area).into_iter(), &owned, &reach, &costs) {
                // Keep the cheapest way into any locked part of the region.
                if !m.is_empty() && (r.locked_by.is_empty() || m.len() < r.locked_by.len()) {
                    r.locked_by = m;
                }
            }
        }
        let mut regions: Vec<RegionView> = by_region.into_values().collect();
        // Open work first, then locked, then finished.
        regions.sort_by_key(|r| (r.open == 0, r.checked == r.total, r.name.clone()));

        let current_region = snap.map.as_ref().and_then(|m| self.map_regions.get(m).cloned());
        let mut unknown_names: Vec<String> = unknown.0.into_iter().collect();
        unknown_names.sort();

        View {
            seed: self.log.options.seed().unwrap_or("?").to_string(),
            runes_owned,
            runes_needed,
            gates,
            keys,
            regions,
            current_region,
            unknown_names,
        }
    }
}

/// Whether a slot has been looted, given the game's event flags.
/// `lot_flag` looks up a lot's `getItemFlagId` in the loaded params.
pub fn slot_looted(slot: &Slot, lot_flag: &dyn Fn(LotParam, u32) -> Option<u32>, flag_set: &dyn Fn(u32) -> bool) -> bool {
    slot.sources.iter().any(|s| {
        let flag = match s {
            Source::Lot { param, id } => lot_flag(*param, *id),
            Source::Shop { flag, .. } => *flag,
        };
        matches!(flag, Some(f) if f != 0 && flag_set(f))
    })
}

/// Every tracked shop slot, with what this seed sells there and where the merchant's
/// bell bearing drops. Placements are matched to shop rows by the slot's text and the
/// vanilla item they replace.
fn find_shops(data: &GameData, log: &SpoilerLog, important: &[usize]) -> Vec<Shop> {
    let mut shops: Vec<Shop> = important
        .iter()
        .copied()
        .filter(|&i| data.slots[i].sources.iter().any(|s| matches!(s, Source::Shop { .. })))
        .map(|slot| Shop { slot, bearing_slots: Vec::new(), stock: Vec::new() })
        .collect();

    for sh in &mut shops {
        let slot = &data.slots[sh.slot];
        let mut rows: Vec<Option<(u32, &str)>> = slot
            .sources
            .iter()
            .filter_map(|s| match s {
                Source::Shop { id, item, .. } => Some(Some((*id, item.as_str()))),
                _ => None,
            })
            .collect();
        if slot.text.is_empty() {
            continue;
        }
        for p in log.placements.iter().filter(|p| p.description.strip_prefix(&slot.text).map_or(false, |rest| rest.starts_with('.'))) {
            // Each row takes one placement; a shop can sell the same vanilla item twice.
            let Some(row) = rows.iter_mut().find(|r| r.map_or(false, |(_, it)| it == p.replaces)) else { continue };
            let (id, _) = row.take().unwrap_or_default();
            let base = crate::data::normalize_item(&p.item);
            sh.stock.push(StockItem {
                name: p.item.clone(),
                shop_id: Some(id),
                key: KEY_ITEMS.iter().find(|k| k.name == base).map(|k| k.config),
            });
        }
    }

    // A merchant's bearing drops from that merchant, in its vanilla spot, and that
    // merchant sells every row of the shop. Rows also name the Twin Maiden Husks (who
    // resell bearings, but drop none) and sometimes another merchant whose shop range
    // overlaps (Kale is listed on two other shops). So each shop keeps the bearings
    // whose merchant fully sells the fewest shops: its own.
    let sells_all = |shop: usize, e: u32| {
        data.slots[shop].sources.iter().all(|s| match s {
            Source::Shop { sellers, .. } => sellers.contains(&e),
            _ => true,
        })
    };
    let mut drops: Vec<(usize, usize, Vec<usize>)> = Vec::new(); // (bearing slot, shops sold, shop indices)
    for p in log.placements.iter().filter(|p| p.item.contains("Bell Bearing") && crate::data::normalize_item(&p.item) == p.replaces) {
        let Some(b) = match_slot(data, p) else { continue };
        let drop = &data.slots[b];
        if !drop.sources.iter().any(|s| matches!(s, Source::Lot { .. })) {
            continue;
        }
        let hits: Vec<usize> = (0..shops.len()).filter(|&k| drop.entities.iter().any(|&e| sells_all(shops[k].slot, e))).collect();
        if !hits.is_empty() {
            drops.push((b, hits.len(), hits));
        }
    }
    for k in 0..shops.len() {
        let best = drops.iter().filter(|d| d.2.contains(&k)).map(|d| d.1).min();
        shops[k].bearing_slots = drops.iter().filter(|d| d.2.contains(&k) && Some(d.1) == best).map(|d| d.0).collect();
    }
    shops
}

/// The slot a spoiler log placement refers to.
///
/// Auto-described locations name an entity, "From Small Scarab (#10000495)", which
/// matches the `id 10000495` in the slot's debug text. Hand-described locations start
/// with the slot's text, "Dropped by Kale at the Church of Elleh". Either way the
/// vanilla item ("Replaces X") must be one of the slot's items.
fn match_slot(data: &GameData, p: &crate::spoiler::Placement) -> Option<usize> {
    let region = p.area.split(" - ").next().unwrap_or(&p.area);
    let mut best: Option<usize> = None;
    for (i, s) in data.slots.iter().enumerate() {
        if !s.items.iter().any(|it| *it == p.replaces) {
            continue;
        }
        let hit = match p.entity {
            Some(e) => s.entities.contains(&e),
            None => !s.text.is_empty() && p.description.starts_with(&s.text),
        };
        if !hit {
            continue;
        }
        // Several slots can share text and item; prefer one in the same region.
        let same_region = data.area(&s.area).map_or(false, |a| a.region() == region);
        if same_region {
            return Some(i);
        }
        best.get_or_insert(i);
    }
    best
}
