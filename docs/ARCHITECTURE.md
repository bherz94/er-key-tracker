# Architecture and decisions

Each decision records what was chosen, why, and what it costs. Dates are when it was
decided.

## Overview

```
randomizer files ──► core::Seed ──────────────┐
(annotations, itemslots,  (logic, slots,      │
 spoiler log)              key placements)    ▼
                                         Seed::view(Snapshot, SpoilerLevel) ──► View ──► overlay::ui
game process ──► overlay::game (FrameBegin task) ──► Snapshot
                 (inventory, event flags, map)        (goods, checked slots, map)
game archives ──► er-archive ──► overlay::icons ──► PNG cache ──► GPU textures
```

The render thread never touches game memory. It picks up the latest `Snapshot` from a
mutex, and recomputes the `View` only when the snapshot changes (about 2 to 7 ms).

## D1. Rust + hudhook, loaded through Mod Engine 2 (2026-12-10)

- **Chosen:** a Rust `cdylib`, with hudhook 0.9 (DX12 + Dear ImGui) for drawing. It is
  loaded via Mod Engine 2's `external_dlls`, the same way the randomizer loads
  `RandomizerCrashFix.dll`.
- **Why:**
  - Most existing Elden Ring memory-reading work is in Rust (fromsoftware-rs).
  - hudhook gives an overlay with no separate window, which works in fullscreen.
  - Mod Engine is already in the randomizer's launch path.
- **Cost:** DX12 only. The overlay is part of the game's frame, so it can't be captured
  apart from the game. A planned OBS browser-source output would solve that.

## D2. Our own DllMain instead of `hudhook!` (2026-12-10)

- **Problem:** hudhook 0.9.3's macro declares `DllMain` without a return value. Windows
  read garbage, Mod Engine logged "Failed to load DLL", and the randomizer showed
  "Launch failed".
- **Chosen:**
  - `overlay/src/lib.rs` defines `DllMain`, which always returns 1 and spawns a thread.
  - That thread waits for `CSTaskImp`, so the game is up, then applies hooks.
  - Everything runs under `catch_unwind`, and progress is logged to
    `er_key_tracker_log.txt`.

## D3. Logic from the randomizer's own data (2026-12-10)

- **Chosen:**
  - Parse `annotations.txt` (areas, events, config switches) and `itemslots.txt`
    (4379 slots), plus the seed's options line from the spoiler log.
  - Evaluate requirements with a fixed-point reachability pass (`Logic::reach`).
  - "Needs X" uses `Logic::costs`, an iterative relaxation that keeps the cheapest set of
    missing items per area. It replaced a recursive memo, which returned nothing on graph
    cycles.
- **Why:** the tracker agrees with the randomizer by construction, and new randomizer
  versions mostly just work.
- **Watch for:**
  - ConfigVars can be YAML booleans (`runes_randomania: true`). Accept both bool and
    string, or everything past Leyndell breaks.
  - `AND` binds tighter than `OR`.
  - DLC-tagged areas get `dlc AND ...`.
- **Known good on seed 1811313647**, with nothing owned:
  - Leyndell: "Needs 2 more Great Runes, Dectus Medallion (Left), Dectus Medallion (Right)".
  - Mountaintops: the same, plus Rold Medallion.
  - Haligtree: the same, plus both Haligtree medallions.
  - Shadow Realm: Dectus L+R, Pureblood Knight's Medal, then Mohg and Radahn.

## D4. Which locations count as important (2026-12-10)

- **Chosen:**
  - Slot tags from the randomizer's `DefaultPreset.LocationGroups`. That's `RACE_TAGS` in
    `tracker.rs`: always `racemode` and `boss`, plus `raceloc_*` groups by option.
  - `missable` slots are excluded, `minidungeon` ones with `nocaves`, and DLC areas
    without `dlc`.
  - **Plus every slot where this seed actually put a key item** (`Seed::key_slots`).
    Custom placement can put key items anywhere, including enemy drops.
- **Matching spoiler lines to slots:**
  - The vanilla item ("Replaces X") must match.
  - Then either the entity ID matches (auto descriptions: `(#10000495)` against
    `id 10000495` in DebugText), or the description starts with the slot's Text.
  - Prefer a slot in the same region.
  - On the reference seed, 28 of 28 placements match.

## D5. Detecting looted locations (2026-12-10)

- **Chosen, two signals OR-ed together:**
  - **Event flags.**
    - For each tracked slot, read `getItemFlagId` (or the per-item flags 01 to 08) from
      the live `ItemLotParam_map` / `ItemLotParam_enemy` rows. Shops use their flag from
      DebugText.
    - Check them in `CSEventFlagMan`.
    - The rows are read from the randomized params in memory, not from vanilla data.
  - **Ownership.**
    - A key-item slot counts as looted once the player owns that item
      (`Seed::infer_looted`).
    - Multi-copy items (Imbued Sword Key) count only once all copies are owned, because
      the inventory can't say which copy came from where.
- **Why:** some enemy drops have no flag. Every enemy that can hold a placed item is unique
  and drops through a flagged script lot, but ownership covers any gap anyway.
- **Test:** `core/tests/enemy_key_items.rs` moves the Rusty Key onto a scarab outside the
  important set.

## D6. Game reads pinned to one game build (2026-12-10)

- **Chosen:**
  - Use fromsoftware-rs from git, revision pinned in `Cargo.lock`. crates.io 0.14.0 only
    knows 2.6.2.0 and panics elsewhere.
  - `SUPPORTED_VERSIONS` in `game.rs` lists the exe versions that revision supports.
  - Reads run in a `CSTaskImp::run_recurring` task on `FrameBegin`, every 15 frames. The
    handle is `mem::forget`-ed, because dropping it unregisters the task.
- **Why:** a wrong layout or RVA crashes the game. On an unknown version the overlay still
  runs, but shows "game version X is not supported" and reads nothing.
- **Note:** `WorldChrMan`, `CSEventFlagMan` and `SoloParamRepository` are found by DLRF
  name. `GameDataMan` and the task system use per-version RVAs. That's why the version
  check comes first.
- **Pitfall:** `SoloParamRepository` exists at the title screen before its params are
  filled in. Reading then returns no rows, and the empty result would stick, as happened
  with icons and looted flags on the first in-game test. `params_loaded` waits until every
  base-game key item has an `EquipParamGoods` row.
- **Pitfall:** don't use `InventoryItemsData::items()` for ownership. It reads key items
  through `key_items_accessor`, whose length lags after a save loads, so already-owned key
  items only appeared once another was added (confirmed in game, 2026-12-10). `read_snapshot`
  reads `key_entries()` (own length), `current_key_entries()` and `normal_entries()`, and
  takes the maximum per goods ID.
- See `GAME_UPDATE.md`.

## D7. Item icons from the player's own archives (2026-12-10)

- **Chosen:**
  - `er-archive` decrypts `Data*.bhd` with RSA public keys read from
    `EldenRingRandomizer.exe`.
  - It then reads `/menu/low/00_solo.tpfbhd` + `.tpfbdt`, taking only the needed byte
    ranges of the 1.4 GB file and AES-decrypting where required.
  - It decompresses DCX (KRAK via the game's `oo2core_6_win64.dll`; ZSTD and DFLT in pure
    Rust) and pulls `MENU_Knowledge_<iconId>` out of each TPF.
  - Then it decodes BC1 to BC7 DDS, scales to 96 px, and caches PNGs in
    `dll/er_key_tracker_icons/<config>.png`.
  - The icon ID comes from `EquipParamGoods.iconId` in the game. Great Runes use the
    restored rune's icon.
- **Why:** the user wanted the real icons. Shipping them would mean redistributing game
  assets, and extracting from the user's own install avoids that.
- **Cost:**
  - One-time extraction of about 4 s after the first save load, using half the cores.
  - In debug-file mode (no params), icons only appear once a real session has filled the
    cache. Until then tiles show two-letter labels.
- To re-extract, delete `dll/er_key_tracker_icons/`.

## D8. UI defaults (2026-12-10)

- **Compact styles (round 2, after in-game feedback that the top-right grid was too wide):**
  - Four styles: By gate (default), Icon tower, Still needed, Status pill.
    Mock-ups are on the canvas, "Round 2" row.
  - The compact window sits on the **left edge** by default, under the HP, FP and
    stamina bars and above the quick slots. The expanded panel stays on the right.
  - Positions are saved in `er_key_tracker_layout.ini`. F8 (interact mode) lets you drag
    windows, and "Reset positions" restores the defaults.
  - `GATE_ITEMS` in `ui.rs` lists the items shown per gate. Open or closed always comes
    from the logic.
- **Status display:**
  - By default an item is only owned (colour) or not (greyed). Gates show access.
  - Reachability colours and "Needs X" are opt-in (`show_reachable`), at the user's
    request.
- **Spoiler levels:**
  - Logic only: the location list is "any important location".
  - Area hints: from the log's hint section.
  - Full: the exact spoiler line.
  - In logic-only mode, per-item lists all look the same, so the Areas tab is the useful
    view there.

## Design history

- Layout canvas, with the first mock-ups and sticky-note questions:
  https://claude.ai/artifact/DK6jjRrf1XJxris7NSXCTF
- Reference project (manual tracker, no autotracking):
  https://thevoiderling.itch.io/elden-ring-key-item-tracker

## D9. Pop-out as a local web page (2026-12-10)

- **Chosen:** the DLL serves the tracker at `http://localhost:7878` (`popout.rs`,
  `popout.html`). It binds 127.0.0.1 only. The page polls `/state.json` twice a second and
  loads icons from `/icons/<config>.png`, served from the cache. Only known item names
  are accepted, so a request can never become a file path.
- **Why:** one feature covers both a second monitor and OBS (Browser Source; `?obs` makes
  the background transparent). No extra program to start, and nothing extra to inject.
- **Spoilers:** the page shows owned items and access only, never item locations, so it
  is safe to show on stream.
- Settings: `popout` (default on), `popout_port`. The F7 window has "Open in browser".
- **Panels (v2):** Key items, Access, Check tracker (regions with progress, click for
  every location, ticked when looted), Where to look, History (this session), Last found.
  Each can be toggled in the page's Options and is saved in localStorage. URL overrides for
  OBS scenes: `?obs&panels=items,access&size=s&spoilers=off`.
- **Spoilers on the page are separate from in game.** The page asks
  `/state.json?spoilers=off|hints|full&reach=0|1` and the server computes the view at that
  level per request (a few ms). The default is off.
- **Hover lists:** hovering a region (in game: Areas tab; on the page: Check tracker) lists
  its unlooted locations, reachable ones first. Below full spoilers, a key item slot outside
  the usual pool (`Seed::extra`, custom placements) is listed as "A custom-placed location"
  until looted, so its name can't give the placement away.
- Location labels come from `Slot::label()`: the slot's Text, or "Where <vanilla item> was,
  by <grace>" for auto-generated slots, whose Text is placeholder "aaaa…".

## Open ideas

- Map-based "you are here" highlighting needs better map-to-region coverage for DLC tiles.
- Hotkeys are limited to F1 to F12 (`key_of` in `lib.rs`).
