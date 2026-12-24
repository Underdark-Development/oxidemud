use std::path::Path;

use oxide_core::templates::TemplateRegistry;

pub fn load_templates(content_path: &Path) -> TemplateRegistry {
    let (registry, _) = oxide_core::content::load_registry(content_path);
    registry
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn project_root() -> PathBuf {
        let manifest_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        manifest_dir.parent().unwrap().to_path_buf()
    }

    #[test]
    fn test_actual_content_class_filtering() {
        let content_path = project_root().join("content");
        let registry = load_templates(&content_path);

        let mut orc_classes: Vec<&str> = registry
            .available_classes_for_race("orc")
            .into_iter()
            .map(|c| c.id.as_str())
            .collect();
        orc_classes.sort();
        assert_eq!(orc_classes, vec!["ranger", "rogue", "warrior"]);
        assert!(!orc_classes.contains(&"mage"));
        assert!(!orc_classes.contains(&"cleric"));

        let mut dwarf_classes: Vec<&str> = registry
            .available_classes_for_race("dwarf")
            .into_iter()
            .map(|c| c.id.as_str())
            .collect();
        dwarf_classes.sort();
        assert_eq!(dwarf_classes, vec!["cleric", "ranger", "warrior"]);
        assert!(!dwarf_classes.contains(&"mage"));
        assert!(!dwarf_classes.contains(&"rogue"));

        let mut mage_races: Vec<&str> = registry
            .available_races_for_class("mage")
            .into_iter()
            .map(|r| r.id.as_str())
            .collect();
        mage_races.sort();
        assert_eq!(mage_races, vec!["elf", "human"]);
    }
}
