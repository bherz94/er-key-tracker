//! A merchant's stock shows once the player owns its bell bearing or bought something
//! there, and not before. Uses the real randomizer data; skipped when it isn't installed.

use er_tracker_core::{Seed, Snapshot, SpoilerLevel};
use std::path::Path;

const RANDOMIZER: &str = r"F:\EldenRando\randomizer";

fn stock_of(seed: &Seed, snap: &Snapshot, slot: usize) -> Option<Vec<(String, bool)>> {
    let label = seed.data.slots[slot].label();
    let view = seed.view(snap, SpoilerLevel::LogicOnly);
    let row = view.regions.iter().flat_map(|r| &r.locations).find(|l| l.label == label)?;
    row.stock.as_ref().map(|s| s.iter().map(|x| (x.name.clone(), x.bought)).collect())
}

#[test]
fn bearing_or_purchase_reveals_stock() {
    let dir = Path::new(RANDOMIZER);
    if !dir.join("diste").exists() {
        eprintln!("randomizer not found, skipping");
        return;
    }
    let seed = Seed::load(dir, None).unwrap();
    assert!(seed.shops.len() > 10, "expected the race shops to be tracked");

    // Every shop's placements fill its rows, and most merchants have their own bearing.
    for sh in &seed.shops {
        assert!(!sh.stock.is_empty(), "no stock matched for {}", seed.data.slots[sh.slot].text);
    }
    let with_bearing = seed.shops.iter().filter(|s| !s.bearing_slots.is_empty()).count();
    assert!(with_bearing >= seed.shops.len() - 4, "only {with_bearing} shops have a bearing");
    // A bearing belongs to one merchant (Kale's shop slots count as one merchant).
    for sh in &seed.shops {
        assert!(sh.bearing_slots.len() <= 1, "{} has several bearings", seed.data.slots[sh.slot].text);
    }

    // A shop whose label is unique (Kale has two slots with the same text).
    let unique = |slot: usize| seed.shops.iter().filter(|o| seed.data.slots[o.slot].text == seed.data.slots[slot].text).count() == 1;
    let sh = seed.shops.iter().find(|s| !s.bearing_slots.is_empty() && s.stock.len() > 3 && unique(s.slot)).unwrap();
    let nothing = Snapshot::default();
    assert!(stock_of(&seed, &nothing, sh.slot).is_none(), "stock shown before the shop was seen");

    let mut with_bearing = Snapshot::default();
    with_bearing.bearings.insert(sh.bearing_slots[0]);
    let stock = stock_of(&seed, &with_bearing, sh.slot).expect("bearing should reveal the stock");
    assert_eq!(stock.len(), sh.stock.len());
    assert!(stock.iter().all(|(_, bought)| !bought));

    let row = sh.stock.iter().find_map(|it| it.shop_id).unwrap();
    let mut bought = Snapshot::default();
    bought.shop_bought.insert(row);
    let stock = stock_of(&seed, &bought, sh.slot).expect("a purchase should reveal the stock");
    assert_eq!(stock.iter().filter(|(_, b)| *b).count(), 1);
}
