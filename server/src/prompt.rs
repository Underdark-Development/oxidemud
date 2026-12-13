use oxide_core::{prompt, Entity, Player, World};

use crate::config;
use crate::registry::ConnectionRegistry;

fn send_prompt_with_prefix(
    world: &World,
    entity: Entity,
    registry: &ConnectionRegistry,
    prefix: &str,
) {
    let template = world
        .query_one::<&Player>(entity)
        .ok()
        .and_then(|mut q| q.get().cloned())
        .and_then(|p| p.prompt)
        .unwrap_or_else(|| config::get().default_prompt.clone());

    let vars = prompt::build_vars(world, entity);
    let rendered = prompt::render_prompt(&template, &vars);

    if let Some(tx) = registry.sender(entity) {
        let mut prompt_bytes = b"\x00\xFFPROMPT\x00".to_vec();
        if !prefix.is_empty() {
            prompt_bytes.extend_from_slice(prefix.as_bytes());
        }
        prompt_bytes.extend_from_slice(rendered.as_bytes());
        let _ = tx.send(prompt_bytes);
    }
}

pub fn send_player_prompt(world: &World, entity: Entity, registry: &ConnectionRegistry) {
    send_prompt_with_prefix(world, entity, registry, "");
}

pub fn send_preview_prompt(world: &World, entity: Entity, registry: &ConnectionRegistry) {
    send_prompt_with_prefix(world, entity, registry, "[PREVIEW] ");
}

pub fn broadcast_prompts(world: &World, registry: &ConnectionRegistry) {
    let template_map: Vec<(Entity, String)> = registry
        .connected_entities()
        .iter()
        .map(|&entity| {
            let template = world
                .query_one::<&Player>(entity)
                .ok()
                .and_then(|mut q| q.get().cloned())
                .and_then(|p| p.prompt)
                .unwrap_or_else(|| config::get().default_prompt.clone());
            (entity, template)
        })
        .collect();

    for (entity, template) in template_map {
        let vars = prompt::build_vars(world, entity);
        let rendered = prompt::render_prompt(&template, &vars);
        if let Some(tx) = registry.sender(entity) {
            let mut prompt_bytes = b"\x00\xFFPROMPT\x00".to_vec();
            prompt_bytes.extend_from_slice(rendered.as_bytes());
            let _ = tx.send(prompt_bytes);
        }
    }
}
