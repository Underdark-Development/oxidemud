use crate::components::Table;
use crate::screens::entity_inspector::EntityInspectorScreen;
use oxide_core::templates::{ShopInventoryCount, ShopInventoryEntry};

impl EntityInspectorScreen {
    pub(super) fn load_shops(&self, table: &mut Table) {
        let shop = match self.registry.shops.get(&self.template_id) {
            Some(s) => s,
            None => return,
        };

        Self::add_field(table, "id", &shop.id);
        Self::add_field(table, "name", &shop.name);
        Self::add_field(table, "buy_rate", shop.buy_rate);
        Self::add_field(table, "sell_rate", shop.sell_rate);
        Self::add_field(table, "restock_secs", shop.restock_secs);

        Self::add_array_header(table, "buy_types", shop.buy_types.len());
        let n_buy_types = shop.buy_types.len();
        for (i, t) in shop.buy_types.iter().enumerate() {
            Self::add_array_item(table, &format!("buy_types[{i}]"), t, i, n_buy_types);
        }

        let mut price_mods: Vec<(&String, &f64)> = shop.price_mods.iter().collect();
        price_mods.sort_by(|a, b| a.0.cmp(b.0));
        Self::add_array_header(table, "price_mods", price_mods.len());
        for (i, (k, v)) in price_mods.iter().enumerate() {
            Self::add_array_item(
                table,
                &format!("price_mods[{i}]"),
                format!("{k}={v}"),
                i,
                price_mods.len(),
            );
        }

        Self::add_array_header(table, "inventory", shop.inventory.len());
        let n_inv = shop.inventory.len();
        for (i, e) in shop.inventory.iter().enumerate() {
            Self::add_array_item(table, &format!("inventory[{i}].item"), &e.item, i, n_inv);
            Self::add_array_item(
                table,
                &format!("inventory[{i}].count.min"),
                e.count.min,
                i,
                n_inv,
            );
            Self::add_array_item(
                table,
                &format!("inventory[{i}].count.max"),
                e.count.max,
                i,
                n_inv,
            );
            Self::add_array_item(table, &format!("inventory[{i}].price"), e.price, i, n_inv);
        }
    }

    pub(super) fn update_shops(&mut self, field: &str, value: &str) -> Result<(), String> {
        let shop = self
            .registry
            .shops
            .get_mut(&self.template_id)
            .ok_or_else(|| "shop not found".to_string())?;
        match field {
            "id" => shop.id = value.to_string(),
            "name" => shop.name = value.to_string(),
            "buy_rate" => shop.buy_rate = value.parse().map_err(|_| "buy_rate must be a number")?,
            "sell_rate" => {
                shop.sell_rate = value.parse().map_err(|_| "sell_rate must be a number")?
            }
            "restock_secs" => {
                shop.restock_secs = value.parse().map_err(|_| "restock_secs must be a number")?
            }
            _ if field.starts_with("buy_types[") => {
                let idx = field_index(field, "buy_types[")?;
                set_list_item(&mut shop.buy_types, idx, value)?;
            }
            _ if field.starts_with("price_mods[") => {
                let idx = field_index(field, "price_mods[")?;
                let mut keys: Vec<String> = shop.price_mods.keys().cloned().collect();
                keys.sort();
                let key = keys
                    .get(idx)
                    .cloned()
                    .ok_or_else(|| "price_mods index out of range".to_string())?;
                match value.split_once('=') {
                    Some((k, v)) => {
                        shop.price_mods.remove(&key);
                        shop.price_mods.insert(
                            k.trim().to_string(),
                            v.trim()
                                .parse()
                                .map_err(|_| "price_mod value must be a number")?,
                        );
                    }
                    None => {
                        shop.price_mods.insert(
                            key,
                            value
                                .parse()
                                .map_err(|_| "price_mod value must be a number")?,
                        );
                    }
                }
            }
            _ if field.starts_with("inventory[") => {
                let (idx, sub) = field_subfield(field, "inventory[")?;
                let entry = shop
                    .inventory
                    .get_mut(idx)
                    .ok_or_else(|| "inventory index out of range".to_string())?;
                match sub.as_str() {
                    ".item" => entry.item = value.to_string(),
                    ".count.min" => {
                        entry.count.min = value.parse().map_err(|_| "count must be a number")?
                    }
                    ".count.max" => {
                        entry.count.max = value.parse().map_err(|_| "count must be a number")?
                    }
                    ".price" => {
                        entry.price = value.parse().map_err(|_| "price must be a number")?
                    }
                    _ => return Err(format!("unknown inventory field: {field}")),
                }
            }
            _ => return Err(format!("unknown shop field: {field}")),
        }
        Ok(())
    }

    pub(super) fn add_shop_array(&mut self, prefix: &str, index: usize) -> Result<(), String> {
        let shop = self
            .registry
            .shops
            .get_mut(&self.template_id)
            .ok_or("shop not found")?;
        match prefix {
            "buy_types" => {
                shop.buy_types
                    .insert((index + 1).min(shop.buy_types.len()), "misc".to_string());
            }
            "price_mods" => {
                shop.price_mods.insert(format!("new_mod_{index}"), 100.0);
            }
            "inventory" => {
                shop.inventory.insert(
                    (index + 1).min(shop.inventory.len()),
                    ShopInventoryEntry {
                        item: "item_id".to_string(),
                        count: ShopInventoryCount { min: 1, max: 1 },
                        price: 0,
                    },
                );
            }
            _ => return Err(format!("unknown shop array: {prefix}")),
        }
        Ok(())
    }

    pub(super) fn remove_shop_array(&mut self, prefix: &str, index: usize) -> Result<(), String> {
        let shop = self
            .registry
            .shops
            .get_mut(&self.template_id)
            .ok_or("shop not found")?;
        match prefix {
            "buy_types" => {
                if index < shop.buy_types.len() {
                    shop.buy_types.remove(index);
                }
            }
            "price_mods" => {
                let mut keys: Vec<String> = shop.price_mods.keys().cloned().collect();
                keys.sort();
                if let Some(key) = keys.get(index) {
                    shop.price_mods.remove(key);
                }
            }
            "inventory" => {
                if index < shop.inventory.len() {
                    shop.inventory.remove(index);
                }
            }
            _ => return Err(format!("unknown shop array: {prefix}")),
        }
        Ok(())
    }

    pub(super) fn clear_shop_array(&mut self, prefix: &str) -> Result<(), String> {
        let shop = self
            .registry
            .shops
            .get_mut(&self.template_id)
            .ok_or("shop not found")?;
        match prefix {
            "buy_types" => shop.buy_types.clear(),
            "price_mods" => shop.price_mods.clear(),
            "inventory" => shop.inventory.clear(),
            _ => return Err(format!("unknown shop array: {prefix}")),
        }
        Ok(())
    }

    pub(super) fn swap_shop_array(
        &mut self,
        prefix: &str,
        i1: usize,
        i2: usize,
    ) -> Result<(), String> {
        let shop = self
            .registry
            .shops
            .get_mut(&self.template_id)
            .ok_or("shop not found")?;
        match prefix {
            "buy_types" => {
                if i1 < shop.buy_types.len() && i2 < shop.buy_types.len() {
                    shop.buy_types.swap(i1, i2);
                }
            }
            "inventory" => {
                if i1 < shop.inventory.len() && i2 < shop.inventory.len() {
                    shop.inventory.swap(i1, i2);
                }
            }
            "price_mods" => {}
            _ => return Err(format!("unknown shop array: {prefix}")),
        }
        Ok(())
    }
}

fn field_index(field: &str, prefix: &str) -> Result<usize, String> {
    let rest = &field[prefix.len()..];
    let end = rest
        .find(']')
        .ok_or_else(|| format!("malformed array field: {field}"))?;
    rest[..end]
        .parse()
        .map_err(|_| format!("invalid index in field: {field}"))
}

fn field_subfield(field: &str, prefix: &str) -> Result<(usize, String), String> {
    let rest = &field[prefix.len()..];
    let end = rest
        .find(']')
        .ok_or_else(|| format!("malformed array field: {field}"))?;
    let idx: usize = rest[..end]
        .parse()
        .map_err(|_| format!("invalid index in field: {field}"))?;
    Ok((idx, rest[end + 1..].to_string()))
}

fn set_list_item(list: &mut [String], index: usize, value: &str) -> Result<(), String> {
    if let Some(item) = list.get_mut(index) {
        *item = value.to_string();
        Ok(())
    } else {
        Err(format!("index {index} out of range"))
    }
}
