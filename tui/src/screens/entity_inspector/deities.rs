use crate::components::Table;
use crate::screens::entity_inspector::EntityInspectorScreen;

impl EntityInspectorScreen {
    pub(super) fn load_deities(&self, table: &mut Table) {
        let deity = match self.registry.deities.get(&self.template_id) {
            Some(d) => d,
            None => return,
        };

        Self::add_field(table, "id", &deity.id);
        Self::add_field(table, "name", &deity.name);
        Self::add_field(table, "description", &deity.description);
        Self::add_field(
            table,
            "alignment",
            deity.alignment.as_deref().unwrap_or("(none)"),
        );
        Self::add_field(table, "symbol", &deity.symbol);
        Self::add_field(
            table,
            "favored_weapon",
            deity.favored_weapon.as_deref().unwrap_or("(none)"),
        );

        match &deity.prayer_effect {
            Some(p) => Self::add_field(
                table,
                "prayer_effect",
                format!(
                    "buff: {} ({}s, cooldown {}s) — {}",
                    p.buff_id, p.duration_secs, p.cooldown_secs, p.description
                ),
            ),
            None => Self::add_field(table, "prayer_effect", "(none)"),
        }

        add_string_array(table, &deity.tenets, "tenets");
        add_string_array(table, &deity.domains, "domains");
        add_string_array(table, &deity.allowed_races, "allowed_races");
        add_string_array(table, &deity.allowed_classes, "allowed_classes");
        add_string_array(table, &deity.allowed_alignments, "allowed_alignments");

        let mut params: Vec<(&String, &String)> = deity.params.iter().collect();
        params.sort_by(|a, b| a.0.cmp(b.0));
        let params_str = params
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join(", ");
        Self::add_field(
            table,
            "params",
            if params_str.is_empty() {
                "(none)".to_string()
            } else {
                params_str
            },
        );
    }

    pub(super) fn update_deities(&mut self, field: &str, value: &str) -> Result<(), String> {
        let deity = self
            .registry
            .deities
            .get_mut(&self.template_id)
            .ok_or_else(|| "deity not found".to_string())?;
        match field {
            "id" => deity.id = value.to_string(),
            "name" => deity.name = value.to_string(),
            "description" => deity.description = value.to_string(),
            "alignment" => {
                if value.is_empty() || value == "(none)" {
                    deity.alignment = None;
                } else {
                    deity.alignment = Some(value.to_string());
                }
            }
            "symbol" => deity.symbol = value.to_string(),
            "favored_weapon" => {
                if value.is_empty() || value == "(none)" {
                    deity.favored_weapon = None;
                } else {
                    deity.favored_weapon = Some(value.to_string());
                }
            }
            "params" => {
                deity.params.clear();
                for pair in value.split(',') {
                    let pair = pair.trim();
                    if pair.is_empty() {
                        continue;
                    }
                    match pair.split_once('=') {
                        Some((k, v)) => {
                            deity
                                .params
                                .insert(k.trim().to_string(), v.trim().to_string());
                        }
                        None => {
                            deity.params.insert(pair.to_string(), String::new());
                        }
                    };
                }
            }
            _ if field.starts_with("tenets[") => {
                update_list(field, "tenets[", &mut deity.tenets, value)?;
            }
            _ if field.starts_with("domains[") => {
                update_list(field, "domains[", &mut deity.domains, value)?;
            }
            _ if field.starts_with("allowed_races[") => {
                update_list(field, "allowed_races[", &mut deity.allowed_races, value)?;
            }
            _ if field.starts_with("allowed_classes[") => {
                update_list(field, "allowed_classes[", &mut deity.allowed_classes, value)?;
            }
            _ if field.starts_with("allowed_alignments[") => {
                update_list(
                    field,
                    "allowed_alignments[",
                    &mut deity.allowed_alignments,
                    value,
                )?;
            }
            _ => return Err(format!("unknown deity field: {field}")),
        }
        Ok(())
    }

    pub(super) fn add_deity_array(&mut self, prefix: &str, index: usize) -> Result<(), String> {
        let deity = self
            .registry
            .deities
            .get_mut(&self.template_id)
            .ok_or("deity not found")?;
        let len = deity_array(prefix, deity).map(|l| l.len()).unwrap_or(0);
        let list = deity_array(prefix, deity)?;
        list.insert((index + 1).min(len), default_list_item(prefix)?);
        Ok(())
    }

    pub(super) fn remove_deity_array(&mut self, prefix: &str, index: usize) -> Result<(), String> {
        let deity = self
            .registry
            .deities
            .get_mut(&self.template_id)
            .ok_or("deity not found")?;
        let list = deity_array(prefix, deity)?;
        if index < list.len() {
            list.remove(index);
        }
        Ok(())
    }

    pub(super) fn clear_deity_array(&mut self, prefix: &str) -> Result<(), String> {
        let deity = self
            .registry
            .deities
            .get_mut(&self.template_id)
            .ok_or("deity not found")?;
        deity_array(prefix, deity)?.clear();
        Ok(())
    }

    pub(super) fn swap_deity_array(
        &mut self,
        prefix: &str,
        i1: usize,
        i2: usize,
    ) -> Result<(), String> {
        let deity = self
            .registry
            .deities
            .get_mut(&self.template_id)
            .ok_or("deity not found")?;
        let list = deity_array(prefix, deity)?;
        if i1 < list.len() && i2 < list.len() {
            list.swap(i1, i2);
        }
        Ok(())
    }
}

fn add_string_array(table: &mut Table, items: &[String], name: &str) {
    EntityInspectorScreen::add_array_header(table, name, items.len());
    let total = items.len();
    for (i, item) in items.iter().enumerate() {
        EntityInspectorScreen::add_array_item(table, &format!("{name}[{i}]"), item, i, total);
    }
}

fn deity_array<'a>(
    prefix: &str,
    deity: &'a mut oxide_core::templates::DeityTemplate,
) -> Result<&'a mut Vec<String>, String> {
    match prefix {
        "tenets" => Ok(&mut deity.tenets),
        "domains" => Ok(&mut deity.domains),
        "allowed_races" => Ok(&mut deity.allowed_races),
        "allowed_classes" => Ok(&mut deity.allowed_classes),
        "allowed_alignments" => Ok(&mut deity.allowed_alignments),
        _ => Err(format!("unknown deity array: {prefix}")),
    }
}

fn default_list_item(prefix: &str) -> Result<String, String> {
    Ok(match prefix {
        "tenets" => "a tenet".to_string(),
        "domains" => "a_domain".to_string(),
        "allowed_races" => "human".to_string(),
        "allowed_classes" => "warrior".to_string(),
        "allowed_alignments" => "neutral".to_string(),
        _ => return Err(format!("unknown deity array: {prefix}")),
    })
}

fn array_index(field: &str, prefix: &str) -> Result<usize, String> {
    let rest = &field[prefix.len()..];
    let end = rest
        .find(']')
        .ok_or_else(|| format!("malformed array field: {field}"))?;
    rest[..end]
        .parse()
        .map_err(|_| format!("invalid index in field: {field}"))
}

fn update_list(field: &str, prefix: &str, list: &mut [String], value: &str) -> Result<(), String> {
    let idx = array_index(field, prefix)?;
    if let Some(item) = list.get_mut(idx) {
        *item = value.to_string();
        Ok(())
    } else {
        Err(format!("index {idx} out of range"))
    }
}
