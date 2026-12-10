# Elden Ring randomizer key item tracker

An in-game overlay for thefifthmatt's Elden Ring Item and Enemy Randomizer. It
reads your seed's settings and the randomizer's own logic, then shows which key
items you have, which gates are open (Leyndell, Mountaintops, Haligtree, ...) and
where the items you still need can be.

## Layout

| Crate     | What it is |
|-----------|------------|
| `core`    | Reads `diste/Base/annotations.txt`, `itemslots.txt` and the spoiler log; evaluates the logic; builds the view. No game code. |
| `cli`     | Prints the view for a seed from the desktop, for testing the logic. |
| `archive` | Reads the player's own game archives, only to extract the item icons. |
| `overlay` | The DLL: a hudhook (DX12 + Dear ImGui) overlay that reads the game and draws the tracker. |

Design decisions: `docs/ARCHITECTURE.md`. After a game patch: `docs/GAME_UPDATE.md`.

## Build

Needs Rust (MSVC toolchain).

```
cargo test -p er-tracker-core
cargo run -p er-tracker-cli -- F:\EldenRando\randomizer --own "Rusty Key,Morgott's Great Rune"
cargo build --release -p er-key-tracker
```

## Download

Ready-built zips are on the GitHub Releases page; `README.txt` inside explains the install.

## Release (maintainers)

CI (`.github/workflows/ci.yml`) tests and packages every push to `main`; the zip is kept as a build artifact.
To publish a release, bump `version` in the root `Cargo.toml`, commit, then tag and push:

```
git tag v0.1.0
git push origin main v0.1.0
```

`.github/workflows/release.yml` checks the tag matches `Cargo.toml`, builds, and attaches
`er-key-tracker-<version>.zip` (DLL, `dist/README.txt`, license) to a GitHub Release.
`scripts/package.ps1` makes the same zip locally in `target/package/`.

## Install

1. Close Elden Ring, then copy `target/release/er_key_tracker.dll` to `<randomizer>/dll/`.
2. In the randomizer: Misc Options > "Add dll mod", pick the DLL, then click "Run with set seed"
   (this regenerates `config_eldenringrandomizer.toml`; don't edit that file by hand).
3. Launch. `er_key_tracker.toml` appears next to the DLL on first run, and
   `er_key_tracker_log.txt` logs startup. Item icons are extracted from your game files
   after the first save load and cached in `er_key_tracker_icons/`.

## Hotkeys (change them in `er_key_tracker.toml`)

| Key | Does |
|-----|------|
| F9  | Show / hide |
| F10 | Compact / expanded |
| F8  | Move & click mode: mouse cursor, blocks game input, drag panels anywhere |
| F7  | Settings |

## Pop-out (second monitor, OBS)

While the game runs, open http://localhost:7878 in a browser (or use "Open in browser" in
settings). For OBS, add a Browser Source with `http://localhost:7878/?obs` (transparent
background). It shows owned items and access only, no locations.

## Testing without game reads

Create `er_key_tracker_debug.txt` next to the DLL with one key item name per line.
The overlay then uses that file instead of game memory and reloads it when it changes.

## Game reads

The overlay reads the game through [fromsoftware-rs](https://github.com/vswarte/fromsoftware-rs) (git main, pinned in Cargo.lock), on a task in the game's own frame loop:

- inventory: `WorldChrMan.main_player -> PlayerGameData -> EquipInventoryData` (goods only),
- looted locations: `ItemLotParam_map/_enemy.getItemFlagId` and shop flags, checked in `CSEventFlagMan`,
- current map: the player's `current_block_id`.

Those memory layouts only match one game build. The DLL checks `eldenring.exe`'s version first and turns game reads off for anything but 2.7.2.0 / 2.7.2.1, instead of crashing. After a game patch, update the `eldenring` dependency (`cargo update -p eldenring`) and the version list in `overlay/src/game.rs`.

## License

MIT, see `LICENSE`. Contains no game files: icons are extracted at runtime from your own game install.
