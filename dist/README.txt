Elden Ring Randomizer Key Item Tracker
======================================

An in-game overlay for thefifthmatt's Elden Ring Item and Enemy Randomizer
(made for randomizer v0.12.2). It reads your seed's settings, the randomizer's
own logic and your game, and shows:

- which key items and Great Runes you have,
- which gates are open (Leyndell, Mountaintops, Haligtree, Farum Azula, ...),
- the important locations left in each region,
- what a merchant sells, once you own their bell bearing or bought something there.

Requirements
------------
- Elden Ring 2.7.2.0 / 2.7.2.1 (Steam). On any other game version the overlay still
  shows, but reading the game is switched off instead of risking a crash.
- thefifthmatt's Elden Ring Item and Enemy Randomizer, with a generated seed.

Install
-------
1. Close Elden Ring.
2. Copy er_key_tracker.dll into the randomizer's "dll" folder
   (the folder next to EldenRingRandomizer.exe).
3. In the randomizer: Misc Options > "Add dll mod" > pick er_key_tracker.dll.
4. Click "Run with set seed" (as usual).

On first start, er_key_tracker.toml (settings) and er_key_tracker_log.txt (log) appear
next to the DLL. Item icons are extracted from your own game files after the first
save load and cached in er_key_tracker_icons\.

To update: close the game and replace er_key_tracker.dll. Your settings are kept.

Hotkeys (change them in er_key_tracker.toml)
--------------------------------------------
  F9   Show / hide
  F10  Compact / expanded
  F8   Move & click mode (mouse cursor, drag panels; blocks game input)
  F7   Settings: spoiler level, what to show, layout

Spoilers
--------
In settings (F7) choose how much the tracker may tell you:
  Logic only   which areas can hold key items
  Area hints   the spoiler log's hints ("In Limgrave")
  Full         exact locations
It never shows more than the level you chose.

Second monitor / OBS
--------------------
While the game runs, open http://localhost:7878 in a browser, or use "Open in browser"
in settings. For OBS, add a Browser Source with http://localhost:7878/?obs
(transparent background). It is only reachable from your own PC. When the game is
closed the page keeps the last state and says "game closed"; it reconnects by itself.

Troubleshooting
---------------
- Nothing shows: check er_key_tracker_log.txt next to the DLL, and the Mod Engine log
  in diste\ModEngine\modengine2\logs\ ("Failed to load DLL").
- Settings (F7) show "Reading from: ..." with the game version, or why reads are off.
- The tracker uses the newest spoiler log in spoiler_logs\. If you generated a new
  seed, restart the game through "Run with set seed".

License: MIT (see LICENSE.txt). This package contains no game files.
