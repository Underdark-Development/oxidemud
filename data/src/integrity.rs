use rusqlite::{Connection, params};
use serde::Serialize;

/// Template IDs scheduled for deletion that must be checked against persisted
/// player/item/world records before a content commit may proceed.
#[derive(Debug, Clone, Default)]
pub struct DeletedTemplateRefs {
    /// Room keys in `"area_id:room_id"` format.
    pub rooms: Vec<String>,
    pub items: Vec<String>,
    pub races: Vec<String>,
    pub classes: Vec<String>,
    pub skills: Vec<String>,
    pub skill_groups: Vec<String>,
    pub deities: Vec<String>,
    pub quests: Vec<String>,
    pub factions: Vec<String>,
}

/// A persisted SQLite reference blocking deletion of a template.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ReferentialIntegrityIssue {
    pub kind: String,
    pub id: String,
    pub details: String,
}

/// Check whether any template IDs in `deleted` are still referenced by rows in
/// the SQLite database. Returns all blocking issues found.
pub fn check_deleted_template_references(
    conn: &Connection,
    deleted: &DeletedTemplateRefs,
) -> Result<Vec<ReferentialIntegrityIssue>, rusqlite::Error> {
    let mut issues = Vec::new();

    for room_key in &deleted.rooms {
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM characters WHERE current_room_key = ?1 OR recall_room_key = ?1 OR spawn_key = ?1",
            params![room_key],
            |row| row.get(0),
        )?;
        if count > 0 {
            issues.push(ReferentialIntegrityIssue {
                kind: "room".to_string(),
                id: room_key.clone(),
                details: format!("{count} persisted character(s) reference room '{room_key}'"),
            });
        }
    }

    for item_id in &deleted.items {
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM components_item WHERE template_id = ?1",
            params![item_id],
            |row| row.get(0),
        )?;
        if count > 0 {
            issues.push(ReferentialIntegrityIssue {
                kind: "item".to_string(),
                id: item_id.clone(),
                details: format!("{count} persisted item(s) reference template '{item_id}'"),
            });
        }
    }

    for race_id in &deleted.races {
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM characters WHERE LOWER(race) = LOWER(?1)",
            params![race_id],
            |row| row.get(0),
        )?;
        if count > 0 {
            issues.push(ReferentialIntegrityIssue {
                kind: "race".to_string(),
                id: race_id.clone(),
                details: format!("{count} persisted character(s) use race '{race_id}'"),
            });
        }
    }

    for class_id in &deleted.classes {
        let primary_count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM characters WHERE LOWER(class) = LOWER(?1)",
            params![class_id],
            |row| row.get(0),
        )?;
        let mut mc_count = 0i64;
        {
            let mut stmt = conn.prepare("SELECT multiclass_json FROM components_multiclass")?;
            let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
            for row in rows {
                let raw = row?;
                if json_contains_key_or_id(&raw, class_id) {
                    mc_count += 1;
                }
            }
        }
        if primary_count > 0 || mc_count > 0 {
            issues.push(ReferentialIntegrityIssue {
                kind: "class".to_string(),
                id: class_id.clone(),
                details: format!(
                    "{primary_count} character(s) and {mc_count} multiclass record(s) reference class '{class_id}'"
                ),
            });
        }
    }

    for skill_id in &deleted.skills {
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM components_skills WHERE skill_id = ?1",
            params![skill_id],
            |row| row.get(0),
        )?;
        if count > 0 {
            issues.push(ReferentialIntegrityIssue {
                kind: "skill".to_string(),
                id: skill_id.clone(),
                details: format!("{count} character skill record(s) reference skill '{skill_id}'"),
            });
        }
    }

    if !deleted.skill_groups.is_empty() {
        let mut stmt = conn.prepare("SELECT groups_json FROM components_learned_groups")?;
        let rows: Vec<String> = stmt
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        for group_id in &deleted.skill_groups {
            let count = rows
                .iter()
                .filter(|raw| learned_groups_references_id(raw, group_id))
                .count();
            if count > 0 {
                issues.push(ReferentialIntegrityIssue {
                    kind: "skill_group".to_string(),
                    id: group_id.clone(),
                    details: format!(
                        "{count} character group record(s) reference skill group '{group_id}'"
                    ),
                });
            }
        }
    }

    for deity_id in &deleted.deities {
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM components_deity WHERE LOWER(deity) = LOWER(?1)",
            params![deity_id],
            |row| row.get(0),
        )?;
        if count > 0 {
            issues.push(ReferentialIntegrityIssue {
                kind: "deity".to_string(),
                id: deity_id.clone(),
                details: format!("{count} character(s) worship deity '{deity_id}'"),
            });
        }
    }

    if !deleted.quests.is_empty() {
        let mut stmt = conn.prepare("SELECT log_json FROM components_quest_log")?;
        let logs: Vec<String> = stmt
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        for quest_id in &deleted.quests {
            let count = logs
                .iter()
                .filter(|raw| quest_log_references_id(raw, quest_id))
                .count();
            if count > 0 {
                issues.push(ReferentialIntegrityIssue {
                    kind: "quest".to_string(),
                    id: quest_id.clone(),
                    details: format!("{count} character quest log(s) reference quest '{quest_id}'"),
                });
            }
        }
    }

    if !deleted.factions.is_empty() {
        let mut stmt = conn.prepare("SELECT standing_json FROM components_faction_standing")?;
        let standings: Vec<String> = stmt
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        for faction_id in &deleted.factions {
            let count = standings
                .iter()
                .filter(|raw| faction_standing_references_id(raw, faction_id))
                .count();
            if count > 0 {
                issues.push(ReferentialIntegrityIssue {
                    kind: "faction".to_string(),
                    id: faction_id.clone(),
                    details: format!(
                        "{count} character faction standing record(s) reference '{faction_id}'"
                    ),
                });
            }
        }
    }

    Ok(issues)
}

fn json_contains_key_or_id(raw: &str, class_id: &str) -> bool {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(raw) else {
        return false;
    };
    if let Some(classes) = val.get("classes").and_then(|v| v.as_array()) {
        return classes.iter().any(|entry| {
            entry
                .get("id")
                .and_then(|v| v.as_str())
                .is_some_and(|id| id.eq_ignore_ascii_case(class_id))
        });
    }
    false
}

fn quest_log_references_id(raw: &str, quest_id: &str) -> bool {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(raw) else {
        return false;
    };
    let in_active = val
        .get("active")
        .and_then(|v| v.as_object())
        .is_some_and(|m| m.contains_key(quest_id));
    let in_completed = val
        .get("completed")
        .and_then(|v| v.as_array())
        .is_some_and(|arr| arr.iter().any(|v| v.as_str() == Some(quest_id)));
    in_active || in_completed
}

fn learned_groups_references_id(raw: &str, group_id: &str) -> bool {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(raw) else {
        return false;
    };
    val.get("groups")
        .and_then(|v| v.as_array())
        .is_some_and(|arr| arr.iter().any(|v| v.as_str() == Some(group_id)))
}

fn faction_standing_references_id(raw: &str, faction_id: &str) -> bool {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(raw) else {
        return false;
    };
    val.get("standings")
        .and_then(|v| v.as_object())
        .or_else(|| val.as_object())
        .is_some_and(|m| m.contains_key(faction_id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Database;

    #[test]
    fn check_deleted_template_references_catches_in_use_templates() {
        let db = Database::open_in_memory().unwrap();
        let conn = db.conn();

        conn.execute(
            "INSERT INTO accounts (username, password_hash) VALUES ('u1', 'h')",
            [],
        )
        .unwrap();
        let acc_id = conn.last_insert_rowid();
        conn.execute("INSERT INTO entities (type) VALUES ('player')", [])
            .unwrap();
        let ent_id = conn.last_insert_rowid();
        conn.execute(
            "INSERT INTO characters (account_id, name, race, class, entity_id, current_room_key, recall_room_key)
             VALUES (?1, 'Hero', 'elf', 'mage', ?2, 'vale:square', 'vale:temple')",
            params![acc_id, ent_id],
        )
        .unwrap();

        conn.execute("INSERT INTO entities (type) VALUES ('item')", [])
            .unwrap();
        let item_ent = conn.last_insert_rowid();
        conn.execute(
            "INSERT INTO components_item (entity_id, template_id) VALUES (?1, 'iron_sword')",
            params![item_ent],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO components_skills (entity_id, skill_id, rank) VALUES (?1, 'fireball', 3)",
            params![ent_id],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO components_deity (entity_id, deity) VALUES (?1, 'solaris')",
            params![ent_id],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO components_learned_groups (entity_id, groups_json) VALUES (?1, '{\"groups\":[\"combat\"],\"standalone_skills\":[],\"creation_points\":4}')",
            params![ent_id],
        )
        .unwrap();

        let refs = DeletedTemplateRefs {
            rooms: vec!["vale:square".into(), "vale:unused".into()],
            items: vec!["iron_sword".into(), "unused_dagger".into()],
            races: vec!["elf".into()],
            classes: vec!["mage".into()],
            skills: vec!["fireball".into()],
            skill_groups: vec!["combat".into(), "unused_group".into()],
            deities: vec!["solaris".into()],
            quests: vec![],
            factions: vec![],
        };

        let issues = check_deleted_template_references(conn, &refs).unwrap();
        assert_eq!(issues.len(), 7, "issues: {issues:?}");
        assert!(
            issues
                .iter()
                .any(|i| i.kind == "skill_group" && i.id == "combat")
        );
        assert!(!issues.iter().any(|i| i.id == "unused_group"));
        assert!(
            issues
                .iter()
                .any(|i| i.kind == "room" && i.id == "vale:square")
        );
        assert!(!issues.iter().any(|i| i.id == "vale:unused"));
        assert!(
            issues
                .iter()
                .any(|i| i.kind == "item" && i.id == "iron_sword")
        );
        assert!(!issues.iter().any(|i| i.id == "unused_dagger"));
        assert!(issues.iter().any(|i| i.kind == "race" && i.id == "elf"));
        assert!(issues.iter().any(|i| i.kind == "class" && i.id == "mage"));
        assert!(
            issues
                .iter()
                .any(|i| i.kind == "skill" && i.id == "fireball")
        );
        assert!(
            issues
                .iter()
                .any(|i| i.kind == "deity" && i.id == "solaris")
        );
    }
}
