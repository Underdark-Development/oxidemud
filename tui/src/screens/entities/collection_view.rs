//! Borderless CMS Collection Analytics Dashboard shown when a category or folder node is selected.
//!
//! Avoids duplicating the sidebar entity list: displays `Total` and `Modified / Drafts`
//! KPI tiles, category-specific proportional bar breakdowns, domain highlights, and a
//! conditional quick-jump list only when the category has unsaved or draft entries.

use std::collections::BTreeMap;

use ratatui::{
    buffer::Buffer,
    crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind},
    layout::Rect,
    style::{Modifier, Style},
    widgets::Widget,
};

use super::EntitiesScreen;
use crate::components::{
    BarBreakdown, BarRow, Chip, CollectionAction, CollectionList, CollectionListRenderOut,
    CollectionRow, MetricStrip, MetricTile, ScrollState,
};
use crate::screens::has_action_modifier;
use crate::theme::{self, ButtonVariant};

/// Target collection described by the selected sidebar folder node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CollectionTarget {
    pub category: String,
    pub area_filter: Option<String>,
    pub title: String,
}

/// Interactive state for the Collection Analytics Dashboard.
pub struct CollectionDashboardState {
    pub selected: usize,
    pub scroll: ScrollState,
    pub follow_focus: bool,
    pub hovered: Option<usize>,
    pub last_render: CollectionListRenderOut,
    pub new_btn_rect: Option<Rect>,
    pub map_btn_rect: Option<Rect>,
}

impl Default for CollectionDashboardState {
    fn default() -> Self {
        Self::new()
    }
}

impl CollectionDashboardState {
    pub fn new() -> Self {
        Self {
            selected: 0,
            scroll: ScrollState::new(),
            follow_focus: true,
            hovered: None,
            last_render: CollectionListRenderOut::default(),
            new_btn_rect: None,
            map_btn_rect: None,
        }
    }
}

/// One unsaved or draft entity shown in the conditional quick-jump section.
#[derive(Debug, Clone)]
pub struct UnsavedCollectionItem {
    pub category: String,
    pub id: String,
    pub name: String,
    pub is_draft: bool,
}

struct CategoryAnalytics {
    total: usize,
    modified: Vec<UnsavedCollectionItem>,
    breakdowns: Vec<(String, Vec<BarRow>)>,
    highlights: Vec<(String, String)>,
}

fn sorted_bar_rows(
    counts: BTreeMap<String, usize>,
    total: usize,
    max_rows: usize,
    tone_fn: impl Fn(&str) -> Option<ratatui::style::Color>,
) -> Vec<BarRow> {
    let mut pairs: Vec<(String, usize)> = counts.into_iter().collect();
    pairs.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    pairs.truncate(max_rows);
    pairs
        .into_iter()
        .map(|(label, count)| {
            let tone = tone_fn(&label);
            BarRow::new(label, count, total, tone)
        })
        .collect()
}

fn rarity_tone(rarity: &str) -> Option<ratatui::style::Color> {
    match rarity {
        "common" => Some(theme::FG_BRIGHT),
        "uncommon" => Some(theme::POSITIVE),
        "rare" => Some(theme::PRIMARY),
        "epic" => Some(ratatui::style::Color::Magenta),
        "legendary" | "artifact" => Some(theme::WARNING),
        _ => Some(theme::PRIMARY),
    }
}

fn level_tier(level: u64) -> &'static str {
    match level {
        0..=5 => "Lv 1–5",
        6..=10 => "Lv 6–10",
        11..=20 => "Lv 11–20",
        _ => "Lv 21+",
    }
}

fn format_range(min_opt: Option<u64>, max_opt: Option<u64>, suffix: &str) -> String {
    match (min_opt, max_opt) {
        (Some(lo), Some(hi)) if lo == hi => format!("{lo}{suffix}"),
        (Some(lo), Some(hi)) => format!("{lo} – {hi}{suffix}"),
        _ => "—".to_string(),
    }
}

impl EntitiesScreen {
    /// Derives the active [`CollectionTarget`] from the currently selected sidebar node, if it is a folder/category.
    pub(super) fn selected_collection_target(&self) -> Option<CollectionTarget> {
        let data = self.tree.selected_data()?;
        if matches!(
            data.category.as_str(),
            "areas_folder" | "rooms_folder" | "subareas_folder"
        ) {
            let area_name = self
                .working_registry
                .areas
                .get(&data.id)
                .map(|a| a.name.clone())
                .unwrap_or_else(|| data.id.clone());
            return Some(CollectionTarget {
                category: "rooms".to_string(),
                area_filter: Some(data.id.clone()),
                title: format!("{area_name} — Rooms"),
            });
        }
        if !data.id.is_empty() {
            return None;
        }
        let cat = data.category.as_str();
        let title = match cat {
            "areas" => "Areas",
            "items" => "Items",
            "mobs" => "Mobs",
            "quests" => "Quests",
            "factions" => "Factions",
            "recipes" => "Recipes",
            "shops" => "Shops",
            "deities" => "Deities",
            "races" => "Races",
            "classes" => "Classes",
            "skills" => "Skills",
            "stances" => "Stances",
            "sets" => "Sets",
            "affixes" => "Affixes",
            "passives" => "Passives",
            "config" => "Config & Assets",
            _ => return None,
        };
        Some(CollectionTarget {
            category: cat.to_string(),
            area_filter: None,
            title: title.to_string(),
        })
    }

    pub(super) fn collection_has_unsaved(&self, target: &CollectionTarget) -> bool {
        let analytics = self.build_category_analytics(target);
        !analytics.modified.is_empty()
    }

    fn build_category_analytics(&self, target: &CollectionTarget) -> CategoryAnalytics {
        let is_unsaved =
            |cat: &str, id: &str| self.unsaved.contains(&(cat.to_string(), id.to_string()));
        let is_draft = |cat: &str, id: &str| {
            self.draft_data
                .contains_key(&(cat.to_string(), id.to_string()))
        };
        let mut modified: Vec<UnsavedCollectionItem> = Vec::new();
        let mut record_mod = |cat: &str, id: &str, name: &str| {
            let draft = is_draft(cat, id);
            if draft || is_unsaved(cat, id) {
                modified.push(UnsavedCollectionItem {
                    category: cat.to_string(),
                    id: id.to_string(),
                    name: name.to_string(),
                    is_draft: draft,
                });
            }
        };

        let mut breakdowns: Vec<(String, Vec<BarRow>)> = Vec::new();
        let mut highlights: Vec<(String, String)> = Vec::new();
        let total: usize;

        match target.category.as_str() {
            "items" => {
                total = self.working_registry.items.len();
                let mut by_type: BTreeMap<String, usize> = BTreeMap::new();
                let mut by_rarity: BTreeMap<String, usize> = BTreeMap::new();
                let mut min_lvl: Option<u64> = None;
                let mut max_lvl: Option<u64> = None;
                let mut min_val: Option<u64> = None;
                let mut max_val: Option<u64> = None;
                let mut equippable = 0usize;
                let mut triggered = 0usize;

                for (id, item) in &self.working_registry.items {
                    record_mod("items", id, &item.name);
                    *by_type
                        .entry(if item.item_type.is_empty() {
                            "unset".to_string()
                        } else {
                            item.item_type.clone()
                        })
                        .or_default() += 1;
                    *by_rarity
                        .entry(if item.rarity.is_empty() {
                            "common".to_string()
                        } else {
                            item.rarity.clone()
                        })
                        .or_default() += 1;
                    let lv = u64::from(item.level_requirement);
                    min_lvl = Some(min_lvl.map_or(lv, |m| m.min(lv)));
                    max_lvl = Some(max_lvl.map_or(lv, |m| m.max(lv)));
                    min_val = Some(min_val.map_or(item.value, |m| m.min(item.value)));
                    max_val = Some(max_val.map_or(item.value, |m| m.max(item.value)));
                    if item.equipment.is_some() {
                        equippable += 1;
                    }
                    if !item.triggers.is_empty() {
                        triggered += 1;
                    }
                }
                if !by_type.is_empty() {
                    breakdowns.push((
                        "By Item Type".to_string(),
                        sorted_bar_rows(by_type, total, 7, |_| Some(theme::PRIMARY)),
                    ));
                }
                if !by_rarity.is_empty() {
                    breakdowns.push((
                        "By Rarity".to_string(),
                        sorted_bar_rows(by_rarity, total, 6, rarity_tone),
                    ));
                }
                highlights.push(("Level range".into(), format_range(min_lvl, max_lvl, "")));
                highlights.push(("Value range".into(), format_range(min_val, max_val, " gp")));
                highlights.push(("Equippable".into(), format!("{equippable} / {total}")));
                highlights.push(("With triggers".into(), format!("{triggered} / {total}")));
            }
            "mobs" => {
                total = self.working_registry.mobs.len();
                let mut by_ai: BTreeMap<String, usize> = BTreeMap::new();
                let mut by_tier: BTreeMap<String, usize> = BTreeMap::new();
                let mut friendly = 0usize;
                let mut hostile = 0usize;
                let mut with_loot = 0usize;
                let mut equipped = 0usize;
                let mut scripted = 0usize;

                for (id, mob) in &self.working_registry.mobs {
                    record_mod("mobs", id, &mob.name);
                    let mode = match mob.ai_mode.as_str() {
                        "" => "idle",
                        "aggressive" => "aggro",
                        other => other,
                    };
                    *by_ai.entry(mode.to_string()).or_default() += 1;
                    *by_tier
                        .entry(level_tier(u64::from(mob.level)).to_string())
                        .or_default() += 1;
                    if mob.friendly {
                        friendly += 1;
                    }
                    if mob.aggro_players {
                        hostile += 1;
                    }
                    if !mob.loot.entries.is_empty() {
                        with_loot += 1;
                    }
                    if !mob.equipment.is_empty() {
                        equipped += 1;
                    }
                    if !mob.scripts.is_empty() {
                        scripted += 1;
                    }
                }
                if !by_ai.is_empty() {
                    breakdowns.push((
                        "By AI Mode".to_string(),
                        sorted_bar_rows(by_ai, total, 6, |m| {
                            if m == "aggro" {
                                Some(theme::DANGER)
                            } else {
                                Some(theme::PRIMARY)
                            }
                        }),
                    ));
                }
                if !by_tier.is_empty() {
                    breakdowns.push((
                        "By Level Tier".to_string(),
                        sorted_bar_rows(by_tier, total, 4, |_| Some(theme::WARNING)),
                    ));
                }
                highlights.push(("Friendly".into(), format!("{friendly} / {total}")));
                highlights.push(("Aggro players".into(), format!("{hostile} / {total}")));
                highlights.push(("With loot".into(), format!("{with_loot} / {total}")));
                highlights.push(("Equipped".into(), format!("{equipped} / {total}")));
                highlights.push(("With scripts".into(), format!("{scripted} / {total}")));
            }
            "rooms" => {
                let mut count = 0usize;
                let mut by_flag: BTreeMap<String, usize> = BTreeMap::new();
                let mut total_exits = 0usize;
                let mut door_exits = 0usize;
                let mut locked_exits = 0usize;
                let mut portals = 0usize;
                let mut dead_ends = 0usize;
                let mut mob_spawns = 0usize;
                let mut item_spawns = 0usize;
                let mut scripted = 0usize;

                for (aid, area) in &self.working_registry.areas {
                    if target.area_filter.as_deref().is_some_and(|f| f != aid) {
                        continue;
                    }
                    for (rid, room) in &area.rooms {
                        count += 1;
                        record_mod("rooms", rid, &room.name);
                        for flag in &room.flags {
                            *by_flag.entry(flag.clone()).or_default() += 1;
                        }
                        let exit_len = room.exits.len();
                        total_exits += exit_len;
                        if exit_len <= 1 {
                            dead_ends += 1;
                        }
                        for ex in room.exits.values() {
                            if let oxide_core::templates::ExitTemplate::Detailed {
                                door,
                                locked,
                                ..
                            } = ex
                            {
                                if *door {
                                    door_exits += 1;
                                }
                                if *locked {
                                    locked_exits += 1;
                                }
                            }
                        }
                        portals += room.portals.len();
                        mob_spawns += room
                            .content
                            .mobs
                            .iter()
                            .map(|m| m.count as usize)
                            .sum::<usize>();
                        item_spawns += room
                            .content
                            .items
                            .iter()
                            .map(|i| i.count as usize)
                            .sum::<usize>();
                        if room.script.is_some() {
                            scripted += 1;
                        }
                    }
                }
                total = count;
                if !by_flag.is_empty() {
                    breakdowns.push((
                        "Top Room Flags".to_string(),
                        sorted_bar_rows(by_flag, total, 7, |_| Some(theme::POSITIVE)),
                    ));
                }
                let avg_exits = if total > 0 {
                    format!("{:.1}", total_exits as f64 / total as f64)
                } else {
                    "0.0".to_string()
                };
                highlights.push((
                    "Total exits".into(),
                    format!("{total_exits} (avg {avg_exits})"),
                ));
                highlights.push((
                    "Doors / locked".into(),
                    format!("{door_exits} / {locked_exits}"),
                ));
                highlights.push(("Portals".into(), portals.to_string()));
                highlights.push(("Dead-ends (≤1)".into(), dead_ends.to_string()));
                highlights.push(("Mob spawns".into(), mob_spawns.to_string()));
                highlights.push(("Item spawns".into(), item_spawns.to_string()));
                highlights.push(("With scripts".into(), format!("{scripted} / {total}")));
            }
            "areas" => {
                total = self.working_registry.areas.len();
                let mut by_area: BTreeMap<String, usize> = BTreeMap::new();
                let mut total_rooms = 0usize;
                let mut spawns = 0usize;
                let mut with_reset = 0usize;
                for (id, area) in &self.working_registry.areas {
                    record_mod("areas", id, &area.name);
                    let rlen = area.rooms.len();
                    total_rooms += rlen;
                    spawns += area.spawns.len();
                    if area.reset_interval.is_some() {
                        with_reset += 1;
                    }
                    by_area.insert(area.name.clone(), rlen);
                }
                if !by_area.is_empty() {
                    breakdowns.push((
                        "Rooms per Area".to_string(),
                        sorted_bar_rows(by_area, total_rooms.max(1), 8, |_| Some(theme::PRIMARY)),
                    ));
                }
                highlights.push(("Total rooms".into(), total_rooms.to_string()));
                highlights.push(("Spawn points".into(), spawns.to_string()));
                highlights.push(("With reset".into(), format!("{with_reset} / {total}")));
            }
            "quests" => {
                total = self.working_registry.quests.len();
                let mut by_obj: BTreeMap<String, usize> = BTreeMap::new();
                let mut total_obj = 0usize;
                let mut repeatable = 0usize;
                let mut auto_comp = 0usize;
                let mut with_prereq = 0usize;
                let mut min_lvl: Option<u64> = None;
                let mut max_lvl: Option<u64> = None;
                for (id, q) in &self.working_registry.quests {
                    record_mod("quests", id, &q.name);
                    let lv = u64::from(q.level_requirement);
                    min_lvl = Some(min_lvl.map_or(lv, |m| m.min(lv)));
                    max_lvl = Some(max_lvl.map_or(lv, |m| m.max(lv)));
                    if q.repeatable {
                        repeatable += 1;
                    }
                    if q.auto_complete {
                        auto_comp += 1;
                    }
                    if !q.prerequisites.is_empty() {
                        with_prereq += 1;
                    }
                    for obj in &q.objectives {
                        total_obj += 1;
                        let kind = format!("{obj:?}")
                            .split([' ', '{', '('])
                            .next()
                            .unwrap_or("Other")
                            .to_string();
                        *by_obj.entry(kind).or_default() += 1;
                    }
                }
                if !by_obj.is_empty() {
                    breakdowns.push((
                        "Objectives by Type".to_string(),
                        sorted_bar_rows(by_obj, total_obj.max(1), 6, |_| Some(theme::PRIMARY)),
                    ));
                }
                highlights.push(("Level range".into(), format_range(min_lvl, max_lvl, "")));
                highlights.push(("Repeatable".into(), format!("{repeatable} / {total}")));
                highlights.push(("Auto-complete".into(), format!("{auto_comp} / {total}")));
                highlights.push(("With prereqs".into(), format!("{with_prereq} / {total}")));
            }
            "skills" => {
                total = self.working_registry.skills.len();
                let mut by_type: BTreeMap<String, usize> = BTreeMap::new();
                let mut must_train = 0usize;
                let mut in_combat = 0usize;
                let mut scripted = 0usize;
                for (id, s) in &self.working_registry.skills {
                    record_mod("skills", id, &s.name);
                    *by_type
                        .entry(s.skill_type.as_str().to_string())
                        .or_default() += 1;
                    if s.must_train {
                        must_train += 1;
                    }
                    if s.use_while_fighting {
                        in_combat += 1;
                    }
                    if s.script.is_some() {
                        scripted += 1;
                    }
                }
                if !by_type.is_empty() {
                    breakdowns.push((
                        "By Skill Type".to_string(),
                        sorted_bar_rows(by_type, total, 7, |_| Some(theme::PRIMARY)),
                    ));
                }
                highlights.push(("Must train".into(), format!("{must_train} / {total}")));
                highlights.push(("Use in combat".into(), format!("{in_combat} / {total}")));
                highlights.push(("With scripts".into(), format!("{scripted} / {total}")));
            }
            "classes" => {
                total = self.working_registry.classes.len();
                let mut by_die: BTreeMap<String, usize> = BTreeMap::new();
                for (id, c) in &self.working_registry.classes {
                    record_mod("classes", id, &c.name);
                    *by_die.entry(format!("d{}", c.hit_die)).or_default() += 1;
                }
                if !by_die.is_empty() {
                    breakdowns.push((
                        "By Hit Die".to_string(),
                        sorted_bar_rows(by_die, total, 6, |_| Some(theme::PRIMARY)),
                    ));
                }
            }
            "shops" => {
                total = self.working_registry.shops.len();
                let mut inv_items = 0usize;
                for (id, s) in &self.working_registry.shops {
                    record_mod("shops", id, &s.name);
                    inv_items += s.inventory.len();
                }
                highlights.push(("Inventory slots".into(), inv_items.to_string()));
            }
            "recipes" => {
                total = self.working_registry.recipes.len();
                let mut mats = 0usize;
                for (id, r) in &self.working_registry.recipes {
                    record_mod("recipes", id, &r.name);
                    mats += r.materials.len();
                }
                let avg = if total > 0 {
                    format!("{:.1}", mats as f64 / total as f64)
                } else {
                    "0.0".to_string()
                };
                highlights.push(("Total materials".into(), mats.to_string()));
                highlights.push(("Avg mats/recipe".into(), avg));
            }
            "factions" => {
                total = self.working_registry.factions.len();
                let mut ranks = 0usize;
                for (id, f) in &self.working_registry.factions {
                    record_mod("factions", id, &f.name);
                    ranks += f.ranks.len();
                }
                highlights.push(("Total ranks".into(), ranks.to_string()));
            }
            "races" => {
                total = self.working_registry.races.len();
                for (id, r) in &self.working_registry.races {
                    record_mod("races", id, &r.name);
                }
            }
            "deities" => {
                total = self.working_registry.deities.len();
                let mut by_align: BTreeMap<String, usize> = BTreeMap::new();
                for (id, d) in &self.working_registry.deities {
                    record_mod("deities", id, &d.name);
                    *by_align
                        .entry(d.alignment.clone().unwrap_or_else(|| "any".into()))
                        .or_default() += 1;
                }
                if !by_align.is_empty() {
                    breakdowns.push((
                        "By Alignment".to_string(),
                        sorted_bar_rows(by_align, total, 6, |_| Some(theme::PRIMARY)),
                    ));
                }
            }
            "stances" => {
                total = self.working_registry.stances.len();
                for (id, s) in &self.working_registry.stances {
                    record_mod("stances", id, &s.name);
                }
            }
            "sets" => {
                total = self.working_registry.sets.len();
                let mut bonuses = 0usize;
                for (id, s) in &self.working_registry.sets {
                    record_mod("sets", id, &s.name);
                    bonuses += s.bonuses.len();
                }
                highlights.push(("Total bonuses".into(), bonuses.to_string()));
            }
            "affixes" => {
                total = self.working_registry.affixes.len();
                let mut by_kind: BTreeMap<String, usize> = BTreeMap::new();
                for (id, a) in &self.working_registry.affixes {
                    record_mod("affixes", id, &a.name);
                    *by_kind.entry(a.affix_type.clone()).or_default() += 1;
                }
                if !by_kind.is_empty() {
                    breakdowns.push((
                        "By Type".to_string(),
                        sorted_bar_rows(by_kind, total, 4, |_| Some(theme::PRIMARY)),
                    ));
                }
            }
            "passives" => {
                total = self.working_registry.passives.len();
                for (id, p) in &self.working_registry.passives {
                    record_mod("passives", id, &p.name);
                }
            }
            "config" => {
                total = 6;
                for asset in [
                    "rules",
                    "socials",
                    "weather",
                    "reserved_names",
                    "motd",
                    "banner",
                ] {
                    record_mod(asset, asset, asset);
                }
                highlights.push((
                    "Socials".into(),
                    self.working_registry.socials.len().to_string(),
                ));
                let weather_conds = self
                    .working_registry
                    .weather
                    .as_ref()
                    .map_or(0, |w| w.conditions.len());
                highlights.push(("Weather conds".into(), weather_conds.to_string()));
            }
            _ => {
                total = 0;
            }
        }

        modified.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
        CategoryAnalytics {
            total,
            modified,
            breakdowns,
            highlights,
        }
    }

    pub(super) fn render_collection_dashboard(
        &mut self,
        area: Rect,
        buf: &mut Buffer,
        target: &CollectionTarget,
        mouse_pos: Option<(u16, u16)>,
        is_focused: bool,
    ) {
        self.collection_dashboard.new_btn_rect = None;
        self.collection_dashboard.map_btn_rect = None;
        self.collection_dashboard.last_render = CollectionListRenderOut::default();
        if area.width < 12 || area.height < 6 {
            return;
        }

        // Row 0: Header on BG_DARK
        for x in area.x..area.x + area.width {
            if let Some(cell) = buf.cell_mut((x, area.y)) {
                cell.set_char(' ');
                cell.set_bg(theme::BG_DARK);
            }
        }
        let badge = target.category.to_uppercase();
        let mut lx = area.x + 1;
        let badge_rect = Chip::new(&badge)
            .variant(ButtonVariant::Default)
            .emphasized(true)
            .render(buf, lx, area.y);
        lx = badge_rect.x + badge_rect.width + 1;

        let mut rx = area.x + area.width.saturating_sub(1);
        if matches!(target.category.as_str(), "rooms" | "areas") {
            let map_chip = Chip::new("Map (F2)").variant(ButtonVariant::Neutral);
            let mw = map_chip.width();
            if rx.saturating_sub(lx) > mw + 14 {
                rx -= mw;
                self.collection_dashboard.map_btn_rect = Some(map_chip.render(buf, rx, area.y));
                rx = rx.saturating_sub(1);
            }
        }
        if target.category != "config" {
            let new_label = format!(
                "+ New {}",
                crate::screens::entity_inspector::singularize(&target.category)
            );
            let new_chip = Chip::new(&new_label)
                .variant(ButtonVariant::Default)
                .emphasized(true);
            let nw = new_chip.width();
            if rx.saturating_sub(lx) > nw + 10 {
                rx -= nw;
                self.collection_dashboard.new_btn_rect = Some(new_chip.render(buf, rx, area.y));
                rx = rx.saturating_sub(1);
            }
        }

        buf.set_stringn(
            lx,
            area.y,
            &target.title,
            rx.saturating_sub(lx) as usize,
            Style::default()
                .fg(theme::FG)
                .bg(theme::BG_DARK)
                .add_modifier(Modifier::BOLD),
        );

        let rule = "─".repeat(area.width as usize);
        buf.set_string(
            area.x,
            area.y + 1,
            &rule,
            Style::default().fg(theme::FG_FAINT),
        );

        let analytics = self.build_category_analytics(target);
        let mod_count = analytics.modified.len();
        if mod_count > 0 {
            self.collection_dashboard.selected =
                self.collection_dashboard.selected.min(mod_count - 1);
        } else {
            self.collection_dashboard.selected = 0;
        }

        let pad_x = 2u16.min(area.width / 8);
        let content_w = area.width.saturating_sub(1);
        let inner_w = content_w.saturating_sub(pad_x * 2).max(16);
        let ox = area.x + pad_x;
        let body_top = area.y + 2;
        let body_h = area.height.saturating_sub(2);
        let sb_area = Rect::new(area.x + content_w, body_top, 1, body_h);

        // Compute total virtual height first so we can render into a virtual Buffer
        // and blit the visible band (avoiding top-edge whole-block clipping).
        let cols = if inner_w >= 56 { 2usize } else { 1usize };
        let breakdown_heights: Vec<u16> = analytics
            .breakdowns
            .iter()
            .map(|(title, rows)| BarBreakdown::new(&title.to_uppercase(), rows).desired_height())
            .collect();
        let highlights_h = if analytics.highlights.is_empty() {
            0u16
        } else {
            2 + analytics.highlights.chunks(cols).count() as u16 + 1
        };
        let modified_h = if analytics.modified.is_empty() {
            0u16
        } else {
            (2 + analytics.modified.len()) as u16 + 1
        };
        let total_h = 1u16
            + 3
            + breakdown_heights.iter().map(|h| h + 1).sum::<u16>()
            + highlights_h
            + modified_h;

        self.collection_dashboard.scroll.visible_lines = body_h as usize;
        self.collection_dashboard.scroll.total_lines = total_h as usize;
        let max_scroll = (total_h as usize).saturating_sub(body_h as usize);
        if self.collection_dashboard.scroll.offset > max_scroll {
            self.collection_dashboard.scroll.offset = max_scroll;
        }
        let scroll_y = self.collection_dashboard.scroll.offset as u16;

        let mut virt_buf = Buffer::empty(Rect::new(0, 0, inner_w, total_h.max(1)));
        for y in 0..total_h.max(1) {
            for x in 0..inner_w {
                if let Some(cell) = virt_buf.cell_mut((x, y)) {
                    cell.set_char(' ');
                    cell.set_bg(theme::BG);
                }
            }
        }

        // Top Metric Strip: strictly 2 meaningful tiles (`Total` and `Modified / Drafts`)
        let tiles = vec![
            MetricTile::new("Total", analytics.total.to_string(), None),
            MetricTile::new(
                "Modified / Drafts",
                mod_count.to_string(),
                Some(if mod_count > 0 {
                    theme::WARNING
                } else {
                    theme::FG_MUTED
                }),
            ),
        ];
        let mut vy = 1u16;
        MetricStrip::new(&tiles).render(Rect::new(0, vy, inner_w.min(64), 2), &mut virt_buf);
        vy += 3;

        // Breakdown Bars
        for ((title, rows), &dh) in analytics.breakdowns.iter().zip(breakdown_heights.iter()) {
            let upper = title.to_uppercase();
            BarBreakdown::new(&upper, rows).render(Rect::new(0, vy, inner_w, dh), &mut virt_buf);
            vy += dh + 1;
        }

        // Highlights (clean 2-column borderless key-value rows)
        if !analytics.highlights.is_empty() {
            virt_buf.set_stringn(
                0,
                vy,
                "HIGHLIGHTS",
                inner_w as usize,
                Style::default()
                    .fg(theme::PRIMARY)
                    .bg(theme::BG)
                    .add_modifier(Modifier::BOLD),
            );
            virt_buf.set_string(
                0,
                vy + 1,
                "─".repeat(inner_w as usize),
                Style::default().fg(theme::FG_FAINT).bg(theme::BG),
            );
            vy += 2;
            let col_w = inner_w / cols as u16;
            for chunk in analytics.highlights.chunks(cols) {
                for (ci, (k, v)) in chunk.iter().enumerate() {
                    let kx = (ci as u16) * col_w;
                    let kw = 16u16.min(col_w / 2);
                    virt_buf.set_stringn(
                        kx,
                        vy,
                        k,
                        kw as usize,
                        Style::default().fg(theme::FG_MUTED).bg(theme::BG),
                    );
                    virt_buf.set_stringn(
                        kx + kw + 1,
                        vy,
                        v,
                        col_w.saturating_sub(kw + 3) as usize,
                        Style::default()
                            .fg(theme::FG)
                            .bg(theme::BG)
                            .add_modifier(Modifier::BOLD),
                    );
                }
                vy += 1;
            }
            vy += 1;
        }

        // Conditional Unsaved Quick-Jump List (only when modified/draft entries exist)
        if !analytics.modified.is_empty() {
            let rows: Vec<CollectionRow> = analytics
                .modified
                .iter()
                .enumerate()
                .map(|(i, e)| {
                    let is_sel = is_focused && i == self.collection_dashboard.selected;
                    let chip_lbl = if e.is_draft { "Draft" } else { "● Mod" };
                    CollectionRow {
                        primary: e.name.clone(),
                        secondary: Some(e.id.clone()),
                        chips: vec![(chip_lbl.to_string(), ButtonVariant::Warning)],
                        actions: if is_sel {
                            vec![CollectionAction {
                                id: "open",
                                label: "Edit →",
                                variant: ButtonVariant::Default,
                            }]
                        } else {
                            Vec::new()
                        },
                        error: None,
                    }
                })
                .collect();

            let hovered_row = mouse_pos.and_then(|(c, r)| {
                if c < ox || c >= ox + inner_w || r < body_top || r >= body_top + body_h {
                    return None;
                }
                let mouse_vy = scroll_y + (r - body_top);
                let list_body_top = vy + 2;
                (mouse_vy >= list_body_top && mouse_vy < list_body_top + rows.len() as u16)
                    .then(|| (mouse_vy - list_body_top) as usize)
            });
            let list = CollectionList::new("Unsaved in this Category", mod_count, &rows)
                .selected(is_focused.then_some(self.collection_dashboard.selected))
                .hovered(hovered_row);
            let dh = list.desired_height();
            let mut render_out = list.render(Rect::new(0, vy, inner_w, dh), &mut virt_buf);
            let to_screen = |r: Rect| -> Option<Rect> {
                if r.y < scroll_y || r.y >= scroll_y.saturating_add(body_h) {
                    return None;
                }
                let sy = body_top + (r.y - scroll_y);
                let sh = r.height.min((body_top + body_h).saturating_sub(sy));
                (sh > 0).then_some(Rect::new(ox + r.x, sy, r.width, sh))
            };
            render_out.header_rect = render_out.header_rect.and_then(to_screen);
            render_out.row_rects = render_out
                .row_rects
                .into_iter()
                .filter_map(|(i, r)| to_screen(r).map(|sr| (i, sr)))
                .collect();
            render_out.row_action_rects = render_out
                .row_action_rects
                .into_iter()
                .filter_map(|(i, id, r)| to_screen(r).map(|sr| (i, id, sr)))
                .collect();
            self.collection_dashboard.last_render = render_out;
        }

        // Blit visible band into `buf` and render scrollbar.
        let vis_rows = body_h.min(total_h.saturating_sub(scroll_y));
        for row in 0..vis_rows {
            let src_y = scroll_y + row;
            let dst_y = body_top + row;
            for dx in 0..inner_w {
                if let (Some(src), Some(dst)) =
                    (virt_buf.cell((dx, src_y)), buf.cell_mut((ox + dx, dst_y)))
                {
                    *dst = src.clone();
                }
            }
        }
        (&self.collection_dashboard.scroll).render(sb_area, buf);
    }

    pub(super) fn handle_collection_key(&mut self, key: KeyEvent, target: &CollectionTarget) {
        let analytics = self.build_category_analytics(target);
        match key.code {
            KeyCode::Up | KeyCode::Char('k') if !has_action_modifier(&key) => {
                self.collection_dashboard.follow_focus = true;
                self.collection_dashboard.selected =
                    self.collection_dashboard.selected.saturating_sub(1);
            }
            KeyCode::Down | KeyCode::Char('j') if !has_action_modifier(&key) => {
                self.collection_dashboard.follow_focus = true;
                if !analytics.modified.is_empty() {
                    self.collection_dashboard.selected =
                        (self.collection_dashboard.selected + 1).min(analytics.modified.len() - 1);
                }
            }
            KeyCode::Enter => {
                if let Some(item) = analytics.modified.get(self.collection_dashboard.selected) {
                    self.open_detail(item.category.clone(), item.id.clone());
                }
            }
            KeyCode::Char('n') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                if target.category != "config" {
                    self.create_new_entity(&target.category, target.area_filter.as_deref());
                }
            }
            KeyCode::Char('m') if !has_action_modifier(&key) => {
                if matches!(target.category.as_str(), "rooms" | "areas") {
                    self.pending_action = crate::screens::ScreenAction::JumpToMapView(
                        target.area_filter.clone().unwrap_or_default(),
                    );
                }
            }
            KeyCode::Esc => {
                self.focus = super::Focus::Tree;
            }
            _ => {}
        }
    }

    pub(super) fn handle_collection_mouse(&mut self, mouse: MouseEvent, target: &CollectionTarget) {
        match mouse.kind {
            MouseEventKind::ScrollUp => {
                self.collection_dashboard.follow_focus = false;
                self.collection_dashboard.scroll.offset =
                    self.collection_dashboard.scroll.offset.saturating_sub(2);
            }
            MouseEventKind::ScrollDown => {
                self.collection_dashboard.follow_focus = false;
                let max = self
                    .collection_dashboard
                    .scroll
                    .total_lines
                    .saturating_sub(self.collection_dashboard.scroll.visible_lines);
                self.collection_dashboard.scroll.offset =
                    (self.collection_dashboard.scroll.offset + 2).min(max);
            }
            MouseEventKind::Down(MouseButton::Left) => {
                let hit = |ro: Option<Rect>| {
                    ro.is_some_and(|r| {
                        mouse.column >= r.x
                            && mouse.column < r.x + r.width
                            && mouse.row >= r.y
                            && mouse.row < r.y + r.height
                    })
                };
                if hit(self.collection_dashboard.new_btn_rect) {
                    if target.category != "config" {
                        self.create_new_entity(&target.category, target.area_filter.as_deref());
                    }
                    return;
                }
                if hit(self.collection_dashboard.map_btn_rect) {
                    self.pending_action = crate::screens::ScreenAction::JumpToMapView(
                        target.area_filter.clone().unwrap_or_default(),
                    );
                    return;
                }

                let analytics = self.build_category_analytics(target);
                for &(row_i, rect) in &self.collection_dashboard.last_render.row_rects {
                    if mouse.column >= rect.x
                        && mouse.column < rect.x + rect.width
                        && mouse.row >= rect.y
                        && mouse.row < rect.y + rect.height
                    {
                        self.collection_dashboard.selected = row_i;
                        if let Some(item) = analytics.modified.get(row_i) {
                            self.open_detail(item.category.clone(), item.id.clone());
                        }
                        return;
                    }
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::screens::entities::{CollectionTarget, EntitiesScreen};
    use oxide_core::templates::{
        HealthBounds, LootTable, MobTemplate, RaceAttributes, TemplateRegistry,
    };
    use std::collections::HashMap;
    use std::path::PathBuf;

    fn make_mob(id: &str, name: &str, ai_mode: &str) -> MobTemplate {
        MobTemplate {
            id: id.to_string(),
            name: name.to_string(),
            description: String::new(),
            short_desc: String::new(),
            level: 1,
            attributes: RaceAttributes::default(),
            health: HealthBounds {
                current: 10,
                max: 10,
            },
            armor: 0,
            damage: None,
            damage_type: None,
            unarmed_attack: None,
            race: None,
            size: "medium".to_string(),
            equipment: Vec::new(),
            xp_value: 0,
            loot: LootTable::default(),
            ai_mode: ai_mode.to_string(),
            patrol_route: Vec::new(),
            wander_rooms: Vec::new(),
            wander_area: false,
            aggro_range: 0,
            aggro_players: false,
            aggro_mobs: false,
            aggro_race: Vec::new(),
            factions: Vec::new(),
            aggro_factions: Vec::new(),
            faction_aggro_threshold: None,
            kill_impacts_faction: false,
            kill_faction_propagate: true,
            kill_faction_impacts: Vec::new(),
            trainer_types: Vec::new(),
            languages: Vec::new(),
            shop: None,
            friendly: false,
            banker: false,
            skills: Vec::new(),
            scripts: Vec::new(),
            params: HashMap::new(),
        }
    }

    #[test]
    fn test_mob_ai_mode_breakdown_merges_aggressive_alias_into_aggro() {
        let mut registry = TemplateRegistry::new();
        let aggro_mob = make_mob("goblin", "Goblin", "aggro");
        let legacy_mob = make_mob("wolf", "Wolf", "aggressive");
        let idle_mob = make_mob("villager", "Villager", "idle");
        registry.mobs.insert(aggro_mob.id.clone(), aggro_mob);
        registry.mobs.insert(legacy_mob.id.clone(), legacy_mob);
        registry.mobs.insert(idle_mob.id.clone(), idle_mob);

        let screen = EntitiesScreen::new_shared(PathBuf::from("."), registry, HashMap::new());
        let target = CollectionTarget {
            category: "mobs".to_string(),
            area_filter: None,
            title: "Mobs".to_string(),
        };
        let analytics = screen.build_category_analytics(&target);
        let (_, rows) = analytics
            .breakdowns
            .iter()
            .find(|(title, _)| title == "By AI Mode")
            .expect("By AI Mode breakdown");

        assert!(
            rows.iter().all(|r| r.label != "aggressive"),
            "legacy 'aggressive' should be normalized into 'aggro'"
        );
        let aggro_row = rows.iter().find(|r| r.label == "aggro").expect("aggro row");
        assert_eq!(aggro_row.count, 2);
    }

    #[test]
    fn test_collection_dashboard_partial_scroll_preserves_remaining_bars() {
        use ratatui::buffer::Buffer;
        use ratatui::layout::Rect;

        let mut registry = TemplateRegistry::new();
        for (id, mode) in [
            ("m1", "idle"),
            ("m2", "wander"),
            ("m3", "patrol"),
            ("m4", "aggro"),
        ] {
            let m = make_mob(id, id, mode);
            registry.mobs.insert(m.id.clone(), m);
        }
        let mut screen = EntitiesScreen::new_shared(PathBuf::from("."), registry, HashMap::new());
        let target = CollectionTarget {
            category: "mobs".to_string(),
            area_filter: None,
            title: "Mobs".to_string(),
        };
        let area = Rect::new(0, 0, 80, 12);
        // Scroll halfway through the "By AI Mode" breakdown block (starts at vy=4).
        screen.collection_dashboard.scroll.offset = 6;
        let mut buf = Buffer::empty(area);
        screen.render_collection_dashboard(area, &mut buf, &target, None, true);
        let text: String = (0..area.height)
            .map(|y| {
                (0..area.width)
                    .map(|x| buf[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n");
        assert!(
            text.contains("patrol") || text.contains("wander") || text.contains("aggro"),
            "expected partially scrolled breakdown bars to remain visible:\n{text}"
        );
    }
}
