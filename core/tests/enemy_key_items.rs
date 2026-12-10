//! Key items placed on ordinary enemies must still be tracked.
//! Uses the real randomizer data; skipped when it isn't installed at the usual path.

use er_tracker_core::data::{LotParam, Source};
use er_tracker_core::items::KEY_ITEMS;
use er_tracker_core::spoiler::{Placement, SpoilerLog};
use er_tracker_core::{data::GameData, Seed, Snapshot, SpoilerLevel};
use std::path::Path;

const RANDOMIZER: &str = r"F:\EldenRando\randomizer";

#[test]
fn rusty_key_on_a_normal_enemy() {
    let dir = Path::new(RANDOMIZER);
    if !dir.join("diste").exists() {
        eprintln!("randomizer not found, skipping");
        return;
    }
    let data = GameData::load(&dir.join("diste").join("Base")).unwrap();
    let log_path = SpoilerLog::newest_in(&dir.join("spoiler_logs")).unwrap();
    let mut log = SpoilerLog::load(&log_path).unwrap();

    // An enemy drop outside the usual key item locations: a scarab, with an
    // auto-generated description that names the enemy by entity ID.
    let (slot_idx, slot) = data
        .slots
        .iter()
        .enumerate()
        .find(|(_, s)| {
            s.has_tag("auto")
                && s.has_tag("enemy")
                && !s.has_tag("boss")
                && !s.has_tag("missable")
                && !s.entities.is_empty()
                && s.items.len() == 1
                && s.sources.iter().all(|src| matches!(src, Source::Lot { param: LotParam::Map, .. }))
        })
        .expect("an auto enemy-drop slot");
    let baseline = Seed::from_parts(GameData::load(&dir.join("diste").join("Base")).unwrap(), log.clone());
    assert!(!baseline.important.contains(&slot_idx), "test slot should start outside the tracked set");

    // Move the Rusty Key there, written the way the randomizer writes auto locations.
    log.placements.retain(|p| p.item != "Rusty Key");
    log.placements.push(Placement {
        item: "Rusty Key".into(),
        area: "Somewhere".into(),
        description: format!("From Some Enemy (#{}). Near Somewhere. Replaces {}.", slot.entities[0], slot.items[0]),
        replaces: slot.items[0].clone(),
        entity: Some(slot.entities[0]),
    });

    let seed = Seed::from_parts(data, log);
    assert!(seed.key_slots.iter().any(|&(i, c)| i == slot_idx && c == "rustykey"), "placement not matched to slot");
    assert!(seed.important.contains(&slot_idx), "enemy slot not tracked");

    let region = seed.data.area(&seed.data.slots[slot_idx].area).unwrap().region().to_string();
    let checked_in = |snap: &Snapshot| {
        let view = seed.view(snap, SpoilerLevel::AreaHints);
        view.regions.iter().find(|r| r.name == region).map(|r| r.checked).unwrap()
    };

    let before = checked_in(&Snapshot::default());
    let mut snap = Snapshot::default();
    let rusty = KEY_ITEMS.iter().find(|k| k.config == "rustykey").unwrap();
    snap.goods.insert(rusty.goods[0], 1);
    let after = checked_in(&snap);
    assert_eq!(after, before + 1, "owning the key should mark its enemy slot looted");
}
