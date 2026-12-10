//! Desktop check of the tracker logic against a real seed.
//!
//! Usage:
//!   er-tracker-cli <randomizer dir> [--log <spoiler log>] [--own "Rusty Key,Morgott's Great Rune,..."]
//!                  [--spoilers off|hints|full]
//!
//! `--own` pretends the player has those key items (repeat a name for extra copies).

use anyhow::{bail, Result};
use er_tracker_core::items::KEY_ITEMS;
use er_tracker_core::{Seed, Snapshot, SpoilerLevel, Status};
use std::path::PathBuf;

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let mut dir: Option<PathBuf> = None;
    let mut log: Option<PathBuf> = None;
    let mut own = String::new();
    let mut level = SpoilerLevel::AreaHints;
    while let Some(a) = args.next() {
        match a.as_str() {
            "--log" => log = args.next().map(PathBuf::from),
            "--own" => own = args.next().unwrap_or_default(),
            "--spoilers" => {
                level = match args.next().as_deref() {
                    Some("off") => SpoilerLevel::LogicOnly,
                    Some("full") => SpoilerLevel::Full,
                    _ => SpoilerLevel::AreaHints,
                }
            }
            "--show-key-slots" | "--locations" | "--shops" => {}
            _ => dir = Some(PathBuf::from(a)),
        }
    }
    let Some(dir) = dir else { bail!("usage: er-tracker-cli <randomizer dir> [--log file] [--own \"A,B\"] [--spoilers off|hints|full] [--show-key-slots] [--locations] [--shops]") };

    let t = std::time::Instant::now();
    let seed = Seed::load(&dir, log.as_deref())?;
    println!(
        "Loaded {} areas, {} events, {} slots ({} important) from {} in {:?}",
        seed.data.areas.len(),
        seed.data.events.len(),
        seed.data.slots.len(),
        seed.important.len(),
        seed.log.path.display(),
        t.elapsed()
    );

    println!(
        "Key item placements matched to slots: {} ({} unmatched)",
        seed.key_slots.len(),
        seed.unmatched.len()
    );
    for u in &seed.unmatched {
        println!("  unmatched: {u}");
    }
    if std::env::args().any(|a| a == "--show-key-slots") {
        for (i, config) in &seed.key_slots {
            let s = &seed.data.slots[*i];
            println!("  {config:<30} slot {i:>4} area {:<28} tags [{}] {}", s.area, s.tags.join(" "), s.text);
        }
    }

    if std::env::args().any(|a| a == "--shops") {
        println!("\nShops ({}):", seed.shops.len());
        for sh in &seed.shops {
            let s = &seed.data.slots[sh.slot];
            let rows = s.sources.iter().filter(|x| matches!(x, er_tracker_core::data::Source::Shop { .. })).count();
            let bearings: Vec<String> = sh.bearing_slots.iter().map(|b| seed.data.slots[*b].items.join("/")).collect();
            println!("  slot {:>4} {} · {}/{} rows matched · bearing: {}", sh.slot, s.text, sh.stock.len(), rows, if bearings.is_empty() { "none".into() } else { bearings.join(", ") });
            for it in &sh.stock {
                println!("        {}{}", it.name, if it.key.is_some() { "  [KEY]" } else { "" });
            }
        }
    }

    let mut snap = Snapshot::default();
    for name in own.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let Some(def) = KEY_ITEMS.iter().find(|k| k.name.eq_ignore_ascii_case(name)) else {
            bail!("unknown key item {name:?}");
        };
        *snap.goods.entry(def.goods[0]).or_default() += 1;
    }

    let t = std::time::Instant::now();
    let view = seed.view(&snap, level);
    println!("View computed in {:?}\n", t.elapsed());

    println!("Seed {}  ·  Great Runes {}/{}", view.seed, view.runes_owned, view.runes_needed);
    for g in &view.gates {
        println!("  [{}] {:<14} {}", if g.open { "open" } else { "    " }, g.label, g.detail);
    }

    println!("\nKey items:");
    for k in &view.keys {
        let st = match k.status {
            Status::Owned => "OWNED",
            Status::Reachable => "reach",
            Status::Locked => "lock ",
        };
        let count = if k.copies > 1 { format!(" {}/{}", k.owned, k.copies) } else { String::new() };
        println!("  {st} {}{count}", k.def.name);
        if k.status != Status::Owned {
            for l in &k.locations {
                println!(
                    "        {} {} · {} left · {} {}",
                    if l.reachable { "->" } else { "  " },
                    l.title,
                    l.remaining,
                    l.detail,
                    l.blocker
                );
            }
        }
    }

    println!("\nRegions (important locations):");
    for r in &view.regions {
        let locked = if r.locked_by.is_empty() { String::new() } else { format!(" · locked by {}", r.locked_by.join(", ")) };
        println!("  {:<32} {:>3}/{:<3} checked · {:>3} open{locked}", r.name, r.checked, r.total, r.open);
        if std::env::args().any(|a| a == "--locations") {
            for l in &r.locations {
                println!("      [{}] {}{}", if l.checked { "x" } else { " " }, l.label, if l.reachable { "" } else { "  (locked)" });
            }
        }
    }

    if !view.unknown_names.is_empty() {
        println!("\nNames the logic did not recognise: {}", view.unknown_names.join(", "));
    }
    Ok(())
}
