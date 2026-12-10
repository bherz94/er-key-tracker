//! Drawing: compact styles A/B/C, the expanded panel, settings and toasts.
//!
//! Key items show as the game's own icons: in colour once owned, greyed out until
//! then. Reachability (blue) only shows when `show_reachable` is on; gates always
//! show whether you have access.

use crate::icons::Icons;
use crate::settings::{CompactStyle, Settings, Spoilers};
use er_tracker_core::items::KeyGroup;
use er_tracker_core::tracker::KeyView;
use er_tracker_core::{Status, View};
use hudhook::imgui::{Condition, DrawListMut, StyleColor, TreeNodeFlags, Ui, WindowFlags};

pub const GOLD: [f32; 4] = [0.906, 0.812, 0.561, 1.0];
pub const BLUE: [f32; 4] = [0.561, 0.757, 0.941, 1.0];
pub const GREEN: [f32; 4] = [0.624, 0.863, 0.671, 1.0];
pub const DIM: [f32; 4] = [0.541, 0.506, 0.439, 1.0];
pub const TEXT: [f32; 4] = [0.925, 0.902, 0.847, 1.0];
pub const MUTED: [f32; 4] = [0.639, 0.604, 0.533, 1.0];

const OWNED_BG: [f32; 4] = [0.169, 0.141, 0.086, 0.9];
const OWNED_BORDER: [f32; 4] = [0.776, 0.651, 0.353, 1.0];
const REACH_BG: [f32; 4] = [0.086, 0.129, 0.173, 0.9];
const REACH_BORDER: [f32; 4] = [0.239, 0.353, 0.471, 1.0];
const LOCK_BG: [f32; 4] = [0.090, 0.082, 0.067, 0.85];
const LOCK_BORDER: [f32; 4] = [0.184, 0.165, 0.133, 1.0];

/// Window positions come from imgui's ini file once moved. `Always` puts them back
/// at the defaults (the "Reset positions" button).
pub struct Layout {
    pub cond: Condition,
}

/// The status to show: without `show_reachable`, reachable counts as not owned.
fn shown(k: &KeyView, s: &Settings) -> Status {
    match k.status {
        Status::Reachable if !s.show_reachable => Status::Locked,
        st => st,
    }
}

fn status_color(st: Status) -> [f32; 4] {
    match st {
        Status::Owned => GOLD,
        Status::Reachable => BLUE,
        Status::Locked => DIM,
    }
}

fn status_word(k: &KeyView, s: &Settings) -> String {
    match shown(k, s) {
        Status::Owned => "Owned".into(),
        _ if k.copies > 1 => format!("{} of {}", k.owned, k.copies),
        Status::Reachable => "Reachable".into(),
        Status::Locked if s.show_reachable => "Locked".into(),
        Status::Locked => "Missing".into(),
    }
}

/// The key items the settings say to show, in display order.
fn shown_keys<'a>(view: &'a View, s: &Settings) -> impl Iterator<Item = &'a KeyView> + 'a {
    let (runes, base, dlc) = (s.show_runes, s.show_key_items, s.show_dlc);
    view.keys.iter().filter(move |k| match k.def.group {
        KeyGroup::GreatRune => runes,
        KeyGroup::Base => base,
        KeyGroup::Dlc => dlc,
    })
}

fn hud_flags(interact: bool) -> WindowFlags {
    let mut f = WindowFlags::NO_TITLE_BAR
        | WindowFlags::NO_RESIZE
        | WindowFlags::ALWAYS_AUTO_RESIZE
        | WindowFlags::NO_SCROLLBAR
        | WindowFlags::NO_COLLAPSE
        | WindowFlags::NO_FOCUS_ON_APPEARING
        | WindowFlags::NO_NAV;
    if !interact {
        f |= WindowFlags::NO_INPUTS;
    }
    f
}

fn runes_text(view: &View) -> String {
    format!("Great Runes {} / {}", view.runes_owned, view.runes_needed)
}

/// One key item tile: the game's icon (colour when owned, grey when not), or a
/// two-letter label until icons are loaded. Shows "n/m" for items with copies.
fn tile(ui: &Ui, dl: &DrawListMut, k: &KeyView, icons: &Icons, size: f32, s: &Settings) {
    let p = ui.cursor_screen_pos();
    let q = [p[0] + size, p[1] + size];
    let st = shown(k, s);
    let (bg, border, thick) = match st {
        Status::Owned => (OWNED_BG, OWNED_BORDER, 1.5),
        Status::Reachable => (REACH_BG, REACH_BORDER, 1.0),
        Status::Locked => (LOCK_BG, LOCK_BORDER, 1.0),
    };
    dl.add_rect(p, q, bg).filled(true).rounding(6.0).build();
    match icons.loaded.get(k.def.config) {
        Some(icon) => {
            let pad = size * 0.06;
            let tex = if st == Status::Owned { icon.color } else { icon.grey };
            dl.add_image(tex, [p[0] + pad, p[1] + pad], [q[0] - pad, q[1] - pad]).build();
        }
        None => {
            let t = ui.calc_text_size(k.def.mono);
            dl.add_text([p[0] + (size - t[0]) / 2.0, p[1] + (size - t[1]) / 2.0], status_color(st), k.def.mono);
        }
    }
    dl.add_rect(p, q, border).rounding(6.0).thickness(thick).build();
    if k.copies > 1 {
        let c = format!("{}/{}", k.owned, k.copies);
        let t = ui.calc_text_size(&c);
        let at = [q[0] - t[0] - 3.0, q[1] - t[1] - 1.0];
        dl.add_rect([at[0] - 2.0, at[1]], [q[0] - 1.0, q[1] - 1.0], [0.0, 0.0, 0.0, 0.65]).filled(true).rounding(3.0).build();
        dl.add_text(at, if k.owned >= k.copies { GOLD } else { TEXT }, &c);
    }
    ui.dummy([size, size]);
    if ui.is_item_hovered() {
        ui.tooltip_text(format!("{} · {}", k.def.name, status_word(k, s)));
    }
}

fn small_icon(ui: &Ui, k: &KeyView, icons: &Icons, size: f32, s: &Settings) {
    let dl = ui.get_window_draw_list();
    let p = ui.cursor_screen_pos();
    match icons.loaded.get(k.def.config) {
        Some(icon) => {
            let tex = if shown(k, s) == Status::Owned { icon.color } else { icon.grey };
            dl.add_image(tex, p, [p[0] + size, p[1] + size]).build();
        }
        None => {
            dl.add_text(p, status_color(shown(k, s)), k.def.mono);
        }
    }
    ui.dummy([size, size]);
}

fn drag_hint(ui: &Ui, interact: bool, s: &Settings) {
    if interact {
        ui.text_colored(MUTED, format!("Drag to move · {} when done", s.key_interact));
    }
}

pub fn compact(ui: &Ui, view: &View, s: &Settings, icons: &Icons, interact: bool, layout: &Layout) {
    let display = ui.io().display_size;
    // Left edge, just under the HP / FP / stamina bars and well above the quick slots.
    let mut w = ui
        .window("##tracker_left")
        .position([display[0] * 0.014, display[1] * 0.09], layout.cond)
        .bg_alpha(s.opacity)
        .flags(hud_flags(interact));
    if interact {
        w = w.bg_alpha(s.opacity.max(0.9));
    }
    w.build(|| {
        ui.set_window_font_scale(s.scale);
        drag_hint(ui, interact, s);
        match s.compact_style {
            CompactStyle::Tower => tower(ui, view, s, icons),
            CompactStyle::Needed => needed(ui, view, s, icons),
            CompactStyle::Gates => by_gate(ui, view, s, icons),
            CompactStyle::Pill => pill(ui, view, s, icons),
        }
        if interact {
            // Outline so it's clear which box is being dragged.
            let dl = ui.get_window_draw_list();
            let p = ui.window_pos();
            let sz = ui.window_size();
            dl.add_rect(p, [p[0] + sz[0], p[1] + sz[1]], GOLD).rounding(4.0).thickness(1.5).build();
        }
    });
}

fn short_gate(label: &str) -> &str {
    match label {
        "Mountaintops" => "Mountains",
        "Farum Azula" => "Farum",
        "Ashen Capital" => "Ashen",
        "Shadow Realm" => "Shadow",
        l => l,
    }
}

/// Small text at a fraction of the panel's font size.
fn small(ui: &Ui, s: &Settings, color: [f32; 4], text: impl AsRef<str>) {
    ui.set_window_font_scale(s.scale * 0.82);
    ui.text_colored(color, text);
    ui.set_window_font_scale(s.scale);
}

/// Filled dot when open, ring when not, then the label.
fn gate_dot(ui: &Ui, s: &Settings, open: bool, label: &str, tip: &str) {
    let dl = ui.get_window_draw_list();
    let p = ui.cursor_screen_pos();
    let h = ui.text_line_height() * 0.82;
    let color = if open { GREEN } else { DIM };
    let c = [p[0] + 4.0, p[1] + h / 2.0 + 1.0];
    if open {
        dl.add_circle(c, 3.0 * s.scale, color).filled(true).build();
    } else {
        dl.add_circle(c, 3.0 * s.scale, color).build();
    }
    ui.dummy([10.0, h]);
    ui.same_line_with_spacing(0.0, 3.0);
    small(ui, s, color, label);
    if ui.is_item_hovered() && !tip.is_empty() {
        ui.tooltip_text(tip);
    }
}

fn header(ui: &Ui, view: &View, s: &Settings, right: &str) {
    ui.text_colored(GOLD, format!("Runes {}/{}", view.runes_owned, view.runes_needed));
    if !right.is_empty() {
        ui.same_line();
        let w = ui.calc_text_size(right)[0] * 0.82;
        let avail = ui.content_region_avail()[0];
        ui.set_cursor_pos([ui.cursor_pos()[0] + (avail - w).max(0.0), ui.cursor_pos()[1] + 2.0]);
        small(ui, s, MUTED, right);
    }
}

fn icon_rows(ui: &Ui, keys: &[&KeyView], per_row: usize, size: f32, icons: &Icons, s: &Settings) {
    let dl = ui.get_window_draw_list();
    for (i, k) in keys.iter().enumerate() {
        if i % per_row != 0 {
            ui.same_line_with_spacing(0.0, 4.0 * s.scale);
        }
        tile(ui, &dl, k, icons, size, s);
    }
}

fn owned_count(view: &View, s: &Settings) -> String {
    let total = shown_keys(view, s).count();
    let have = shown_keys(view, s).filter(|k| k.status == Status::Owned).count();
    format!("{have}/{total}")
}

/// L1: every key item as an icon, 4 across, with gates as two columns of dots.
fn tower(ui: &Ui, view: &View, s: &Settings, icons: &Icons) {
    header(ui, view, s, &owned_count(view, s));
    if s.show_gates {
        let col = 78.0 * s.scale;
        for (i, g) in view.gates.iter().enumerate() {
            if i % 2 == 1 {
                ui.same_line_with_pos(col);
            }
            gate_dot(ui, s, g.open, short_gate(g.label), &gate_tip(g));
        }
    }
    ui.separator();
    let size = 34.0 * s.scale;
    for group in [KeyGroup::GreatRune, KeyGroup::Base, KeyGroup::Dlc] {
        let keys: Vec<&KeyView> = shown_keys(view, s).filter(|k| k.def.group == group).collect();
        if !keys.is_empty() {
            icon_rows(ui, &keys, 4, size, icons, s);
            ui.dummy([0.0, 2.0 * s.scale]);
        }
    }
}

fn gate_tip(g: &er_tracker_core::tracker::Gate) -> String {
    if g.open {
        format!("{} · you have access", g.label)
    } else {
        format!("{} · {}", g.label, g.detail)
    }
}

/// L2: what's still missing, with icon and name; found items as a strip of small icons.
fn needed(ui: &Ui, view: &View, s: &Settings, icons: &Icons) {
    let furthest = view.gates.iter().rev().find(|g| g.open).map(|g| format!("{} open", g.label)).unwrap_or_default();
    ui.text_colored(GOLD, format!("Runes {}/{}", view.runes_owned, view.runes_needed));
    if s.show_gates && !furthest.is_empty() {
        ui.same_line();
        small(ui, s, GREEN, &furthest);
    }
    let missing: Vec<&KeyView> = shown_keys(view, s).filter(|k| k.status != Status::Owned).collect();
    small(ui, s, MUTED, format!("Still needed · {}", missing.len()));
    let size = 22.0 * s.scale;
    for k in &missing {
        small_icon(ui, k, icons, size, s);
        ui.same_line();
        let label = if k.copies > 1 { format!("{} {}/{}", k.def.name, k.owned, k.copies) } else { k.def.name.to_string() };
        let y = ui.cursor_pos()[1];
        ui.set_cursor_pos([ui.cursor_pos()[0], y + (size - ui.text_line_height() * 0.82) / 2.0]);
        small(ui, s, if shown(k, s) == Status::Reachable { BLUE } else { TEXT }, label);
    }
    if missing.is_empty() {
        ui.text_colored(GOLD, "Everything found");
    }
    let found: Vec<&KeyView> = shown_keys(view, s).filter(|k| k.status == Status::Owned).collect();
    if !found.is_empty() {
        ui.separator();
        small(ui, s, MUTED, "Found");
        let size = 20.0 * s.scale;
        for (i, k) in found.iter().enumerate() {
            if i % 8 != 0 {
                ui.same_line_with_spacing(0.0, 3.0 * s.scale);
            }
            small_icon(ui, k, icons, size, s);
            if ui.is_item_hovered() {
                ui.tooltip_text(k.def.name);
            }
        }
    }
}

/// The key items each gate needs, as the randomizer's logic requires them.
/// Gates without items of their own (Farum Azula, Ashen Capital) aren't listed.
const GATE_ITEMS: &[(&str, &[&str], &str)] = &[
    ("Leyndell", &["dectusmedallionleft", "dectusmedallionright"], ""),
    ("Mountaintops", &["roldmedallion"], ""),
    ("Haligtree", &["haligtreesecretmedallionleft", "haligtreesecretmedallionright"], ""),
    ("Shadow Realm", &["purebloodknightsmedal"], "+ Mohg, Radahn"),
];

/// L3: one row per gate with the items it needs, then Great Runes and other keys.
fn by_gate(ui: &Ui, view: &View, s: &Settings, icons: &Icons) {
    let size = 26.0 * s.scale;
    let key = |c: &str| view.keys.iter().find(|k| k.def.config == c);
    let width = 170.0 * s.scale;
    for (label, items, extra) in GATE_ITEMS {
        let Some(g) = view.gates.iter().find(|g| g.label == *label) else { continue };
        let row: Vec<&KeyView> = items.iter().filter_map(|c| key(c)).collect();
        let mut missing = row.iter().filter(|k| k.status != Status::Owned).count();
        if *label == "Leyndell" {
            missing += view.runes_needed.saturating_sub(view.runes_owned);
        }
        let state = if g.open {
            "open".to_string()
        } else if missing > 0 {
            format!("{missing} missing")
        } else {
            "locked".to_string()
        };
        let color = if g.open { GREEN } else { DIM };
        gate_dot(ui, s, g.open, label, &gate_tip(g));
        ui.same_line_with_pos(width - ui.calc_text_size(&state)[0] * 0.82);
        small(ui, s, color, &state);
        let dl = ui.get_window_draw_list();
        if *label == "Leyndell" {
            // The rune requirement as a count, then the medallions.
            let t = format!("{}/{}", view.runes_owned, view.runes_needed);
            let p = ui.cursor_screen_pos();
            let q = [p[0] + size, p[1] + size];
            let done = view.runes_owned >= view.runes_needed;
            dl.add_rect(p, q, if done { [0.169, 0.141, 0.086, 0.9] } else { [0.090, 0.082, 0.067, 0.85] }).filled(true).rounding(5.0).build();
            dl.add_rect(p, q, if done { [0.776, 0.651, 0.353, 1.0] } else { [0.184, 0.165, 0.133, 1.0] }).rounding(5.0).build();
            let ts = ui.calc_text_size(&t);
            dl.add_text([p[0] + (size - ts[0]) / 2.0, p[1] + (size - ts[1]) / 2.0], if done { GOLD } else { DIM }, &t);
            ui.dummy([size, size]);
            if ui.is_item_hovered() {
                ui.tooltip_text(format!("Great Runes: {} of {} needed", view.runes_owned, view.runes_needed));
            }
            ui.same_line_with_spacing(0.0, 3.0 * s.scale);
        }
        for (i, k) in row.iter().enumerate() {
            if i > 0 {
                ui.same_line_with_spacing(0.0, 3.0 * s.scale);
            }
            tile(ui, &dl, k, icons, size, s);
        }
        if !extra.is_empty() && !g.open {
            ui.same_line();
            let y = ui.cursor_pos()[1];
            ui.set_cursor_pos([ui.cursor_pos()[0], y + (size - ui.text_line_height() * 0.82) / 2.0]);
            small(ui, s, MUTED, extra);
        }
        ui.dummy([0.0, 2.0 * s.scale]);
    }
    ui.separator();
    if s.show_runes {
        small(ui, s, MUTED, format!("Great Runes {} of 7", view.runes_owned));
        let runes: Vec<&KeyView> = view.keys.iter().filter(|k| k.def.group == KeyGroup::GreatRune).collect();
        icon_rows(ui, &runes, 7, 21.0 * s.scale, icons, s);
    }
    let in_gates = |c: &str| GATE_ITEMS.iter().any(|(_, items, _)| items.contains(&c));
    let others: Vec<&KeyView> = shown_keys(view, s).filter(|k| k.def.group != KeyGroup::GreatRune && !in_gates(k.def.config)).collect();
    if !others.is_empty() {
        small(ui, s, MUTED, "Other keys");
        icon_rows(ui, &others, 6, size, icons, s);
    }
}

/// C: one line: runes, furthest open gate, and the items owned so far.
fn pill(ui: &Ui, view: &View, s: &Settings, icons: &Icons) {
    ui.text_colored(GOLD, runes_text(view));
    if s.show_gates {
        if let Some(g) = view.gates.iter().rev().find(|g| g.open) {
            ui.same_line();
            ui.text_colored(GREEN, format!("· {}", g.label));
        }
    }
    let total = shown_keys(view, s).count();
    let have = shown_keys(view, s).filter(|k| k.status == Status::Owned).count();
    ui.same_line();
    ui.text_colored(TEXT, format!("· {have}/{total} key items"));
    let size = ui.text_line_height() * 1.3;
    for k in shown_keys(view, s).filter(|k| k.status == Status::Owned) {
        ui.same_line_with_spacing(0.0, 2.0);
        let y = ui.cursor_pos()[1];
        ui.set_cursor_pos([ui.cursor_pos()[0], y - (size - ui.text_line_height()) / 2.0]);
        small_icon(ui, k, icons, size, s);
        if ui.is_item_hovered() {
            ui.tooltip_text(k.def.name);
        }
    }
}

pub enum PanelAction {
    None,
    OpenSettings,
}

pub fn expanded(ui: &Ui, view: &View, s: &Settings, icons: &Icons, interact: bool, layout: &Layout) -> PanelAction {
    let mut action = PanelAction::None;
    let display = ui.io().display_size;
    let mut flags = WindowFlags::NO_COLLAPSE | WindowFlags::NO_FOCUS_ON_APPEARING;
    if !interact {
        flags |= WindowFlags::NO_INPUTS;
    }
    ui.window("Key item tracker##tracker_panel")
        .position([display[0] - 24.0, 300.0], layout.cond)
        .position_pivot([1.0, 0.0])
        .size([440.0, (display[1] - 340.0).max(300.0)], layout.cond)
        .bg_alpha(s.opacity)
        .flags(flags)
        .build(|| {
            ui.set_window_font_scale(s.scale);
            ui.text_colored(MUTED, format!("Seed {}", view.seed));
            ui.same_line();
            ui.text_colored(BLUE, match s.spoilers {
                Spoilers::Logic => "· spoilers off",
                Spoilers::Hints => "· area hints",
                Spoilers::Full => "· full spoilers",
            });
            if interact {
                ui.same_line();
                if ui.small_button("Settings") {
                    action = PanelAction::OpenSettings;
                }
            }
            if let Some(r) = &view.current_region {
                ui.text_colored(MUTED, format!("You are in {r}"));
            }
            if let Some(_bar) = ui.tab_bar("##tabs") {
                if let Some(_t) = ui.tab_item("Items") {
                    items_tab(ui, view, s, icons);
                }
                if let Some(_t) = ui.tab_item("Areas") {
                    areas_tab(ui, view);
                }
            }
        });
    action
}

fn items_tab(ui: &Ui, view: &View, s: &Settings, icons: &Icons) {
    let groups = [
        (KeyGroup::GreatRune, format!("Great Runes · {} of 7, {} needed for Leyndell", view.runes_owned, view.runes_needed), s.show_runes),
        (KeyGroup::Base, "Key items".to_string(), s.show_key_items),
        (KeyGroup::Dlc, "Shadow of the Erdtree".to_string(), s.show_dlc),
    ];
    if s.show_gates {
        ui.text_colored(MUTED, "ACCESS");
        for g in &view.gates {
            ui.text_colored(if g.open { GREEN } else { DIM }, if g.open { format!("{} · open", g.label) } else { format!("{} · {}", g.label, g.detail) });
        }
        ui.spacing();
    }
    let icon = ui.text_line_height() * 1.25;
    for (group, title, on) in groups {
        if !on || !view.keys.iter().any(|k| k.def.group == group) {
            continue;
        }
        ui.text_colored(MUTED, title.to_uppercase());
        for k in view.keys.iter().filter(|k| k.def.group == group) {
            small_icon(ui, k, icons, icon, s);
            ui.same_line();
            let color = ui.push_style_color(StyleColor::Text, if shown(k, s) == Status::Locked { TEXT } else { status_color(shown(k, s)) });
            let open = ui.collapsing_header(format!("{}  ·  {}##{}", k.def.name, status_word(k, s), k.def.config), TreeNodeFlags::empty());
            color.pop();
            if !open {
                continue;
            }
            ui.indent();
            if k.status == Status::Owned {
                ui.text_colored(GOLD, "Found (read from your inventory)");
            } else if k.locations.is_empty() {
                ui.text_colored(MUTED, "No hint for this item in the spoiler log");
            }
            if k.status != Status::Owned {
                for l in &k.locations {
                    let c = if !s.show_reachable { TEXT } else if l.reachable { BLUE } else { DIM };
                    ui.text_colored(c, &l.title);
                    ui.same_line();
                    ui.text_colored(MUTED, format!("· {} left", l.remaining));
                    if !l.detail.is_empty() {
                        ui.text_wrapped(&l.detail);
                    }
                    if s.show_reachable && !l.blocker.is_empty() {
                        ui.text_colored(DIM, &l.blocker);
                    }
                }
            }
            ui.unindent();
        }
        ui.spacing();
    }
}

fn areas_tab(ui: &Ui, view: &View) {
    let dl = ui.get_window_draw_list();
    for r in &view.regions {
        let here = view.current_region.as_deref() == Some(r.name.as_str());
        let color = if r.checked == r.total {
            GOLD
        } else if r.open > 0 {
            BLUE
        } else {
            DIM
        };
        ui.group(|| {
            let p = ui.cursor_screen_pos();
            let h = ui.text_line_height();
            dl.add_circle([p[0] + 5.0, p[1] + h / 2.0], 4.0, color).filled(true).build();
            ui.dummy([14.0, h]);
            ui.same_line();
            ui.text_colored(if r.open > 0 || here { TEXT } else { DIM }, if here { format!("{} (here)", r.name) } else { r.name.clone() });
            ui.same_line();
            ui.text_colored(MUTED, format!("{}/{}", r.checked, r.total));
            if r.open > 0 {
                ui.same_line();
                ui.text_colored(BLUE, format!("· {} open", r.open));
            } else if !r.locked_by.is_empty() && r.checked < r.total {
                ui.same_line();
                ui.text_colored(DIM, format!("· needs {}", r.locked_by.join(" / ")));
            }
        });
        let seen_shop = r.locations.iter().any(|l| l.stock.is_some());
        if ui.is_item_hovered() && (r.checked < r.total || seen_shop) {
            open_checks_tooltip(ui, r);
        }
    }
}

/// Hover list of a region's unlooted locations (reachable ones first), then the stock
/// of every merchant here the player has seen.
fn open_checks_tooltip(ui: &Ui, r: &er_tracker_core::tracker::RegionView) {
    const MAX: usize = 18;
    let mut left: Vec<_> = r.locations.iter().filter(|l| !l.checked).collect();
    left.sort_by_key(|l| !l.reachable);
    ui.tooltip(|| {
        let _wrap = ui.push_text_wrap_pos_with_pos(ui.cursor_pos()[0] + 380.0);
        if !left.is_empty() {
            ui.text_colored(GOLD, format!("{}: {} still open", r.name, left.len()));
            for l in left.iter().take(MAX) {
                ui.text_colored(if l.reachable { TEXT } else { DIM }, format!("- {}", l.label));
            }
            if left.len() > MAX {
                ui.text_colored(MUTED, format!("...and {} more", left.len() - MAX));
            }
        }
        for l in r.locations.iter().filter(|l| l.stock.is_some()) {
            ui.spacing();
            ui.text_colored(GOLD, &l.label);
            for it in l.stock.iter().flatten() {
                let (color, mark) = match (it.key.is_some(), it.bought) {
                    (_, true) => (DIM, " (bought)"),
                    (true, false) => (GOLD, " (key item)"),
                    (false, false) => (TEXT, ""),
                };
                ui.text_colored(color, format!("  - {}{mark}", it.name));
            }
        }
    });
}

pub struct SettingsResult {
    pub changed: bool,
    pub reset_positions: bool,
    pub open_popout: bool,
}

pub fn settings_window(ui: &Ui, s: &mut Settings, open: &mut bool, source: &str, icons: &str, unknown: &[String]) -> SettingsResult {
    let mut r = SettingsResult { changed: false, reset_positions: false, open_popout: false };
    ui.window("Tracker settings##tracker_settings")
        .size([400.0, 0.0], Condition::FirstUseEver)
        .opened(open)
        .flags(WindowFlags::NO_COLLAPSE | WindowFlags::ALWAYS_AUTO_RESIZE)
        .build(|| {
            ui.text_colored(MUTED, "SPOILER LEVEL");
            r.changed |= ui.radio_button("Logic only (which areas can hold key items)", &mut s.spoilers, Spoilers::Logic);
            r.changed |= ui.radio_button("Area hints (\"In Limgrave\")", &mut s.spoilers, Spoilers::Hints);
            r.changed |= ui.radio_button("Full spoilers (exact location)", &mut s.spoilers, Spoilers::Full);
            r.changed |= ui.checkbox("Show what's reachable (blue) and what blocks the rest", &mut s.show_reachable);
            ui.spacing();

            ui.text_colored(MUTED, "COMPACT STYLE");
            r.changed |= ui.radio_button("By gate (what each area needs)", &mut s.compact_style, CompactStyle::Gates);
            r.changed |= ui.radio_button("Icon tower (every key item)", &mut s.compact_style, CompactStyle::Tower);
            r.changed |= ui.radio_button("Still needed (shrinks as you play)", &mut s.compact_style, CompactStyle::Needed);
            r.changed |= ui.radio_button("Status pill (one line)", &mut s.compact_style, CompactStyle::Pill);
            ui.spacing();

            ui.text_colored(MUTED, "SHOW");
            r.changed |= ui.checkbox("Great Runes", &mut s.show_runes);
            r.changed |= ui.checkbox("Key items", &mut s.show_key_items);
            r.changed |= ui.checkbox("DLC key items", &mut s.show_dlc);
            r.changed |= ui.checkbox("Access (Leyndell, Mountaintops, ...)", &mut s.show_gates);
            r.changed |= ui.checkbox("Pickup toasts", &mut s.pickup_toasts);
            ui.spacing();

            ui.text_colored(MUTED, "LAYOUT");
            r.changed |= ui.slider("Scale", 0.6, 1.6, &mut s.scale);
            r.changed |= ui.slider("Opacity", 0.0, 1.0, &mut s.opacity);
            ui.text_colored(MUTED, format!("Move panels: press {} and drag them.", s.key_interact));
            if ui.button("Reset positions") {
                r.reset_positions = true;
            }
            ui.spacing();

            ui.text_colored(MUTED, "POP-OUT (second monitor / OBS)");
            if s.popout {
                ui.text(format!("http://localhost:{}", s.popout_port));
                ui.same_line();
                if ui.small_button("Open in browser") {
                    r.open_popout = true;
                }
                ui.text_colored(MUTED, "For OBS: Browser Source with ?obs at the end (transparent).");
            } else {
                ui.text_colored(MUTED, "Off. Set popout = true in er_key_tracker.toml.");
            }
            ui.spacing();

            ui.text_colored(MUTED, "HOTKEYS");
            ui.text(format!("{}  show / hide", s.key_toggle));
            ui.text(format!("{}  compact / expanded", s.key_expand));
            ui.text(format!("{}  move & click mode (mouse, blocks game input)", s.key_interact));
            ui.text(format!("{}  this window", s.key_settings));
            ui.text_colored(MUTED, "Change them in er_key_tracker.toml.");
            ui.spacing();

            ui.text_colored(MUTED, format!("Reading from: {source}"));
            ui.text_colored(MUTED, format!("Icons: {icons}"));
            if !unknown.is_empty() {
                ui.text_colored(DIM, format!("Unrecognised logic names: {}", unknown.join(", ")));
            }
        });
    r
}

pub struct Toast {
    pub config: &'static str,
    pub title: String,
    pub sub: String,
    pub born: std::time::Instant,
}

pub fn toasts(ui: &Ui, list: &[Toast], s: &Settings, icons: &Icons) {
    let display = ui.io().display_size;
    for (i, t) in list.iter().enumerate() {
        let age = t.born.elapsed().as_secs_f32();
        let alpha = (5.0 - age).clamp(0.0, 1.0);
        ui.window(format!("##toast{i}"))
            .position([display[0] / 2.0, display[1] - 140.0 - i as f32 * 80.0], Condition::Always)
            .position_pivot([0.5, 1.0])
            .bg_alpha(0.94 * alpha)
            .flags(hud_flags(false))
            .build(|| {
                ui.set_window_font_scale(s.scale);
                let size = 52.0 * s.scale;
                if let Some(icon) = icons.loaded.get(t.config) {
                    let dl = ui.get_window_draw_list();
                    let p = ui.cursor_screen_pos();
                    dl.add_image(icon.color, p, [p[0] + size, p[1] + size]).col([1.0, 1.0, 1.0, alpha]).build();
                    ui.dummy([size, size]);
                    ui.same_line();
                }
                ui.group(|| {
                    ui.text_colored([MUTED[0], MUTED[1], MUTED[2], alpha], "KEY ITEM FOUND");
                    ui.set_window_font_scale(s.scale * 1.3);
                    ui.text_colored([GOLD[0], GOLD[1], GOLD[2], alpha], &t.title);
                    ui.set_window_font_scale(s.scale);
                    if !t.sub.is_empty() {
                        ui.text_colored([GREEN[0], GREEN[1], GREEN[2], alpha], &t.sub);
                    }
                });
            });
    }
}
