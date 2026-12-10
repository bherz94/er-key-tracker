# After an Elden Ring patch

The overlay is built for specific `eldenring.exe` versions, currently 2.7.2.0 and
2.7.2.1. After a patch, the DLL still loads and draws, but the settings window (F7) shows
"game version X is not supported" and nothing is read from the game. That's intended:
reading with a stale memory layout would crash the game.

## Checklist

1. **Find the new version.**
   - Right-click `eldenring.exe` > Properties > Details,
     or run `(Get-Item "<game>\eldenring.exe").VersionInfo.FileVersion`.
   - The first line of `dll/er_key_tracker_log.txt` also shows it.
2. **Wait for fromsoftware-rs to support it.**
   - Look for a commit in https://github.com/vswarte/fromsoftware-rs that adds the
     version, in `crates/eldenring/src/rva` or the version table.
   - Without it, stop here. Guessing RVAs crashes the game.
3. **Update the dependency.**
   ```
   cargo update -p eldenring -p fromsoftware-shared
   ```
   - Then fix any compile errors, which usually mean renamed fields or getters in
     `overlay/src/game.rs`.
4. **Update `SUPPORTED_VERSIONS`** in `overlay/src/game.rs` to exactly the versions that
   revision supports. Read them from the crate's source; don't assume.
5. **Build and test.**
   ```
   cargo test --workspace
   cargo build --release -p er-key-tracker
   ```
   - Close the game, copy the DLL to `<randomizer>/dll/`, launch, and load a save.
   - In F7, check "Reading from: game memory (<new version>)".
   - Check that owned key items light up, and that picking something up updates the
     overlay.
6. **Icons.**
   - The cache in `dll/er_key_tracker_icons/` stays valid unless the patch changed icons.
     If one looks wrong, delete the folder and it is rebuilt on the next save load.
   - If extraction fails ("icons unavailable" in F7 or the log):
     - The archive layout or keys changed. The keys come from the randomizer exe, so a
       randomizer update usually brings new keys with it.
     - Run the `explore` example in `archive/` to see which step fails.
7. **Update the docs.** Record the new versions in `CLAUDE.md`, `README.md` and
   `docs/ARCHITECTURE.md` (D6).

## After a randomizer update

Usually no code change is needed, because logic comes from the randomizer's files. Check
the following:

- **Logic still loads.** Run the CLI on a new seed. Look for "Unrecognised logic names"
  and check that the gates read sensibly.
- **`KEY_ITEMS` is still complete.** New key items mean a new entry in
  `core/src/items.rs`, with goods IDs from `diste/Names/EquipParamGoods.txt`.
- **`RACE_TAGS` matches the presets.** Compare it with `DefaultPreset.LocationGroups` in
  `annotations.txt`.
- **Spoiler log format is unchanged:** "Options and seed:", "-- Hints for", "-- Spoilers:"
  and "-- End of item spoilers". Parsing lives in `core/src/spoiler.rs`.
- **Placements still match.** `--show-key-slots` should report 0 unmatched.
- **The randomizer exe still has the archive keys** (PEM strings). Icons depend on them.
