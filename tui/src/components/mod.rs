mod actions;
pub mod button;
pub mod checkbox;
pub mod chip;
pub mod collection_list;
pub mod command_palette;
pub mod context_menu;
pub mod dialog;
pub mod diff_view;
pub mod dropdown;
pub mod form_field;
pub mod fuzzy;
pub mod hint_bar;
pub mod log_stream;
pub mod menu_bar;
pub mod metric_strip;
pub mod modal;
pub mod record_modal;
mod scroll_state;
pub mod table;
pub mod tabs;
pub mod text_editor_modal;
pub mod text_input;
pub mod tooltip;
mod tree;

pub use actions::CommandAction;
pub use button::{Button, ButtonRow, ButtonRowAlign};
pub use checkbox::Checkbox;
pub use chip::Chip;
pub use collection_list::{
    CollectionAction, CollectionList, CollectionListRenderOut, CollectionRow,
};
pub use command_palette::{CommandPalette, PaletteItem};
pub use context_menu::{ContextMenu, ContextMenuAction};
pub use dialog::Dialog;
pub use diff_view::{DiffLine, DiffLineKind, DiffView, compute_line_diff};
pub use dropdown::{DropdownAction, DropdownList};
pub use form_field::{
    FieldHitRects, FieldStatus, FormField, rich_text_to_ratatui_style, wrap_plain_text,
    wrap_rich_text,
};
pub use fuzzy::{fuzzy_highlight_indices, fuzzy_match_item, fuzzy_match_score};
pub use hint_bar::HintBar;
pub use log_stream::{LogStream, split_highlight_utf8};
pub use menu_bar::MenuBar;
pub use metric_strip::{BarBreakdown, BarRow, MetricStrip, MetricTile};
pub use modal::{Modal, ModalKeyAction, dim_backdrop};
pub use record_modal::{CatalogContext, RecordField, RecordFieldValue, RecordModal};
pub use scroll_state::ScrollState;
pub use table::{Badge, BadgeKind, BadgeSpan, RowBadges, RowErrorInfo, Table};
pub use tabs::{Tabs, TabsStyle};
pub use text_editor_modal::{TextEditorAction, TextEditorModal};
pub use text_input::{InputFilter, TextInput};
pub use tooltip::TooltipPopup;
pub use tree::{Tree, TreeNode};

/// Formats a snake_case or dotted identifier into Title Case with proper acronym casing
/// (e.g. `"ai_mode"` -> `"AI Mode"`, `"target_id"` -> `"Target ID"`).
pub fn humanize_key(key: &str) -> String {
    let parts: Vec<String> = key
        .split(['_', '.'])
        .filter(|p| !p.is_empty())
        .map(|p| {
            let lower = p.to_ascii_lowercase();
            match lower.as_str() {
                "ai" => "AI".to_string(),
                "id" => "ID".to_string(),
                "ids" => "IDs".to_string(),
                "hp" => "HP".to_string(),
                "mp" => "MP".to_string(),
                "xp" => "XP".to_string(),
                "ac" => "AC".to_string(),
                "npc" => "NPC".to_string(),
                "npcs" => "NPCs".to_string(),
                "bab" => "BAB".to_string(),
                "aoe" => "AoE".to_string(),
                "dps" => "DPS".to_string(),
                "dot" => "DoT".to_string(),
                "hot" => "HoT".to_string(),
                "pvp" => "PvP".to_string(),
                "pve" => "PvE".to_string(),
                "ui" => "UI".to_string(),
                "url" => "URL".to_string(),
                "uuid" => "UUID".to_string(),
                "motd" => "MOTD".to_string(),
                "toml" => "TOML".to_string(),
                "rpc" => "RPC".to_string(),
                "wal" => "WAL".to_string(),
                "ecs" => "ECS".to_string(),
                _ => {
                    let mut chars = p.chars();
                    match chars.next() {
                        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                        None => String::new(),
                    }
                }
            }
        })
        .collect();
    parts.join(" ")
}

#[cfg(test)]
mod tests {
    use super::humanize_key;

    #[test]
    fn humanize_key_preserves_acronyms() {
        assert_eq!(humanize_key("ai_mode"), "AI Mode");
        assert_eq!(humanize_key("max_hp"), "Max HP");
        assert_eq!(humanize_key("target_id"), "Target ID");
        assert_eq!(humanize_key("giver_npc"), "Giver NPC");
        assert_eq!(humanize_key("exits.north"), "Exits North");
    }
}
