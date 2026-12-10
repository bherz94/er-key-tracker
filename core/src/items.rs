//! The key items the tracker follows, with their goods IDs.
//!
//! IDs come from the randomizer's `diste/Names/EquipParamGoods.txt`.
//! Great Runes have two IDs: the one you pick up and the restored one you
//! get at a Divine Tower. Either counts as owned.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyGroup {
    GreatRune,
    Base,
    Dlc,
}

#[derive(Debug, Clone, Copy)]
pub struct KeyItemDef {
    /// Display name, as in the spoiler log.
    pub name: &'static str,
    /// Two-letter fallback label when no icon is loaded.
    pub mono: &'static str,
    /// Name used in `annotations.txt` requirement expressions.
    pub config: &'static str,
    /// Goods IDs that count as owning this item.
    pub goods: &'static [u32],
    pub group: KeyGroup,
    /// How many copies exist in the pool (Imbued Sword Key has several).
    pub copies: u32,
}

use KeyGroup::*;

pub const KEY_ITEMS: &[KeyItemDef] = &[
    KeyItemDef { name: "Godrick's Great Rune", mono: "Go", config: "runegodrick", goods: &[8148, 191], group: GreatRune, copies: 1 },
    KeyItemDef { name: "Great Rune of the Unborn", mono: "Un", config: "runerennala", goods: &[10080], group: GreatRune, copies: 1 },
    KeyItemDef { name: "Radahn's Great Rune", mono: "Ra", config: "runeradahn", goods: &[8149, 192], group: GreatRune, copies: 1 },
    KeyItemDef { name: "Morgott's Great Rune", mono: "Mo", config: "runemorgott", goods: &[8150, 193], group: GreatRune, copies: 1 },
    KeyItemDef { name: "Rykard's Great Rune", mono: "Ry", config: "runerykard", goods: &[8151, 194], group: GreatRune, copies: 1 },
    KeyItemDef { name: "Mohg's Great Rune", mono: "Mh", config: "runemohg", goods: &[8152, 195], group: GreatRune, copies: 1 },
    KeyItemDef { name: "Malenia's Great Rune", mono: "Ma", config: "runemalenia", goods: &[8153, 196], group: GreatRune, copies: 1 },
    KeyItemDef { name: "Rusty Key", mono: "RK", config: "rustykey", goods: &[8010], group: Base, copies: 1 },
    KeyItemDef { name: "Dectus Medallion (Left)", mono: "DL", config: "dectusmedallionleft", goods: &[8105], group: Base, copies: 1 },
    KeyItemDef { name: "Dectus Medallion (Right)", mono: "DR", config: "dectusmedallionright", goods: &[8106], group: Base, copies: 1 },
    KeyItemDef { name: "Academy Glintstone Key", mono: "AK", config: "academyglintstonekey", goods: &[8109], group: Base, copies: 1 },
    KeyItemDef { name: "Carian Inverted Statue", mono: "CS", config: "carianinvertedstatue", goods: &[8111], group: Base, copies: 1 },
    KeyItemDef { name: "Dark Moon Ring", mono: "DM", config: "darkmoonring", goods: &[8121], group: Base, copies: 1 },
    KeyItemDef { name: "Discarded Palace Key", mono: "PK", config: "discardedpalacekey", goods: &[8199], group: Base, copies: 1 },
    KeyItemDef { name: "Drawing-Room Key", mono: "DK", config: "drawingroomkey", goods: &[8134], group: Base, copies: 1 },
    KeyItemDef { name: "Cursemark of Death", mono: "CM", config: "cursemarkofdeath", goods: &[8191], group: Base, copies: 1 },
    KeyItemDef { name: "Haligtree Secret Medallion (Left)", mono: "HL", config: "haligtreesecretmedallionleft", goods: &[8175], group: Base, copies: 1 },
    KeyItemDef { name: "Haligtree Secret Medallion (Right)", mono: "HR", config: "haligtreesecretmedallionright", goods: &[8176], group: Base, copies: 1 },
    KeyItemDef { name: "Imbued Sword Key", mono: "IK", config: "imbuedswordkey", goods: &[8186], group: Base, copies: 3 },
    KeyItemDef { name: "Pureblood Knight's Medal", mono: "PM", config: "purebloodknightsmedal", goods: &[2160], group: Base, copies: 1 },
    KeyItemDef { name: "Rold Medallion", mono: "RM", config: "roldmedallion", goods: &[8107], group: Base, copies: 1 },
    KeyItemDef { name: "O Mother", mono: "OM", config: "omother", goods: &[2009004], group: Dlc, copies: 1 },
    KeyItemDef { name: "Well Depths Key", mono: "WK", config: "welldepthskey", goods: &[2008004], group: Dlc, copies: 1 },
    KeyItemDef { name: "Hole-Laden Necklace", mono: "HN", config: "holeladennecklace", goods: &[2008008], group: Dlc, copies: 1 },
    KeyItemDef { name: "Messmer's Kindling", mono: "MK", config: "messmerskindling", goods: &[2008021], group: Dlc, copies: 1 },
];

/// Great Rune config names, in the order the randomizer lists them.
pub fn great_rune_configs() -> Vec<&'static str> {
    KEY_ITEMS.iter().filter(|k| k.group == GreatRune).map(|k| k.config).collect()
}

/// The DLC adds a fourth Imbued Sword Key to the pool.
pub fn copies_with_dlc(def: &KeyItemDef, dlc: bool) -> u32 {
    if dlc && def.config == "imbuedswordkey" {
        4
    } else {
        def.copies
    }
}

/// Matches how the randomizer derives config names: lower case, letters and digits only.
pub fn config_name(display: &str) -> String {
    display.chars().filter(|c| c.is_ascii_alphanumeric()).map(|c| c.to_ascii_lowercase()).collect()
}
