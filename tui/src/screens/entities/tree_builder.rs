use std::collections::{HashMap, HashSet};

use crate::components::{Tree, TreeNode};
use crate::screens::entities::{EntitiesScreen, NodeInfo};

impl EntitiesScreen {
    pub(super) fn rebuild_tree(&mut self) {
        let target_info = self
            .tree
            .selected_data()
            .cloned()
            .filter(|data| !data.id.is_empty())
            .or_else(|| {
                self.detail.as_ref().map(|d| NodeInfo {
                    category: d.category.clone(),
                    id: d.template_id.clone(),
                })
            });
        let old_selected_idx = self.tree.selected;

        let mut collapsed_keys = HashSet::new();
        collect_collapsed_keys(&self.tree.roots, &mut collapsed_keys);

        let filter = self
            .search
            .as_deref()
            .filter(|s| !s.is_empty())
            .map(|s| s.to_lowercase());

        let matches = |name: &str, id: &str| -> bool {
            filter.as_ref().is_none_or(|f| {
                name.to_lowercase().contains(f.as_str()) || id.to_lowercase().contains(f.as_str())
            })
        };

        let mut roots = Vec::new();

        if !self.working_registry.areas.is_empty() {
            let mut area_count = 0usize;
            let mut area_node = TreeNode::new(
                "Areas".to_string(),
                NodeInfo {
                    category: "areas".to_string(),
                    id: String::new(),
                },
            );
            let mut ids: Vec<&String> = self.working_registry.areas.keys().collect();
            ids.sort();
            for id in ids {
                let area = &self.working_registry.areas[id];
                let area_matches = matches(&area.name, id) || filter.is_none();
                let mut area_child = TreeNode::new(
                    area.name.clone(),
                    NodeInfo {
                        category: "areas_folder".into(),
                        id: id.clone(),
                    },
                );
                if area_matches {
                    let area_dirty = self.unsaved.contains(&("areas".into(), id.clone()));
                    area_child.add_child(TreeNode {
                        label: "area.toml".to_string(),
                        data: NodeInfo {
                            category: "areas".into(),
                            id: id.clone(),
                        },
                        children: Vec::new(),
                        collapsed: false,
                        dirty: area_dirty,
                    });
                }
                let mut room_count = 0usize;
                let mut room_ids: Vec<&String> = area.rooms.keys().collect();
                room_ids.sort();
                for room_id in room_ids {
                    let room = &area.rooms[room_id];
                    if matches(&room.name, room_id) {
                        let room_dirty = self.unsaved.contains(&("rooms".into(), room_id.clone()));
                        area_child.add_child(TreeNode {
                            label: room.name.clone(),
                            data: NodeInfo {
                                category: "rooms".into(),
                                id: room_id.clone(),
                            },
                            children: Vec::new(),
                            collapsed: false,
                            dirty: room_dirty,
                        });
                        room_count += 1;
                    }
                }
                if area_matches || room_count > 0 {
                    area_node.add_child(area_child);
                    area_count += 1;
                }
            }
            if area_count > 0 {
                area_node.label = format!("Areas ({area_count})");
                roots.push(area_node);
            }
        }

        let filter_str = filter.as_deref();
        add_group(
            &mut roots,
            &self.working_registry.items,
            "Items",
            "items",
            |i| i.name.clone(),
            filter_str,
            &self.unsaved,
        );
        add_group(
            &mut roots,
            &self.working_registry.mobs,
            "Mobs",
            "mobs",
            |m| m.name.clone(),
            filter_str,
            &self.unsaved,
        );
        add_group(
            &mut roots,
            &self.working_registry.quests,
            "Quests",
            "quests",
            |q| q.name.clone(),
            filter_str,
            &self.unsaved,
        );
        add_group(
            &mut roots,
            &self.working_registry.factions,
            "Factions",
            "factions",
            |f| f.name.clone(),
            filter_str,
            &self.unsaved,
        );
        add_group(
            &mut roots,
            &self.working_registry.recipes,
            "Recipes",
            "recipes",
            |r| r.name.clone(),
            filter_str,
            &self.unsaved,
        );
        add_group(
            &mut roots,
            &self.working_registry.shops,
            "Shops",
            "shops",
            |s| s.name.clone(),
            filter_str,
            &self.unsaved,
        );
        add_group(
            &mut roots,
            &self.working_registry.deities,
            "Deities",
            "deities",
            |d| d.name.clone(),
            filter_str,
            &self.unsaved,
        );
        add_group(
            &mut roots,
            &self.working_registry.races,
            "Races",
            "races",
            |r| r.name.clone(),
            filter_str,
            &self.unsaved,
        );
        add_group(
            &mut roots,
            &self.working_registry.classes,
            "Classes",
            "classes",
            |c| c.name.clone(),
            filter_str,
            &self.unsaved,
        );
        add_group(
            &mut roots,
            &self.working_registry.skills,
            "Skills",
            "skills",
            |s| s.name.clone(),
            filter_str,
            &self.unsaved,
        );
        add_group(
            &mut roots,
            &self.working_registry.stances,
            "Stances",
            "stances",
            |s| s.name.clone(),
            filter_str,
            &self.unsaved,
        );
        add_group(
            &mut roots,
            &self.working_registry.sets,
            "Sets",
            "sets",
            |s| s.name.clone(),
            filter_str,
            &self.unsaved,
        );
        add_group(
            &mut roots,
            &self.working_registry.affixes,
            "Affixes",
            "affixes",
            |a| a.name.clone(),
            filter_str,
            &self.unsaved,
        );
        add_group(
            &mut roots,
            &self.working_registry.passives,
            "Passives",
            "passives",
            |p| p.name.clone(),
            filter_str,
            &self.unsaved,
        );

        add_config_assets(&mut roots, &self.file_map);

        apply_collapsed_keys(&mut roots, &collapsed_keys, target_info.as_ref());

        let mut new_tree = Tree::new(roots);
        new_tree.search_filter = self.search.clone();
        new_tree.scroll = self.tree.scroll.clone();

        // Restore selection: prioritize matching target_info
        let flat = new_tree.flatten();
        let mut new_selection = None;
        if let Some(ref target) = target_info {
            for (idx, (_, node)) in flat.iter().enumerate() {
                if !target.id.is_empty()
                    && node.data.category == target.category
                    && node.data.id == target.id
                {
                    new_selection = Some(idx);
                    break;
                }
            }
        }

        if new_selection.is_none() {
            // Fallback: retain old index if within bounds, else 0
            if let Some(old_idx) = old_selected_idx {
                if !flat.is_empty() {
                    new_selection = Some(old_idx.min(flat.len() - 1));
                }
            } else if !flat.is_empty() {
                new_selection = Some(0);
            }
        }

        new_tree.selected = new_selection;
        new_tree.ensure_selected_visible();
        self.tree = new_tree;
    }
}

fn add_group<T, F>(
    roots: &mut Vec<TreeNode<NodeInfo>>,
    items: &HashMap<String, T>,
    label: &str,
    category: &str,
    display: F,
    filter: Option<&str>,
    unsaved: &HashSet<(String, String)>,
) where
    F: Fn(&T) -> String,
{
    if items.is_empty() {
        return;
    }
    let mut count = 0usize;
    let mut node = TreeNode::new(
        label.to_string(),
        NodeInfo {
            category: category.to_string(),
            id: String::new(),
        },
    );
    let mut ids: Vec<&String> = items.keys().collect();
    ids.sort();
    for id in ids {
        if let Some(item) = items.get(id) {
            let name = display(item);
            let is_dirty = unsaved.contains(&(category.to_string(), id.clone()));
            if filter.is_none_or(|f| {
                let fl = f.to_lowercase();
                name.to_lowercase().contains(&fl) || id.to_lowercase().contains(&fl)
            }) {
                node.add_child(TreeNode {
                    label: name,
                    data: NodeInfo {
                        category: category.to_string(),
                        id: id.clone(),
                    },
                    children: Vec::new(),
                    collapsed: false,
                    dirty: is_dirty,
                });
                count += 1;
            }
        }
    }
    if count > 0 {
        node.label = format!("{label} ({count})");
        roots.push(node);
    }
}

/// Add the "Config & Assets" group: shared-file categories (socials, weather,
/// motd, banner) that have no per-ID templates. Each is a singleton node whose
/// category/id match the FileMap key so it resolves for editing and saving.
fn add_config_assets(roots: &mut Vec<TreeNode<NodeInfo>>, file_map: &crate::content::FileMap) {
    let mut names: Vec<(&str, &str)> = Vec::new();
    for cat in ["socials", "weather", "motd", "banner"] {
        if file_map.contains_key(cat) {
            names.push((cat, cat));
        }
    }
    if names.is_empty() {
        return;
    }
    let mut node = TreeNode::new(
        "Config & Assets".to_string(),
        NodeInfo {
            category: String::new(),
            id: String::new(),
        },
    );
    let count = names.len();
    for (category, id) in names {
        node.add_child(TreeNode {
            label: category.to_string(),
            data: NodeInfo {
                category: category.to_string(),
                id: id.to_string(),
            },
            children: Vec::new(),
            collapsed: false,
            dirty: false,
        });
    }
    node.label = format!("Config & Assets ({count})");
    roots.push(node);
}

fn get_node_key(node: &TreeNode<NodeInfo>) -> String {
    if !node.data.category.is_empty() || !node.data.id.is_empty() {
        format!("{}:{}", node.data.category, node.data.id)
    } else {
        node.label
            .split_whitespace()
            .next()
            .unwrap_or(&node.label)
            .to_lowercase()
    }
}

fn collect_collapsed_keys(nodes: &[TreeNode<NodeInfo>], set: &mut HashSet<String>) {
    for node in nodes {
        if node.collapsed {
            set.insert(get_node_key(node));
        }
        collect_collapsed_keys(&node.children, set);
    }
}

fn apply_collapsed_keys(
    nodes: &mut [TreeNode<NodeInfo>],
    set: &HashSet<String>,
    target: Option<&NodeInfo>,
) {
    for node in nodes {
        let key = get_node_key(node);
        if set.contains(&key) {
            let contains_target = target.is_some_and(|t| has_target(node, t));
            if !contains_target {
                node.collapsed = true;
            }
        }
        apply_collapsed_keys(&mut node.children, set, target);
    }
}

fn has_target(node: &TreeNode<NodeInfo>, target: &NodeInfo) -> bool {
    if !target.id.is_empty() && node.data.category == target.category && node.data.id == target.id {
        return true;
    }
    node.children.iter().any(|c| has_target(c, target))
}
