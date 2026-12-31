use crate::context::{check_reentrancy_depth, push_script_context};
use crate::engine::ScriptEngine;
use oxide_core::script_dispatch::{collect_learned_skill_scripts, collect_say_scripts};
use oxide_core::{DamageType, Entity, HitContext, ScriptingBridge, World};
use rhai::Scope;

fn log_script_error(hook: &'static str, script: &str, err: &str) {
    tracing::warn!(hook, script, error = %err, "Script execution failed");
}

fn notify_script_error(entity: Entity, script: &str, err: &str) {
    if let Some(bridge) = oxide_core::scripting::get_message_bridge() {
        bridge.send_to_entity(entity, &format!("[Script Error in '{}']: {}", script, err));
    }
}

fn is_missing_entrypoint(err: &rhai::EvalAltResult, entrypoint: &str) -> bool {
    match err {
        rhai::EvalAltResult::ErrorFunctionNotFound(sig, _) => {
            sig == entrypoint
                || sig
                    .strip_prefix(entrypoint)
                    .is_some_and(|rest| rest.trim_start().starts_with('('))
        }
        _ => false,
    }
}

impl ScriptingBridge for ScriptEngine {
    fn execute_trigger(
        &self,
        script: &str,
        entity: Entity,
        actor: Option<Entity>,
        target: Option<Entity>,
        world: &mut World,
    ) -> Result<bool, String> {
        check_reentrancy_depth()?;
        let script_params = world
            .query_one::<&oxide_core::ScriptParams>(entity)
            .ok()
            .and_then(|mut q| q.get().map(|p| p.0.clone()));
        let _guard = push_script_context(entity, actor, target, world);
        let ast = self.get_ast(script)?;
        let mut scope = Scope::new();
        scope.push("self", entity);
        scope.push("actor", actor);
        scope.push("target", target);

        if let Some(params) = script_params {
            for (k, v) in params {
                scope.push(k, v);
            }
        }

        self.engine
            .call_fn::<bool>(&mut scope, &ast, "on_trigger", ())
            .map_err(|e| {
                let err_str = e.to_string();
                log_script_error("on_trigger", script, &err_str);
                if let Some(act) = actor.or(Some(entity)) {
                    notify_script_error(act, script, &err_str);
                }
                err_str
            })
    }

    fn execute_combat_hit_hook(
        &self,
        attacker: Entity,
        target: Entity,
        is_offhand: bool,
        world: &mut World,
    ) -> Result<HitContext, String> {
        check_reentrancy_depth()?;
        let mut skill_scripts = collect_learned_skill_scripts(world, attacker);
        for s in collect_learned_skill_scripts(world, target) {
            if !skill_scripts.contains(&s) {
                skill_scripts.push(s);
            }
        }
        let _guard = push_script_context(target, Some(attacker), Some(target), world);
        let mut hit_ctx = HitContext {
            attacker,
            target,
            is_offhand,
            is_aborted: false,
            abort_reason: None,
            hit_modifier: 0,
            override_hit: None,
        };

        for script_path in skill_scripts {
            if hit_ctx.is_aborted {
                break;
            }
            if let Ok(ast) = self.get_ast(&script_path) {
                let mut scope = Scope::new();
                scope.push("hit_ctx", hit_ctx.clone());

                match self
                    .engine
                    .call_fn::<HitContext>(&mut scope, &ast, "on_combat_hit", ())
                {
                    Ok(returned_ctx) => {
                        hit_ctx = returned_ctx;
                    }
                    Err(e) => {
                        let err_str = e.to_string();
                        if !err_str.contains("Function not found") {
                            log_script_error("on_combat_hit", &script_path, &err_str);
                            notify_script_error(target, &script_path, &err_str);
                        }
                    }
                }
            }
        }

        Ok(hit_ctx)
    }

    fn execute_combat_damage_hook(
        &self,
        attacker: Entity,
        target: Entity,
        damage: i32,
        damage_type: DamageType,
        world: &mut World,
    ) -> Result<(i32, DamageType), String> {
        check_reentrancy_depth()?;
        let mut skill_scripts = collect_learned_skill_scripts(world, attacker);
        for s in collect_learned_skill_scripts(world, target) {
            if !skill_scripts.contains(&s) {
                skill_scripts.push(s);
            }
        }
        let _guard = push_script_context(target, Some(attacker), Some(target), world);
        let mut final_damage = damage;
        let final_type = damage_type;

        for script_path in skill_scripts {
            if let Ok(ast) = self.get_ast(&script_path) {
                let mut scope = Scope::new();

                let type_str = format!("{:?}", final_type).to_lowercase();
                match self.engine.call_fn::<i64>(
                    &mut scope,
                    &ast,
                    "on_combat_damage",
                    (final_damage as i64, type_str),
                ) {
                    Ok(mod_dmg) => {
                        final_damage = mod_dmg.clamp(0, i32::MAX as i64) as i32;
                    }
                    Err(e) => {
                        let err_str = e.to_string();
                        if !err_str.contains("Function not found") {
                            log_script_error("on_combat_damage", &script_path, &err_str);
                            notify_script_error(target, &script_path, &err_str);
                        }
                    }
                }
            }
        }

        Ok((final_damage, final_type))
    }

    fn execute_combat_round_hook(
        &self,
        attacker: Entity,
        target: Entity,
        world: &mut World,
    ) -> Result<u8, String> {
        check_reentrancy_depth()?;
        let skill_scripts = collect_learned_skill_scripts(world, attacker);
        if skill_scripts.is_empty() {
            return Ok(0);
        }
        let _guard = push_script_context(attacker, Some(attacker), Some(target), world);
        let mut bonus_swings: u8 = 0;

        for script_path in skill_scripts {
            if let Ok(ast) = self.get_ast(&script_path) {
                let mut scope = Scope::new();
                match self.engine.call_fn::<i64>(
                    &mut scope,
                    &ast,
                    "on_combat_round",
                    (attacker, target),
                ) {
                    Ok(extra) if extra > 0 => {
                        bonus_swings = bonus_swings.saturating_add(extra.min(4) as u8).min(4);
                    }
                    Ok(_) => {}
                    Err(e) => {
                        let err_str = e.to_string();
                        if !err_str.contains("Function not found") {
                            log_script_error("on_combat_round", &script_path, &err_str);
                            notify_script_error(attacker, &script_path, &err_str);
                        }
                    }
                }
            }
        }

        Ok(bonus_swings)
    }

    fn execute_regen_tick_hook(
        &self,
        entity: Entity,
        hp_gain: i32,
        mana_gain: i32,
        stamina_gain: i32,
        world: &mut World,
    ) -> Result<(i32, i32, i32), String> {
        check_reentrancy_depth()?;
        let skill_scripts = collect_learned_skill_scripts(world, entity);
        if skill_scripts.is_empty() {
            return Ok((hp_gain, mana_gain, stamina_gain));
        }
        let _guard = push_script_context(entity, Some(entity), None, world);
        let mut hp = hp_gain;
        let mut mana = mana_gain;
        let mut stamina = stamina_gain;

        for script_path in skill_scripts {
            if let Ok(ast) = self.get_ast(&script_path) {
                let mut scope = Scope::new();
                match self.engine.call_fn::<rhai::Dynamic>(
                    &mut scope,
                    &ast,
                    "on_regen_tick",
                    (entity, hp as i64, mana as i64, stamina as i64),
                ) {
                    Ok(val) => {
                        if let Some(map) = val.clone().try_cast::<rhai::Map>() {
                            if let Some(v) = map.get("hp").and_then(|d| d.as_int().ok()) {
                                hp = v.clamp(0, i32::MAX as i64) as i32;
                            }
                            if let Some(v) = map.get("mana").and_then(|d| d.as_int().ok()) {
                                mana = v.clamp(0, i32::MAX as i64) as i32;
                            }
                            if let Some(v) = map.get("stamina").and_then(|d| d.as_int().ok()) {
                                stamina = v.clamp(0, i32::MAX as i64) as i32;
                            }
                        } else if let Some(arr) = val.try_cast::<rhai::Array>()
                            && arr.len() >= 3
                        {
                            if let Ok(v) = arr[0].as_int() {
                                hp = v.clamp(0, i32::MAX as i64) as i32;
                            }
                            if let Ok(v) = arr[1].as_int() {
                                mana = v.clamp(0, i32::MAX as i64) as i32;
                            }
                            if let Ok(v) = arr[2].as_int() {
                                stamina = v.clamp(0, i32::MAX as i64) as i32;
                            }
                        }
                    }
                    Err(e) => {
                        let err_str = e.to_string();
                        if !err_str.contains("Function not found") {
                            log_script_error("on_regen_tick", &script_path, &err_str);
                            notify_script_error(entity, &script_path, &err_str);
                        }
                    }
                }
            }
        }

        Ok((hp, mana, stamina))
    }

    fn execute_haggle_hook(
        &self,
        buyer: Entity,
        shopkeeper: Entity,
        base_price: u64,
        is_buying: bool,
        world: &mut World,
    ) -> Result<u64, String> {
        check_reentrancy_depth()?;
        let skill_scripts = collect_learned_skill_scripts(world, buyer);
        if skill_scripts.is_empty() {
            return Ok(base_price);
        }
        let _guard = push_script_context(buyer, Some(buyer), Some(shopkeeper), world);
        let mut price = base_price;

        for script_path in skill_scripts {
            if let Ok(ast) = self.get_ast(&script_path) {
                let mut scope = Scope::new();
                match self.engine.call_fn::<i64>(
                    &mut scope,
                    &ast,
                    "on_haggle",
                    (buyer, shopkeeper, price as i64, is_buying),
                ) {
                    Ok(adj) => {
                        price = adj.max(1) as u64;
                    }
                    Err(e) => {
                        let err_str = e.to_string();
                        if !err_str.contains("Function not found") {
                            log_script_error("on_haggle", &script_path, &err_str);
                            notify_script_error(buyer, &script_path, &err_str);
                        }
                    }
                }
            }
        }

        Ok(price)
    }

    fn execute_mob_ai(
        &self,
        script: &str,
        entity: Entity,
        world: &mut World,
    ) -> Result<Option<String>, String> {
        check_reentrancy_depth()?;
        let script_params = world
            .query_one::<&oxide_core::ScriptParams>(entity)
            .ok()
            .and_then(|mut q| q.get().map(|p| p.0.clone()));
        let _guard = push_script_context(entity, None, None, world);
        let ast = self.get_ast(script)?;
        let mut scope = Scope::new();
        scope.push("self", entity);

        if let Some(params) = script_params {
            for (k, v) in params {
                scope.push(k, v);
            }
        }

        match self
            .engine
            .call_fn::<rhai::Dynamic>(&mut scope, &ast, "on_ai_pulse", ())
        {
            Ok(val) if val.is_unit() => Ok(None),
            Ok(val) => {
                if let Ok(s) = val.clone().into_string() {
                    Ok((!s.is_empty()).then_some(s))
                } else if let Some(opt) = val.clone().try_cast::<Option<String>>() {
                    Ok(opt)
                } else if let Ok(b) = val.as_bool() {
                    Ok(b.then(|| "true".to_string()))
                } else {
                    let err_str = format!(
                        "Output type incorrect: {} (expecting () or String)",
                        val.type_name()
                    );
                    log_script_error("on_ai_pulse", script, &err_str);
                    Err(err_str)
                }
            }
            Err(e) if is_missing_entrypoint(&e, "on_ai_pulse") => Ok(None),
            Err(e) => {
                let err_str = e.to_string();
                log_script_error("on_ai_pulse", script, &err_str);
                Err(err_str)
            }
        }
    }

    fn execute_room_pulse(
        &self,
        script: &str,
        room: Entity,
        world: &mut World,
    ) -> Result<(), String> {
        check_reentrancy_depth()?;
        let script_params = world
            .query_one::<&oxide_core::ScriptParams>(room)
            .ok()
            .and_then(|mut q| q.get().map(|p| p.0.clone()));
        let _guard = push_script_context(room, None, None, world);
        let ast = self.get_ast(script)?;
        let mut scope = Scope::new();
        scope.push("self", room);
        scope.push("room", room);

        if let Some(params) = script_params {
            for (k, v) in params {
                scope.push(k, v);
            }
        }

        match self
            .engine
            .call_fn::<()>(&mut scope, &ast, "on_room_pulse", ())
        {
            Ok(()) => Ok(()),
            Err(e) if is_missing_entrypoint(&e, "on_room_pulse") => Ok(()),
            Err(e) => {
                let err_str = e.to_string();
                log_script_error("on_room_pulse", script, &err_str);
                Err(err_str)
            }
        }
    }

    fn execute_say_hook(
        &self,
        script_entity: Entity,
        speaker: Entity,
        message: &str,
        world: &mut World,
    ) -> Result<(), String> {
        check_reentrancy_depth()?;
        let scripts_to_run = collect_say_scripts(world, script_entity);
        let _guard = push_script_context(script_entity, Some(speaker), None, world);

        for (script_path, params) in scripts_to_run {
            let ast = self.get_ast(&script_path)?;
            let mut scope = Scope::new();
            scope.push("self", script_entity);
            scope.push("speaker", speaker);
            scope.push("message", message.to_string());

            for (k, v) in params {
                scope.push(k, v);
            }

            match self.engine.call_fn::<()>(&mut scope, &ast, "on_say", ()) {
                Ok(()) => {}
                Err(e) if is_missing_entrypoint(&e, "on_say") => {}
                Err(e) => {
                    let err_str = e.to_string();
                    log_script_error("on_say", &script_path, &err_str);
                    return Err(err_str);
                }
            }
        }

        Ok(())
    }

    fn execute_use_skill(
        &self,
        script: &str,
        actor: Entity,
        target: Option<Entity>,
        world: &mut World,
    ) -> Result<(), String> {
        check_reentrancy_depth()?;
        let _guard = push_script_context(actor, Some(actor), target, world);
        let ast = self.get_ast(script)?;
        let mut scope = Scope::new();
        scope.push("actor", actor);
        scope.push("target", target);

        self.engine
            .call_fn::<()>(&mut scope, &ast, "on_use", ())
            .map_err(|e| {
                let err_str = e.to_string();
                log_script_error("on_use", script, &err_str);
                err_str
            })
    }

    fn execute_quest_hook(
        &self,
        script: &str,
        player: Entity,
        quest_id: &str,
        world: &mut World,
    ) -> Result<(), String> {
        check_reentrancy_depth()?;
        let _guard = push_script_context(player, Some(player), None, world);
        let ast = self.get_ast(script)?;
        let mut scope = Scope::new();
        scope.push("player", player);
        scope.push("quest_id", quest_id.to_string());

        let mut rewards_map = rhai::Map::new();
        if let Some(templates) = oxide_core::templates::get_global_templates()
            && let Some(quest_def) = templates.quests.get(quest_id)
        {
            rewards_map.insert("xp".into(), (quest_def.rewards.xp as i64).into());
            rewards_map.insert("gold".into(), (quest_def.rewards.gold as i64).into());

            let mut items_arr = rhai::Array::new();
            for item in &quest_def.rewards.items {
                let mut item_map = rhai::Map::new();
                item_map.insert(
                    "item_template_id".into(),
                    item.item_template_id.clone().into(),
                );
                item_map.insert("count".into(), (item.count as i64).into());
                items_arr.push(item_map.into());
            }
            rewards_map.insert("items".into(), items_arr.into());

            let mut faction_arr = rhai::Array::new();
            for fac in &quest_def.rewards.faction {
                let mut fac_map = rhai::Map::new();
                fac_map.insert("faction_id".into(), fac.faction_id.clone().into());
                fac_map.insert("amount".into(), (fac.amount as i64).into());
                faction_arr.push(fac_map.into());
            }
            rewards_map.insert("faction".into(), faction_arr.into());
        }
        scope.push("rewards", rewards_map);

        self.engine
            .run_ast_with_scope(&mut scope, &ast)
            .map_err(|e| {
                let err_str = e.to_string();
                tracing::warn!(
                    hook = "quest_hook",
                    quest_id = %quest_id,
                    script = %script,
                    error = %err_str,
                    "Script execution failed"
                );
                err_str
            })
    }

    fn execute_script_skill(
        &self,
        script: &str,
        actor: Entity,
        args: &str,
        world: &mut World,
    ) -> Result<(), String> {
        check_reentrancy_depth()?;
        let _guard = push_script_context(actor, Some(actor), None, world);
        let ast = self.get_ast(script)?;
        let mut scope = Scope::new();
        scope.push("actor", actor);
        scope.push("args", args.to_string());

        for fn_name in ["on_use", "on_cast", "main"] {
            match self.engine.call_fn::<()>(&mut scope, &ast, fn_name, ()) {
                Ok(()) => return Ok(()),
                Err(e) if matches!(*e, rhai::EvalAltResult::ErrorFunctionNotFound(..)) => continue,
                Err(e) => {
                    let err_str = format!("Script error in {script} ({fn_name}): {e}");
                    log_script_error("script_skill", script, &err_str);
                    return Err(err_str);
                }
            }
        }

        self.engine
            .run_ast_with_scope(&mut scope, &ast)
            .map_err(|e| {
                let err_str = format!("Script error in {script}: {e}");
                log_script_error("script_skill", script, &err_str);
                err_str
            })
    }

    fn execute_entity_command(
        &self,
        entity: Entity,
        script: &str,
        actor: Entity,
        args: &str,
        world: &mut World,
    ) -> Result<(), String> {
        check_reentrancy_depth()?;
        let _guard = push_script_context(entity, Some(actor), None, world);
        let ast = self.get_ast(script)?;
        let mut scope = Scope::new();
        scope.push("self", entity);
        scope.push("actor", actor);
        scope.push("args", args.to_string());

        for fn_name in ["on_command", "main"] {
            match self.engine.call_fn::<()>(&mut scope, &ast, fn_name, ()) {
                Ok(()) => return Ok(()),
                Err(e) if matches!(*e, rhai::EvalAltResult::ErrorFunctionNotFound(..)) => continue,
                Err(e) => {
                    let err_str = format!("Script error in {script} ({fn_name}): {e}");
                    log_script_error("entity_command", script, &err_str);
                    return Err(err_str);
                }
            }
        }

        self.engine
            .run_ast_with_scope(&mut scope, &ast)
            .map_err(|e| {
                let err_str = format!("Script error in {script}: {e}");
                log_script_error("entity_command", script, &err_str);
                err_str
            })
    }

    fn evaluate_script_predicate(
        &self,
        script: &str,
        actor: Entity,
        target_entity: Option<Entity>,
        world: &mut World,
    ) -> Result<bool, String> {
        check_reentrancy_depth()?;
        let _guard = push_script_context(actor, Some(actor), target_entity, world);
        let mut scope = Scope::new();
        scope.push("actor", actor);
        scope.push("target", target_entity);

        if script.ends_with(".rhai") {
            let ast = self.get_ast(script)?;
            if let Ok(res) = self.engine.call_fn::<bool>(&mut scope, &ast, "can_use", ()) {
                Ok(res)
            } else {
                self.engine
                    .eval_ast_with_scope::<bool>(&mut scope, &ast)
                    .map_err(|e| {
                        let err_str = e.to_string();
                        log_script_error("predicate", script, &err_str);
                        err_str
                    })
            }
        } else {
            self.engine
                .eval_with_scope::<bool>(&mut scope, script)
                .map_err(|e| {
                    let err_str = e.to_string();
                    log_script_error("predicate", script, &err_str);
                    err_str
                })
        }
    }

    fn reload_script(&self, rel_path: &str) -> Result<(), String> {
        let full_path = self.resolve_script_path(rel_path)?;
        if !full_path.exists() {
            let mut cache = self.ast_cache.write().unwrap_or_else(|e| e.into_inner());
            cache.remove(rel_path);
            return Ok(());
        }

        let meta = std::fs::metadata(&full_path)
            .map_err(|e| format!("Failed to stat script {}: {}", rel_path, e))?;
        if meta.len() > crate::engine::MAX_SCRIPT_FILE_BYTES {
            return Err(format!(
                "Script {} exceeds max size of {} bytes",
                rel_path,
                crate::engine::MAX_SCRIPT_FILE_BYTES
            ));
        }

        let content = std::fs::read_to_string(&full_path)
            .map_err(|e| format!("Failed to read script {}: {}", rel_path, e))?;

        let processed = crate::engine::strip_tests(&content);
        let ast = self
            .engine
            .compile(&processed)
            .map_err(|e| format!("Compile error in {}: {}", rel_path, e))?;

        let mut cache = self.ast_cache.write().unwrap_or_else(|e| e.into_inner());
        cache.insert(rel_path.to_string(), ast);
        Ok(())
    }
}
