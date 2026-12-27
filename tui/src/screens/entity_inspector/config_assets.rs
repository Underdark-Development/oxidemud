use crate::components::Table;
use crate::screens::entity_inspector::EntityInspectorScreen;

/// Form-mode summary for the shared-file "config & text asset" categories.
///
/// These categories are opened directly in raw editor mode (see
/// `is_raw_content_category`); the form view only shows a short summary so
/// the user knows where the real content lives.
impl EntityInspectorScreen {
    pub(super) fn load_config_asset(&self, table: &mut Table) {
        match self.category.as_str() {
            "rules" => {
                let rules = &self.registry.rules;
                Self::add_field(table, "category", "rules");
                Self::add_field(table, "max_level", rules.progression.max_level);
                Self::add_field(table, "pvp_enabled", rules.combat.pvp_enabled);
                Self::add_field(
                    table,
                    "multiclass_enabled",
                    rules.progression.multiclass_enabled,
                );
                Self::add_field(table, "edit_mode", "shared rules.toml (Raw TOML)");
            }
            "socials" => {
                Self::add_field(table, "category", "socials");
                Self::add_field(table, "definitions", self.registry.socials.len());
                Self::add_field(table, "edit_mode", "shared socials.toml (Raw TOML)");
            }
            "weather" => {
                let conditions = self
                    .registry
                    .weather
                    .as_ref()
                    .map_or(0, |w| w.conditions.len());
                let seasons = self
                    .registry
                    .weather
                    .as_ref()
                    .map_or(0, |w| w.seasons.len());
                let zones = self.registry.weather.as_ref().map_or(0, |w| w.zones.len());
                Self::add_field(table, "category", "weather");
                Self::add_field(table, "conditions", conditions);
                Self::add_field(table, "seasons", seasons);
                Self::add_field(table, "zones", zones);
                Self::add_field(table, "edit_mode", "shared weather.toml (Raw TOML)");
            }
            "reserved_names" => {
                let rn = &self.registry.reserved_names;
                Self::add_field(table, "category", "reserved_names");
                Self::add_field(table, "system", rn.system.len());
                Self::add_field(table, "imm_only", rn.imm_only.len());
                Self::add_field(table, "blocked_prefixes", rn.blocked_prefixes.len());
                Self::add_field(table, "creatures", rn.creatures.len());
                Self::add_field(table, "custom", rn.custom.len());
                Self::add_field(table, "edit_mode", "shared reserved_names.toml (Raw TOML)");
            }
            "motd" => {
                Self::add_field(table, "category", "motd");
                Self::add_field(table, "edit_mode", "motd.txt (plain text)");
            }
            "banner" => {
                Self::add_field(table, "category", "banner");
                Self::add_field(table, "edit_mode", "banner.txt (plain text)");
            }
            cat => {
                Self::add_field(table, "category", cat);
                Self::add_field(table, "edit_mode", "unrecognized config asset");
            }
        }
    }
}
