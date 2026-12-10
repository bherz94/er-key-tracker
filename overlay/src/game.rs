//! Where the player's state comes from.
//!
//! `Game` reads the running Elden Ring process: inventory, event flags and map.
//! `DebugFile` reads a list of owned key items from a text file instead, which is
//! enough to test the layout without playing.

use eldenring::cs::{
    CSEventFlagMan, CSTaskGroupIndex, CSTaskImp, EquipParamGoods, ItemCategory, ItemLotParam_enemy, ItemLotParam_map,
    ShopLineupParam, SoloParamRepository, WorldChrMan,
};
use eldenring::param::ITEMLOT_PARAM_ST;
use eldenring::fd4::FD4TaskData;
use er_tracker_core::data::{LotParam, Source as SlotSource};
use er_tracker_core::items::KEY_ITEMS;
use er_tracker_core::{Seed, Snapshot};
use fromsoftware_shared::{FromStatic, NonEmptyIteratorExt, SharedTaskImpExt};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

/// Game builds whose memory layout matches the `eldenring` crate revision in Cargo.lock.
/// Any other build: no game reads at all, because a wrong layout crashes the game.
pub(crate) const SUPPORTED_VERSIONS: &[&str] = &["2.7.2.0", "2.7.2.1"];

/// Read the game state every this many frames (about 4 times a second at 60 fps).
const READ_EVERY_FRAMES: u32 = 15;

pub trait Source: Send + Sync {
    /// A fresh snapshot, or `None` while the game isn't ready (main menu, loading).
    fn poll(&mut self, seed: &Arc<Seed>) -> Option<Snapshot>;
    /// What the overlay is reading from, and anything wrong with it.
    fn describe(&self) -> String;
}

/// Reads owned key items from a text file, one name per line (repeat for copies).
/// Lines starting with `#` are ignored. The file is re-read when it changes.
pub struct DebugFile {
    path: PathBuf,
    stamp: Option<SystemTime>,
    snap: Snapshot,
}

impl DebugFile {
    pub fn new(path: PathBuf) -> DebugFile {
        DebugFile { path, stamp: None, snap: Snapshot::default() }
    }

    pub fn exists(&self) -> bool {
        self.path.exists()
    }
}

impl Source for DebugFile {
    fn poll(&mut self, _seed: &Arc<Seed>) -> Option<Snapshot> {
        let stamp = std::fs::metadata(&self.path).and_then(|m| m.modified()).ok();
        if stamp != self.stamp {
            self.stamp = stamp;
            let mut snap = Snapshot::default();
            if let Ok(text) = std::fs::read_to_string(&self.path) {
                for line in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
                    if let Some(def) = KEY_ITEMS.iter().find(|k| k.name.eq_ignore_ascii_case(line)) {
                        *snap.goods.entry(def.goods[0]).or_default() += 1;
                    }
                }
            }
            self.snap = snap;
        }
        Some(self.snap.clone())
    }

    fn describe(&self) -> String {
        format!("debug file {}", self.path.display())
    }
}

#[derive(Default)]
struct Shared {
    snapshot: Option<Snapshot>,
    status: String,
}

/// Reads the live game from a task on the game's own frame loop, so reads never
/// race the game's updates. The render thread only picks up the latest snapshot.
pub struct Game {
    shared: Arc<Mutex<Shared>>,
    started: bool,
}

impl Game {
    pub fn new() -> Game {
        Game { shared: Arc::new(Mutex::new(Shared { snapshot: None, status: "starting".into() })), started: false }
    }

    fn set_status(shared: &Mutex<Shared>, status: String) {
        if let Ok(mut s) = shared.lock() {
            s.status = status;
        }
    }

    fn start(&self, seed: Arc<Seed>) {
        let shared = self.shared.clone();
        let version = game_version().unwrap_or_else(|| "unknown".into());
        if !SUPPORTED_VERSIONS.contains(&version.as_str()) {
            Game::set_status(
                &shared,
                format!("game version {version} is not supported (needs {}); game reads are off", SUPPORTED_VERSIONS.join(" or ")),
            );
            return;
        }

        std::thread::spawn(move || {
            let task = match CSTaskImp::wait_for_instance(Duration::MAX) {
                Ok(t) => t,
                Err(e) => {
                    Game::set_status(&shared, format!("game task system not found: {e:?}"));
                    return;
                }
            };
            Game::set_status(&shared, format!("game memory ({version})"));

            let mut frame: u32 = 0;
            let mut watch: Option<Watch> = None;
            let handle = task.run_recurring(
                move |_: &FD4TaskData| {
                    frame = frame.wrapping_add(1);
                    if frame % READ_EVERY_FRAMES != 0 {
                        return;
                    }
                    if watch.is_none() {
                        // The repository exists at the title screen before its params are
                        // filled in; reading then gives empty results that would stick.
                        if let Some(repo) = unsafe { SoloParamRepository::instance() }.ok().filter(|r| params_loaded(r)) {
                            let w = Watch {
                                slots: flags_for_slots(&seed, repo),
                                shop_rows: shop_row_flags(&seed, repo),
                                bearings: bearing_items(&seed, repo),
                            };
                            let ids = icon_ids(repo);
                            let flagged = w.slots.iter().filter(|(_, f)| !f.is_empty()).count();
                            crate::log(&format!(
                                "params loaded: {} icon ids, {flagged} of {} tracked locations have flags, {} shop rows, {} bell bearings",
                                ids.len(),
                                seed.important.len(),
                                w.shop_rows.len(),
                                w.bearings.len()
                            ));
                            crate::icons::set_icon_ids(ids);
                            watch = Some(w);
                        }
                    }
                    let snap = read_snapshot(watch.as_ref());
                    if let Ok(mut s) = shared.lock() {
                        s.snapshot = snap;
                    }
                },
                CSTaskGroupIndex::FrameBegin,
            );
            // Dropping the handle unregisters the task; it should run for the whole session.
            std::mem::forget(handle);
        });
    }
}

impl Source for Game {
    fn poll(&mut self, seed: &Arc<Seed>) -> Option<Snapshot> {
        if !self.started {
            self.started = true;
            self.start(seed.clone());
        }
        self.shared.lock().ok().and_then(|s| s.snapshot.clone())
    }

    fn describe(&self) -> String {
        self.shared.lock().map(|s| s.status.clone()).unwrap_or_default()
    }
}

/// True once the game's params are filled in: every base-game key item has a goods row.
fn params_loaded(repo: &SoloParamRepository) -> bool {
    KEY_ITEMS
        .iter()
        .filter(|d| d.group != er_tracker_core::items::KeyGroup::Dlc)
        .all(|d| repo.get::<EquipParamGoods>(crate::icons::icon_goods(d)).is_some())
}

/// Each key item's icon ID, from EquipParamGoods.
fn icon_ids(repo: &SoloParamRepository) -> HashMap<&'static str, u16> {
    KEY_ITEMS
        .iter()
        .filter_map(|def| repo.get::<EquipParamGoods>(crate::icons::icon_goods(def)).map(|row| (def.config, row.icon_id())))
        .collect()
}

/// What to look at each poll, worked out once from the loaded params.
struct Watch {
    /// Each important slot and the event flags that are set once it has been looted.
    slots: Vec<(usize, Vec<u32>)>,
    /// Each tracked shop row and its stock flag (set once the item is bought).
    shop_rows: Vec<(u32, u32)>,
    /// Each bell bearing drop slot: the bearing's goods ID and the drop's flags.
    bearings: Vec<(usize, Option<u32>, Vec<u32>)>,
}

/// The live stock flag of every row in a tracked shop.
fn shop_row_flags(seed: &Seed, repo: &SoloParamRepository) -> Vec<(u32, u32)> {
    seed.shops
        .iter()
        .flat_map(|sh| sh.stock.iter().filter_map(|it| it.shop_id))
        .filter_map(|id| repo.get::<ShopLineupParam>(id).map(|row| (id, row.event_flag_for_stock())))
        .filter(|(_, f)| *f != 0)
        .collect()
}

/// For each merchant bell bearing drop: the goods ID it gives and the flags it sets.
fn bearing_items(seed: &Seed, repo: &SoloParamRepository) -> Vec<(usize, Option<u32>, Vec<u32>)> {
    let mut slots: Vec<usize> = seed.shops.iter().flat_map(|sh| sh.bearing_slots.iter().copied()).collect();
    slots.sort_unstable();
    slots.dedup();
    slots
        .into_iter()
        .map(|b| {
            let mut goods = None;
            let mut flags = Vec::new();
            for src in &seed.data.slots[b].sources {
                if let SlotSource::Lot { param: LotParam::Map, id } = src {
                    if let Some(row) = repo.get::<ItemLotParam_map>(*id) {
                        // Category 1 is goods; bell bearings are goods.
                        if row.lot_item_category01() == 1 && row.lot_item_id01() > 0 {
                            goods.get_or_insert(row.lot_item_id01() as u32);
                        }
                        if row.get_item_flag_id() != 0 {
                            flags.push(row.get_item_flag_id());
                        }
                    }
                }
            }
            (b, goods, flags)
        })
        .collect()
}

/// For each important slot, the event flags that are set once it has been looted.
fn flags_for_slots(seed: &Seed, repo: &SoloParamRepository) -> Vec<(usize, Vec<u32>)> {
    let lot_flags = |row: &ITEMLOT_PARAM_ST| -> Vec<u32> {
        // The lot-wide flag is the normal one; some lots only flag individual items.
        let whole = row.get_item_flag_id();
        if whole != 0 {
            return vec![whole];
        }
        [
            row.get_item_flag_id01(),
            row.get_item_flag_id02(),
            row.get_item_flag_id03(),
            row.get_item_flag_id04(),
            row.get_item_flag_id05(),
            row.get_item_flag_id06(),
            row.get_item_flag_id07(),
            row.get_item_flag_id08(),
        ]
        .into_iter()
        .filter(|f| *f != 0)
        .collect()
    };

    seed.important
        .iter()
        .map(|&i| {
            let mut flags = Vec::new();
            for src in &seed.data.slots[i].sources {
                match src {
                    SlotSource::Lot { param: LotParam::Map, id } => {
                        if let Some(row) = repo.get::<ItemLotParam_map>(*id) {
                            flags.extend(lot_flags(row));
                        }
                    }
                    SlotSource::Lot { param: LotParam::Enemy, id } => {
                        if let Some(row) = repo.get::<ItemLotParam_enemy>(*id) {
                            flags.extend(lot_flags(row));
                        }
                    }
                    // The randomizer gives some shop rows a new stock flag (the item's own
                    // pickup flag), so read the live row; itemslots.txt has the vanilla one.
                    SlotSource::Shop { id, flag, .. } => {
                        let live = repo.get::<ShopLineupParam>(*id).map(|row| row.event_flag_for_stock());
                        match live.or(*flag) {
                            Some(f) if f != 0 => flags.push(f),
                            _ => {}
                        }
                    }
                }
            }
            flags.sort_unstable();
            flags.dedup();
            (i, flags)
        })
        .collect()
}

/// One read of the game. `None` at the main menu and during loads, when there is no player.
fn read_snapshot(watch: Option<&Watch>) -> Option<Snapshot> {
    let world = unsafe { WorldChrMan::instance() }.ok()?;
    let player = world.main_player.as_ref()?;
    let game_data = unsafe { player.player_game_data.as_ref() };

    // Not `items()`: that reads key items through the game's "active list" accessor,
    // whose length can lag right after a save loads (a key item you already had only
    // showed up once another one was added). Read the single-player key list by its
    // own length, the accessor's list too (multiplayer copies), and all normal slots.
    // A goods ID counts once per list it is in, so take the maximum per list.
    let items = &game_data.equipment.equip_inventory_data.items_data;
    let accessor_len = unsafe { *items.key_items_accessor.length.as_ref() };
    let count = |entries: &[_]| -> HashMap<u32, u32> {
        let mut m: HashMap<u32, u32> = HashMap::new();
        for entry in entries.iter().non_empty() {
            let entry: &eldenring::cs::EquipInventoryDataListEntry = entry;
            if matches!(entry.item_id.category(), ItemCategory::Goods) {
                *m.entry(entry.item_id.param_id()).or_default() += entry.quantity;
            }
        }
        m
    };
    let key_list = count(items.key_entries());
    let active_list = count(items.current_key_entries());
    let normal_list = count(items.normal_entries());
    let mut goods: HashMap<u32, u32> = normal_list;
    for (id, n) in key_list.iter().chain(active_list.iter()) {
        let e = goods.entry(*id).or_default();
        *e = (*e).max(*n);
    }
    log_inventory_shape(accessor_len, items.key_items_len, key_list.len(), active_list.len());

    let mut checked = HashSet::new();
    let mut shop_bought = HashSet::new();
    let mut bearings = HashSet::new();
    if let (Some(w), Ok(flag_man)) = (watch, unsafe { CSEventFlagMan::instance() }) {
        let flags = &flag_man.virtual_memory_flag;
        for (slot, slot_flags) in &w.slots {
            if slot_flags.iter().any(|f| flags.get_flag(*f)) {
                checked.insert(*slot);
            }
        }
        for (row, flag) in &w.shop_rows {
            if flags.get_flag(*flag) {
                shop_bought.insert(*row);
            }
        }
        // Owned, or its drop flag is set (in case handing it over removes it).
        for (slot, item, drop_flags) in &w.bearings {
            if item.map_or(false, |g| goods.get(&g).copied().unwrap_or(0) > 0) || drop_flags.iter().any(|f| flags.get_flag(*f)) {
                bearings.insert(*slot);
            }
        }
    }

    Some(Snapshot { goods, checked, map: Some(player.current_block_id.to_string()), shop_bought, bearings })
}

/// Logs the key list sizes whenever they change, to diagnose inventory reads.
fn log_inventory_shape(accessor_len: u32, key_len: u32, key_goods: usize, active_goods: usize) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static LAST: AtomicU64 = AtomicU64::new(u64::MAX);
    let packed = (accessor_len as u64) << 48 | (key_len as u64 & 0xffff) << 32 | (key_goods as u64 & 0xffff) << 16 | (active_goods as u64 & 0xffff);
    if LAST.swap(packed, Ordering::Relaxed) != packed {
        crate::log(&format!(
            "inventory: key list len {key_len} ({key_goods} goods), active list len {accessor_len} ({active_goods} goods)"
        ));
    }
}

/// File version of the running exe, e.g. "2.7.2.0".
pub(crate) fn game_version() -> Option<String> {
    use std::ffi::c_void;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::HMODULE;
    use windows::Win32::Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW, VS_FIXEDFILEINFO,
    };
    use windows::Win32::System::LibraryLoader::GetModuleFileNameW;

    unsafe {
        let mut path = [0u16; 1024];
        let n = GetModuleFileNameW(HMODULE::default(), &mut path) as usize;
        if n == 0 || n >= path.len() {
            return None;
        }
        let path = PCWSTR(path.as_ptr());
        let size = GetFileVersionInfoSizeW(path, None);
        if size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        GetFileVersionInfoW(path, 0, size, data.as_mut_ptr() as *mut c_void).ok()?;
        let mut info: *mut c_void = std::ptr::null_mut();
        let mut len = 0u32;
        let root: Vec<u16> = "\\\0".encode_utf16().collect();
        if !VerQueryValueW(data.as_ptr() as *const c_void, PCWSTR(root.as_ptr()), &mut info, &mut len).as_bool() || info.is_null() {
            return None;
        }
        let fixed = &*(info as *const VS_FIXEDFILEINFO);
        Some(format!(
            "{}.{}.{}.{}",
            fixed.dwFileVersionMS >> 16,
            fixed.dwFileVersionMS & 0xffff,
            fixed.dwFileVersionLS >> 16,
            fixed.dwFileVersionLS & 0xffff
        ))
    }
}
