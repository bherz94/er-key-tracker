//! Which areas and events are reachable with the items the player owns.
//!
//! Works like the randomizer's own key item logic: every area and event has a
//! requirement expression, config variables are substituted in, and the reachable
//! set grows until nothing changes.

use crate::data::{ConfigSwitch, GameData};
use crate::expr::Expr;
use crate::items::{great_rune_configs, KEY_ITEMS};
use crate::spoiler::SeedOptions;
use std::collections::{HashMap, HashSet};

pub struct Logic {
    switches: HashMap<String, bool>,
    /// Area and event requirements with config variables already substituted.
    area_reqs: Vec<(String, Expr)>,
    event_reqs: Vec<(String, Expr)>,
    key_configs: HashSet<&'static str>,
    places: HashSet<String>,
    /// Name to (is_event, index) into `area_reqs` or `event_reqs`.
    req_index: HashMap<String, (bool, usize)>,
}

#[derive(Debug, Default, Clone)]
pub struct Reach {
    pub areas: HashSet<String>,
    pub events: HashSet<String>,
}

impl Reach {
    pub fn has(&self, name: &str) -> bool {
        self.areas.contains(name) || self.events.contains(name)
    }
}

/// Owned key items by config name, with counts (Imbued Sword Keys stack).
pub type Owned = HashMap<&'static str, u32>;

/// Leaf names that make no sense as switches, items, areas or events.
/// Collected while evaluating so they can be reported instead of silently failing.
#[derive(Debug, Default)]
pub struct Unknown(pub HashSet<String>);

impl Logic {
    pub fn new(data: &GameData, opts: &SeedOptions) -> Logic {
        let mut switches = HashMap::new();
        for sw in &data.config {
            match sw {
                ConfigSwitch::Opt(o) => {
                    switches.insert(o.clone(), opts.has(o));
                }
                ConfigSwitch::OneOf(list) => {
                    let chosen = list.iter().find(|n| opts.has(n)).or(list.first()).cloned();
                    for n in list {
                        switches.insert(n.clone(), Some(n) == chosen.as_ref());
                    }
                }
            }
        }

        let vars = config_exprs(data, opts);
        let subst = |n: &str| vars.get(n).cloned();
        let places = data.areas.iter().map(|a| a.name.clone()).chain(data.events.iter().map(|e| e.name.clone())).collect();
        let area_reqs: Vec<(String, Expr)> = data.areas.iter().map(|a| (a.name.clone(), a.req.substitute(&subst))).collect();
        let event_reqs: Vec<(String, Expr)> = data.events.iter().map(|e| (e.name.clone(), e.req.substitute(&subst))).collect();
        let mut req_index = HashMap::new();
        for (i, (n, _)) in event_reqs.iter().enumerate() {
            req_index.insert(n.clone(), (true, i));
        }
        for (i, (n, _)) in area_reqs.iter().enumerate() {
            req_index.insert(n.clone(), (false, i));
        }

        Logic {
            switches,
            area_reqs,
            event_reqs,
            key_configs: KEY_ITEMS.iter().map(|k| k.config).collect(),
            places,
            req_index,
        }
    }

    pub fn switch(&self, name: &str) -> Option<bool> {
        self.switches.get(name).copied()
    }

    /// Resolve a leaf name against switches, owned items and the reach found so far.
    fn leaf(&self, name: &str, owned: &Owned, reach: &Reach, unknown: &mut Unknown) -> bool {
        if let Some(b) = self.switches.get(name) {
            return *b;
        }
        if reach.has(name) {
            return true;
        }
        if let Some(n) = owned.get(name) {
            return *n > 0;
        }
        if self.key_configs.contains(name) {
            return false;
        }
        // Numbered copies: "imbuedswordkey2" means owning at least 2.
        let digits = name.trim_end_matches(|c: char| c.is_ascii_digit());
        if digits.len() < name.len() && self.key_configs.contains(digits) {
            let need: u32 = name[digits.len()..].parse().unwrap_or(1);
            return owned.get(digits).copied().unwrap_or(0) >= need;
        }
        if !self.places.contains(name) {
            unknown.0.insert(name.to_string());
        }
        false
    }

    pub fn reach(&self, owned: &Owned) -> (Reach, Unknown) {
        let mut reach = Reach::default();
        let mut unknown = Unknown::default();
        loop {
            let mut changed = false;
            for (name, req) in &self.area_reqs {
                if !reach.areas.contains(name) && req.eval(&mut |n| self.leaf(n, owned, &reach, &mut unknown)) {
                    reach.areas.insert(name.clone());
                    changed = true;
                }
            }
            for (name, req) in &self.event_reqs {
                if !reach.events.contains(name) && req.eval(&mut |n| self.leaf(n, owned, &reach, &mut unknown)) {
                    reach.events.insert(name.clone());
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        (reach, unknown)
    }

    /// Requirement of an area or event.
    pub fn req_of(&self, name: &str) -> Option<&Expr> {
        self.req_index.get(name).map(|&(is_event, i)| if is_event { &self.event_reqs[i].1 } else { &self.area_reqs[i].1 })
    }

    pub fn area_req(&self, name: &str) -> Option<&Expr> {
        match self.req_index.get(name) {
            Some(&(false, i)) => Some(&self.area_reqs[i].1),
            _ => None,
        }
    }

    /// For every area and event not yet reachable, the fewest key items that would
    /// open it. Found by relaxing all requirements until nothing improves, which
    /// copes with the loops in the area graph. Compute once per view.
    pub fn costs(&self, owned: &Owned, reach: &Reach) -> Costs {
        let mut costs = Costs::default();
        for _ in 0..64 {
            let mut changed = false;
            for (name, req) in self.area_reqs.iter().chain(self.event_reqs.iter()) {
                if reach.has(name) {
                    continue;
                }
                if let Some(c) = self.need(req, owned, reach, &costs) {
                    let better = costs.0.get(name).map_or(true, |cur| c.len() < cur.len());
                    if better {
                        costs.0.insert(name.clone(), c);
                        changed = true;
                    }
                }
            }
            if !changed {
                break;
            }
        }
        costs
    }

    /// The fewest key items still needed to satisfy `req`, taking the cheapest
    /// branch of every OR. Great Rune counts come back as "2 more Great Runes".
    /// Empty means nothing is missing; `None` means no route was found.
    pub fn missing(&self, req: &Expr, owned: &Owned, reach: &Reach, costs: &Costs) -> Option<Vec<String>> {
        self.need(req, owned, reach, costs)
    }

    fn need(&self, e: &Expr, owned: &Owned, reach: &Reach, costs: &Costs) -> Option<Vec<String>> {
        match e {
            Expr::True => Some(vec![]),
            Expr::False => None,
            Expr::Name(n) => self.need_name(n, owned, reach, costs),
            Expr::And(xs) => {
                let mut out: Vec<String> = Vec::new();
                for x in xs {
                    for item in self.need(x, owned, reach, costs)? {
                        if !out.contains(&item) {
                            out.push(item);
                        }
                    }
                }
                Some(out)
            }
            Expr::Or(xs) => xs.iter().filter_map(|x| self.need(x, owned, reach, costs)).min_by_key(|v| v.len()),
            Expr::AtLeast(n, xs) => {
                let mut options: Vec<Vec<String>> = xs.iter().filter_map(|x| self.need(x, owned, reach, costs)).collect();
                let have = options.iter().filter(|v| v.is_empty()).count();
                if have >= *n {
                    return Some(vec![]);
                }
                if options.len() < *n {
                    return None;
                }
                let short = n - have;
                let runes = great_rune_configs();
                if xs.iter().all(|x| matches!(x, Expr::Name(r) if runes.contains(&r.as_str()))) {
                    return Some(vec![if short == 1 { "1 more Great Rune".into() } else { format!("{short} more Great Runes") }]);
                }
                options.retain(|v| !v.is_empty());
                options.sort_by_key(|v| v.len());
                let mut out: Vec<String> = Vec::new();
                for v in options.into_iter().take(short) {
                    for item in v {
                        if !out.contains(&item) {
                            out.push(item);
                        }
                    }
                }
                Some(out)
            }
        }
    }

    fn need_name(&self, n: &str, owned: &Owned, reach: &Reach, costs: &Costs) -> Option<Vec<String>> {
        if let Some(b) = self.switches.get(n) {
            return if *b { Some(vec![]) } else { None };
        }
        if reach.has(n) {
            return Some(vec![]);
        }
        let base = n.trim_end_matches(|c: char| c.is_ascii_digit());
        if let Some(def) = KEY_ITEMS.iter().find(|k| k.config == n || k.config == base) {
            let count: u32 = if def.config != n { n[base.len()..].parse().unwrap_or(1) } else { 1 };
            let have = owned.get(def.config).copied().unwrap_or(0);
            return Some(if have >= count {
                vec![]
            } else if def.copies > 1 || count > 1 {
                vec![format!("{} ({count})", def.name)]
            } else {
                vec![def.name.to_string()]
            });
        }
        costs.0.get(n).cloned()
    }
}

/// Missing key items per unreached area or event, from [`Logic::costs`].
#[derive(Debug, Default, Clone)]
pub struct Costs(pub HashMap<String, Vec<String>>);

/// Config variables, with the Great Rune requirements built from the options line.
fn config_exprs(data: &GameData, opts: &SeedOptions) -> HashMap<String, Expr> {
    let mut vars = data.config_vars.clone();
    let runes: Vec<Expr> = great_rune_configs().into_iter().map(|r| Expr::Name(r.to_string())).collect();
    let buffer = if opts.has("runebuffer") { 1 } else { 0 };

    let leyndell = (opts.int("runes_leyndell").unwrap_or(2) as usize + buffer).min(7);
    vars.insert("runes_leyndell".into(), Expr::AtLeast(leyndell, runes.clone()));

    match opts.int("runes_rold") {
        Some(n) => {
            let n = (n as usize + buffer).min(7);
            vars.insert("runes_rold".into(), Expr::AtLeast(n, runes.clone()));
            vars.insert("runes_rold_event".into(), Expr::True);
        }
        None => {
            vars.insert("runes_rold".into(), Expr::Name("roldmedallion".into()));
            vars.insert("runes_rold_event".into(), Expr::Name("roldmedallion".into()));
        }
    }
    vars
}

/// How many Great Runes each gate asks for, for display.
pub fn rune_counts(opts: &SeedOptions) -> (usize, Option<usize>) {
    let buffer = if opts.has("runebuffer") { 1 } else { 0 };
    let leyndell = (opts.int("runes_leyndell").unwrap_or(2) as usize + buffer).min(7);
    let rold = opts.int("runes_rold").map(|n| (n as usize + buffer).min(7));
    (leyndell, rold)
}
