pub use oxide_core::content::{
    load_registry as load_templates, load_registry_from_memory, room_path, FileMap,
};

/// Formats an entity reference for display: returns just `category` when the
/// category and id are identical (singleton config assets like `motd` and
/// `banner` register with `category == id`), otherwise `category/id`.
pub fn display_ref(category: &str, id: &str) -> String {
    if category == id {
        category.to_string()
    } else {
        format!("{category}/{id}")
    }
}

#[cfg(test)]
mod tests {
    use super::display_ref;

    #[test]
    fn display_ref_collapses_singleton_assets() {
        assert_eq!(display_ref("motd", "motd"), "motd");
        assert_eq!(display_ref("banner", "banner"), "banner");
        assert_eq!(display_ref("weather", "weather"), "weather");
        assert_eq!(display_ref("socials", "socials"), "socials");
    }

    #[test]
    fn display_ref_keeps_category_id_form() {
        assert_eq!(display_ref("mobs", "city_guard"), "mobs/city_guard");
        assert_eq!(display_ref("areas", "dwarven_hold"), "areas/dwarven_hold");
        assert_eq!(
            display_ref("rooms", "dwarven_hold:entrance"),
            "rooms/dwarven_hold:entrance"
        );
    }
}
