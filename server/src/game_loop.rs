use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use oxide_core::systems;
use oxide_core::templates::TemplateRegistry;
use oxide_core::{World, run_player_state_decay};

use tokio::sync::Mutex;
use tokio::time::interval;

use crate::dispatch::process_combat_pulse_results;
use crate::persistence::save_online_players;
use crate::registry::ConnectionRegistry;

/// Spawn a background task that runs game systems on fixed intervals.
pub fn spawn_game_loop(
    world: Arc<Mutex<World>>,
    db: Option<Arc<Mutex<oxide_data::Database>>>,
    registry: Arc<Mutex<ConnectionRegistry>>,
    mut shutdown: tokio::sync::watch::Receiver<bool>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let startup_rules = oxide_core::game_rules();
        let combat_pulse_secs = startup_rules.combat.pulse_secs.max(0.25);
        let mut combat_tick = interval(Duration::from_secs_f32(combat_pulse_secs));

        // Big tick: regen + prompt broadcast (Merc-style, randomized range from rules)
        let tick_min = startup_rules.regen.tick_min_secs.max(1);
        let tick_max = startup_rules.regen.tick_max_secs.max(tick_min);
        let initial_secs = fastrand::u64(tick_min..=tick_max);
        let mut next_big_tick = tokio::time::Instant::now() + Duration::from_secs(initial_secs);
        let mut last_tick_time = Instant::now();

        let mut maintenance_tick = interval(Duration::from_secs(5));
        let mut set_bonus_tick = interval(Duration::from_secs(10));
        let mut player_state_tick = interval(Duration::from_millis(250));
        let mut last_player_state_tick = Instant::now();
        let mut skill_decay_tick = interval(Duration::from_secs(1));
        let mut last_backup = Instant::now();
        let mut last_log_prune = Instant::now();
        let real_mins = crate::config::get().time.real_minutes_per_game_hour.max(1);
        let mut time_tick = interval(Duration::from_secs(real_mins));
        let mut weather_tick = interval(Duration::from_secs(
            startup_rules.world.weather_tick_secs.max(10),
        ));
        let mut room_pulse_tick = interval(Duration::from_secs(2));
        room_pulse_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut room_pulse_tracker = oxide_core::RoomPulseTracker::new();
        let mut area_reset_tracker = oxide_core::AreaResetTracker::new();

        loop {
            tokio::select! {
                biased;
                _ = shutdown.changed() => {
                    tracing::info!("Game loop preparing for shutdown");
                    break;
                }
                _ = weather_tick.tick() => {
                    let mut w = world.lock().await;
                    let reg = registry.lock().await;

                    let current_season = {
                        let mut q = w.query::<&oxide_core::GameTime>();
                        q.into_iter().next().map(|gt| gt.season).unwrap_or(oxide_core::Season::Spring)
                    };

                    if let Some(templates) = crate::get_templates() {
                        apply_weather_tick(&mut w, &reg, &templates, current_season);
                    }
                }
                _ = time_tick.tick() => {
                    let w = world.lock().await;
                    let time_config = crate::config::get().time.clone();
                    let events = {
                        let mut q = w.query::<&mut oxide_core::GameTime>();
                        if let Some(gt) = q.into_iter().next() {
                            oxide_core::advance_time(gt, 1, &time_config)
                        } else {
                            Vec::new()
                        }
                    };

                    let mut broadcasts = Vec::new();
                    for event in events {
                        match event {
                            oxide_core::TimeEvent::PeriodChanged { old_period, new_period } => {
                                tracing::debug!("Time period changed from {} to {}", old_period.name(), new_period.name());
                                broadcasts.push(time_period_flavor(new_period));
                            }
                            oxide_core::TimeEvent::SeasonChanged { old_season, new_season } => {
                                tracing::debug!("Season changed from {} to {}", old_season.name(), new_season.name());
                                broadcasts.push(format!("The seasons turn — {} has arrived.\r\n", new_season.name()));
                            }
                            _ => {}
                        }
                    }

                    if !broadcasts.is_empty() {
                        let reg = registry.lock().await;
                        let templates = crate::get_templates();
                        let combined = broadcasts.concat();
                        let bytes = combined.into_bytes();
                        for player in reg.connected_entities() {
                            if oxide_core::is_void_isolated(&w, player) {
                                continue;
                            }
                            if !is_player_outdoors(&w, player, templates.as_deref()) {
                                continue;
                            }
                            if let Some(tx) = reg.sender(player) {
                                let _ = tx.send(bytes.clone());
                            }
                        }
                    }
                }
                _ = combat_tick.tick() => {
                    let mut w = world.lock().await;
                    let mut reg = registry.lock().await;
                    let outcomes = systems::combat::run_combat_pulse(&mut w);

                    process_combat_pulse_results(&mut w, &mut reg, &db, outcomes);

                    systems::ai::run_ai_pulse(&mut w);
                    systems::stance::run_stance_pulse(&mut w);
                    oxide_core::run_formation_effects(&mut w);
                    crate::flush_pending_messages(&w, &reg);
                    drop(reg);
                    drop(w);
                }
                _ = tokio::time::sleep_until(next_big_tick) => {
                    let now = Instant::now();
                    let tick_duration = now - last_tick_time;
                    last_tick_time = now;

                    let mut w = world.lock().await;
                    let reg = registry.lock().await;

                    let dead_entities = systems::regen::run_regen_pulse(&mut w, tick_duration);
                    for (player, room_entity) in dead_entities {
                        let is_player = w
                            .query_one::<&oxide_core::Player>(player)
                            .is_ok_and(|mut q| q.get().is_some());
                        if is_player {
                            if let Some(tx) = reg.sender(player) {
                                let _ = tx.send(
                                    b"You bleed to death...\r\nAlas, you are dead! You are a ghost now...\r\n".to_vec()
                                );
                            }

                            let name = w
                                .query_one::<&oxide_core::Name>(player)
                                .ok()
                                .and_then(|mut q| q.get().map(|n| n.as_str().to_string()))
                                .unwrap_or_else(|| "Someone".to_string());
                            let room_msg = format!("{} bleeds to death.\r\n{} is dead! R.I.P.\r\n", name, name);
                            let someone_msg = "Someone bleeds to death.\r\nR.I.P.\r\n";
                            reg.broadcast_to_room_perceived(&w, room_entity, player, false, &room_msg, Some(someone_msg));
                        }
                    }
                    crate::prompt::broadcast_prompts(&w, &reg);

                    drop(reg);
                    let rebinds = oxide_core::systems::combat::drain_switched_death_rebinds();
                    if !rebinds.is_empty() {
                        let mut reg = registry.lock().await;
                        for (dead_mob, orig) in rebinds {
                            if let Some(tx) = reg.sender(dead_mob) {
                                let _ = tx.send(
                                    b"The creature you were possessing has been slain! You snap back to your own body.\r\n"
                                        .to_vec(),
                                );
                            }
                            reg.transfer_entity(dead_mob, orig);
                            reg.record_rebind(dead_mob, orig);
                        }
                    }
                    drop(w);

                    let r = oxide_core::game_rules();
                    let min_s = r.regen.tick_min_secs.max(1);
                    let max_s = r.regen.tick_max_secs.max(min_s);
                    next_big_tick =
                        tokio::time::Instant::now() + Duration::from_secs(fastrand::u64(min_s..=max_s));
                }
                _ = maintenance_tick.tick() => {
                    {
                        let mut w = world.lock().await;
                        let decayed = systems::corpse::run_corpse_pulse(&mut w);
                        if !decayed.is_empty() {
                            let reg = registry.lock().await;
                            for event in decayed {
                                let mut msg = format!("{} decays into dust.\r\n", event.corpse_name);
                                if event.spilled_items {
                                    msg.push_str("Its contents spill onto the ground.\r\n");
                                }
                                reg.broadcast_to_room(&w, event.room, &msg, None);
                            }
                        }
                        oxide_core::run_skill_gate_pulse(&mut w);
                        oxide_core::run_group_cleanup(&mut w, Instant::now());

                        // Linkdead combat persistence expiration (from rules.world)
                        let ld_rules = oxide_core::game_rules();
                        let linkdead_post_combat_grace_secs =
                            ld_rules.world.linkdead_post_combat_grace_secs;
                        let linkdead_hard_cap_secs = ld_rules.world.linkdead_hard_cap_secs;
                        let now_ld = Instant::now();
                        let mut expired_linkdead = Vec::new();
                        let ld_entries: Vec<(oxide_core::Entity, oxide_core::Linkdead)> = w
                            .query::<(oxide_core::Entity, &oxide_core::Linkdead)>()
                            .iter()
                            .map(|(ent, ld)| (ent, ld.clone()))
                            .collect();
                        for (ent, mut ld) in ld_entries {
                            let is_dead = w
                                .query_one::<&oxide_core::PlayerState>(ent)
                                .ok()
                                .and_then(|mut q| {
                                    q.get().map(|s| {
                                        matches!(
                                            s,
                                            oxide_core::PlayerState::Dead
                                                | oxide_core::PlayerState::Resting(
                                                    oxide_core::RestState::Dead
                                                )
                                        )
                                    })
                                })
                                .unwrap_or(false);
                            let in_combat = !is_dead
                                && w.query_one::<&oxide_core::CombatState>(ent)
                                    .ok()
                                    .and_then(|mut q| q.get().map(|cs| cs.is_in_combat()))
                                    .unwrap_or(false);
                            if in_combat {
                                if ld.combat_ended_at.is_some() {
                                    ld.combat_ended_at = None;
                                    let _ = w.insert(ent, (ld.clone(),));
                                }
                            } else if ld.combat_ended_at.is_none() {
                                ld.combat_ended_at = Some(now_ld);
                                let _ = w.insert(ent, (ld.clone(),));
                            }
                            let hard_expired = now_ld.duration_since(ld.disconnected_at)
                                >= Duration::from_secs(linkdead_hard_cap_secs);
                            let grace_expired = ld.combat_ended_at.is_some_and(|t| {
                                now_ld.duration_since(t)
                                    >= Duration::from_secs(linkdead_post_combat_grace_secs)
                            });
                            if hard_expired || grace_expired {
                                expired_linkdead.push(ent);
                            }
                        }
                        if !expired_linkdead.is_empty() {
                            let mut reg = registry.lock().await;
                            for ent in expired_linkdead {
                                crate::server::despawn_saved_player_entity(
                                    &mut w,
                                    &mut reg,
                                    db.as_deref(),
                                    ent,
                                    "linkdead-expired",
                                    " fades from the realm.",
                                )
                                .await;
                            }
                        }
                        if let Some(templates) = crate::get_templates() {
                            oxide_core::restock_shops(&mut w, &templates);
                            oxide_core::run_area_reset_pulse(
                                &mut w,
                                &templates,
                                &mut area_reset_tracker,
                                Instant::now(),
                            );
                        }
                        if !crate::shutdown::is_world_wipe_shutdown()
                            && let Some(ref db) = db
                            && let Ok(db_guard) = db.try_lock()
                        {
                            save_online_players(&mut w, &db_guard, false);
                        }
                    }

                    if last_log_prune.elapsed() >= Duration::from_secs(3600)
                        && !crate::shutdown::is_world_wipe_shutdown()
                    {
                        last_log_prune = Instant::now();
                        let retention = crate::config::get().logging.retention_days;
                        if let Some(log_dir) = crate::config::log_dir() {
                            tokio::spawn(async move {
                                let _ = tokio::task::spawn_blocking(move || {
                                    crate::config::prune_old_logs(retention, log_dir);
                                })
                                .await;
                            });
                        }
                    }

                    if last_backup.elapsed() >= Duration::from_secs(3600)
                        && !crate::shutdown::is_world_wipe_shutdown()
                    {
                        last_backup = Instant::now();
                        if let Some(ref db_mutex) = db {
                            let db_clone = db_mutex.clone();
                            tokio::spawn(async move {
                                let backup_dir = crate::config::backup_dir();
                                let db_path = {
                                    let db_guard = db_clone.lock().await;
                                    db_guard.path().map(std::path::Path::to_path_buf)
                                };
                                match tokio::task::spawn_blocking(move || {
                                    if let Some(path) = db_path {
                                        oxide_data::Database::run_backup_from_path(
                                            &path,
                                            &backup_dir,
                                        )
                                    } else {
                                        let db_guard = db_clone.blocking_lock();
                                        db_guard.run_backup(&backup_dir)
                                    }
                                })
                                .await
                                {
                                    Ok(Ok(())) => {
                                        tracing::info!("Database backup completed successfully.");
                                    }
                                    Ok(Err(e)) => {
                                        tracing::error!("Backup failed: {e}");
                                    }
                                    Err(e) => {
                                        tracing::error!("Backup thread panicked: {e}");
                                    }
                                }
                            });
                        }
                    }
                }
                _ = room_pulse_tick.tick() => {
                    let mut w = world.lock().await;
                    let reg = registry.lock().await;
                    systems::room_pulse::run_room_pulse(&mut w, &mut room_pulse_tracker, Instant::now());
                    crate::flush_pending_messages(&w, &reg);
                    drop(reg);
                    drop(w);
                }
                _ = set_bonus_tick.tick() => {
                    let mut w = world.lock().await;
                    if let Some(templates) = crate::get_templates() {
                        systems::set_bonus::reconcile_all_set_bonuses(&mut w, &templates.sets);
                    }
                    drop(w);
                }
                _ = player_state_tick.tick() => {
                    let now = Instant::now();
                    let elapsed = now - last_player_state_tick;
                    last_player_state_tick = now;
                    // Skip the immediate t=0 interval fire on startup before recording drift.
                    if elapsed >= Duration::from_millis(50) {
                        let drift_ms = (elapsed.as_secs_f64() * 1000.0 - 250.0).abs();
                        crate::record_pulse_drift_ms(drift_ms);
                    }

                    let mut w = world.lock().await;
                    let reg = registry.lock().await;

                    let transitions = run_player_state_decay(&mut w, elapsed);
                    for (entity, old_state, new_state) in transitions {
                        let name = w
                            .query_one::<&oxide_core::Name>(entity)
                            .ok()
                            .and_then(|mut q| q.get().map(|n| n.as_str().to_string()));

                        let room = w
                            .query_one::<&oxide_core::Position>(entity)
                            .ok()
                            .and_then(|mut q| q.get().map(|p| p.room));

                        match (old_state, new_state) {
                            (oxide_core::PlayerState::Stunned { .. }, oxide_core::PlayerState::Resting(oxide_core::RestState::Standing)) => {
                                if let Some(tx) = reg.sender(entity) {
                                    let _ = tx.send(b"You recover from your stun and stand up.\r\n".to_vec());
                                    if let (Some(name), Some(room)) = (&name, room) {
                                        let msg = format!("{} recovers from their stun and stands up.\r\n", name);
                                        reg.broadcast_to_room(&w, room, &msg, Some(entity));
                                    }
                                    crate::prompt::send_player_prompt(&w, entity, &reg);
                                }
                            }
                            (oxide_core::PlayerState::Casting { .. }, oxide_core::PlayerState::Resting(oxide_core::RestState::Standing)) => {
                                let pending = w.remove_one::<oxide_core::PendingCast>(entity).ok();
                                let mut cast_output = Vec::new();
                                let mut other_level_msgs: Vec<(oxide_core::Entity, Vec<String>)> = Vec::new();
                                if let Some(pending) = pending {
                                    if pending.is_dynamic_spell {
                                        if let Some(bridge) = oxide_core::get_scripting_bridge() {
                                            let _ = bridge.execute_script_skill(
                                                &pending.skill_id,
                                                entity,
                                                &pending.args,
                                                &mut w,
                                            );
                                        }
                                    } else if let Some(templates) = crate::get_templates()
                                        && let Some(skill_def) = templates.skills.get(&pending.skill_id) {
                                            match oxide_core::can_use_skill(&w, entity, skill_def, pending.target) {
                                                Ok(()) => {
                                                    let is_offensive = oxide_core::is_skill_offensive(skill_def);
                                                    let mut block_reason: Option<&str> = None;
                                                    if is_offensive {
                                                        let is_imm_plus = oxide_core::effective_access_level(&w, entity)
                                                            >= oxide_core::AccessLevel::Immortal;
                                                        if !is_imm_plus
                                                            && let Some(r) = room
                                                                && w.query_one::<&oxide_core::RoomFlags>(r)
                                                                    .ok()
                                                                    .and_then(|mut q| q.get().map(|f| f.is_safe()))
                                                                    .unwrap_or(false)
                                                                {
                                                                    block_reason = Some("Violence is not permitted here.");
                                                                }
                                                        if block_reason.is_none()
                                                            && let Some(t) = pending.target {
                                                                let caster_is_player = w
                                                                    .query_one::<&oxide_core::Player>(entity)
                                                                    .is_ok_and(|mut q| q.get().is_some())
                                                                    || w.query_one::<&oxide_core::Switched>(entity)
                                                                        .is_ok_and(|mut q| q.get().is_some());
                                                                if w.query_one::<&oxide_core::Switched>(entity)
                                                                    .ok()
                                                                    .and_then(|mut q| q.get().map(|s| s.original_entity))
                                                                    == Some(t)
                                                                {
                                                                    block_reason = Some("You cannot attack your own body.");
                                                                } else if caster_is_player
                                                                    && !is_imm_plus
                                                                    && !oxide_core::game_rules().combat.pvp_enabled
                                                                    && w.query_one::<&oxide_core::Player>(t)
                                                                        .is_ok_and(|mut q| q.get().is_some())
                                                                {
                                                                    block_reason = Some("You cannot attack other players yet.");
                                                                }
                                                            }
                                                    }
                                                    if let Some(reason) = block_reason {
                                                        cast_output.push(reason.to_string());
                                                    } else {
                                                    let _ = oxide_core::deduct_resource_cost(&mut w, entity, &skill_def.cost);
                                                    cast_output.push(format!("You cast {}!", skill_def.name));
                                                    if let (Some(name), Some(room)) = (&name, room) {
                                                        let msg = format!("{} casts {}!\r\n", name, skill_def.name);
                                                        let someone_msg = format!("Someone casts {}!\r\n", skill_def.name);
                                                        reg.broadcast_to_room_perceived(&w, room, entity, false, &msg, Some(someone_msg.as_str()));
                                                    }
                                                    let resolved = oxide_core::resolve_skill_targets(&w, entity, skill_def, pending.target);
                                                    let is_aoe = matches!(
                                                        skill_def.targeting,
                                                        oxide_core::Targeting::Room | oxide_core::Targeting::Area { .. }
                                                    );
                                                    if skill_def.effect.is_some() {
                                                        for &target_ent in &resolved {
                                                            let eff_target = if matches!(skill_def.targeting, oxide_core::Targeting::SelfTarget) {
                                                                pending.target
                                                            } else {
                                                                Some(target_ent)
                                                            };
                                                            cast_output.extend(oxide_core::apply_skill_def_effect(
                                                                &mut w,
                                                                entity,
                                                                eff_target,
                                                                skill_def,
                                                                &templates,
                                                            ));
                                                        }
                                                        let is_player_attacker = w
                                                            .query_one::<&oxide_core::Player>(entity)
                                                            .is_ok_and(|mut q| q.get().is_some());
                                                        if is_player_attacker {
                                                            for recipient in oxide_core::eligible_group_members_in_room(&w, entity) {
                                                                if w.query_one::<&oxide_core::Player>(recipient)
                                                                    .is_ok_and(|mut q| q.get().is_some())
                                                                {
                                                                    let lvl_msgs = crate::award_xp(&mut w, recipient);
                                                                    if recipient == entity {
                                                                        cast_output.extend(lvl_msgs);
                                                                    } else if !lvl_msgs.is_empty() {
                                                                        other_level_msgs.push((recipient, lvl_msgs));
                                                                    }
                                                                }
                                                            }
                                                        }
                                                    }
                                                    // Invoke AoE scripts once (they iterate targets themselves)
                                                    // and apply fallback cooldown only AFTER the script runs.
                                                    if let Some(ref script) = skill_def.script
                                                        && !script.is_empty()
                                                            && let Some(bridge) = oxide_core::get_scripting_bridge() {
                                                                if is_aoe {
                                                                    let _ = bridge.execute_use_skill(script, entity, pending.target, &mut w);
                                                                } else {
                                                                    for &target_ent in &resolved {
                                                                        let eff_target = if matches!(skill_def.targeting, oxide_core::Targeting::SelfTarget) {
                                                                            pending.target
                                                                        } else {
                                                                            Some(target_ent)
                                                                        };
                                                                        let _ = bridge.execute_use_skill(script, entity, eff_target, &mut w);
                                                                    }
                                                                }
                                                            }
                                                    if skill_def.cooldown_secs > 0 {
                                                        let mut cd_comp = w
                                                            .query_one::<&oxide_core::SkillCooldowns>(entity)
                                                            .ok()
                                                            .and_then(|mut q| q.get().cloned())
                                                            .unwrap_or_default();
                                                        if cd_comp.cooldowns.get(&skill_def.id).copied().unwrap_or(0) == 0 {
                                                            cd_comp.cooldowns.insert(skill_def.id.clone(), skill_def.cooldown_secs);
                                                            let _ = w.insert(entity, (cd_comp, oxide_core::Dirty));
                                                        }
                                                    }
                                                    if let Some(new_rank) = oxide_core::try_improve_skill_on_use(&mut w, entity, skill_def, true) {
                                                        cast_output.push(format!(
                                                            "You have become better at {}! ({}%)",
                                                            skill_def.name, new_rank
                                                        ));
                                                    }
                                                    }
                                                }
                                                Err(err) => {
                                                    cast_output.push(err);
                                                }
                                            }
                                        }
                                } else {
                                    cast_output.push("You finish casting your spell.".to_string());
                                    if let (Some(name), Some(room)) = (&name, room) {
                                        let msg = format!("{} finishes casting their spell.\r\n", name);
                                        reg.broadcast_to_room(&w, room, &msg, Some(entity));
                                    }
                                }
                                for (recipient, lvl_msgs) in other_level_msgs {
                                    if let Some(tx) = reg.sender(recipient) {
                                        for line in lvl_msgs {
                                            let _ = tx.send(format!("{line}\r\n").into_bytes());
                                        }
                                        crate::prompt::send_player_prompt(&w, recipient, &reg);
                                    }
                                }
                                if let Some(tx) = reg.sender(entity) {
                                    for line in cast_output {
                                        let _ = tx.send(format!("{line}\r\n").into_bytes());
                                    }
                                    crate::prompt::send_player_prompt(&w, entity, &reg);
                                }
                            }
                            _ => {}
                        }
                    }
                    crate::flush_pending_messages(&w, &reg);
                }
                _ = skill_decay_tick.tick() => {
                    let mut w = world.lock().await;
                    let reg = registry.lock().await;

                    oxide_core::run_cooldown_decay(&mut w, 1);

                    let expired = oxide_core::run_temporary_effect_decay(&mut w, 1);
                    for (entity, source, stat) in expired {
                        if let Some(tx) = reg.sender(entity) {
                            let _ = tx.send(format!("Your {} buff/debuff from {} has worn off.\r\n", stat, source).into_bytes());
                        }
                        crate::prompt::send_player_prompt(&w, entity, &reg);
                    }
                    crate::flush_pending_messages(&w, &reg);
                }

            }
        }
    })
}

fn time_period_flavor(period: systems::time::TimePeriod) -> String {
    match period {
        systems::time::TimePeriod::Midnight => {
            "The dark of midnight settles over the land.\r\n".to_string()
        }
        systems::time::TimePeriod::Dawn => {
            "The first pale light of dawn breaks across the horizon.\r\n".to_string()
        }
        systems::time::TimePeriod::Morning => {
            "The morning sun climbs into the sky.\r\n".to_string()
        }
        systems::time::TimePeriod::Noon => {
            "The sun reaches its zenith directly overhead.\r\n".to_string()
        }
        systems::time::TimePeriod::Afternoon => {
            "The afternoon sun begins its slow descent westward.\r\n".to_string()
        }
        systems::time::TimePeriod::Dusk => {
            "Twilight gathers as the sun dips toward the horizon.\r\n".to_string()
        }
        systems::time::TimePeriod::Evening => {
            "Evening settles in as stars begin to appear above.\r\n".to_string()
        }
        systems::time::TimePeriod::Night => "Night blankets the world in shadow.\r\n".to_string(),
    }
}

fn is_player_outdoors(
    world: &World,
    entity: oxide_core::Entity,
    templates: Option<&TemplateRegistry>,
) -> bool {
    let Some(room) = oxide_core::get_pos_room(world, entity) else {
        return false;
    };
    let Some(reg) = templates else {
        return true;
    };
    let rk = world
        .query_one::<&oxide_core::RoomKey>(room)
        .ok()
        .and_then(|mut q| q.get().map(|k| k.0.clone()));
    let Some(room_key) = rk else {
        return true;
    };
    let mut parts = room_key.split(':');
    let area_id = parts.next().unwrap_or("");
    let room_id = parts.next().unwrap_or("");
    let area_tmpl = reg.areas.get(area_id);
    let room_tmpl = area_tmpl.and_then(|a| a.rooms.get(room_id));
    !(area_tmpl.is_some_and(|a| a.no_weather) || room_tmpl.is_some_and(|r| r.no_weather))
}

/// Roll per-area weather once per area and apply it across rooms, respecting `no_weather`,
/// `exclude_weather`, and room-specific `additional_weather` overrides/augmentations.
pub fn apply_weather_tick(
    world: &mut World,
    registry: &ConnectionRegistry,
    templates: &TemplateRegistry,
    current_season: oxide_core::Season,
) {
    let Some(ref weather_config) = templates.weather else {
        return;
    };

    let room_keys: Vec<(oxide_core::Entity, String)> = world
        .query::<(oxide_core::Entity, &oxide_core::RoomKey)>()
        .iter()
        .map(|(e, rk)| (e, rk.0.clone()))
        .collect();

    let empty_map: HashMap<String, u32> = HashMap::new();
    let mut area_rolls: HashMap<String, (String, Option<String>)> = HashMap::new();

    for (room_ent, room_key_str) in room_keys {
        let mut parts = room_key_str.split(':');
        let area_id = parts.next().unwrap_or("");
        let room_id = parts.next().unwrap_or("");

        let area_tmpl = templates.areas.get(area_id);
        let room_tmpl = area_tmpl.and_then(|a| a.rooms.get(room_id));

        let (room_no_weather, room_exclude, room_add) = if let Some(rt) = room_tmpl {
            (
                rt.no_weather,
                rt.exclude_weather.as_slice(),
                &rt.additional_weather,
            )
        } else {
            (false, [].as_slice(), &empty_map)
        };

        let (area_no_weather, area_zone, area_matrix) = if let Some(at) = area_tmpl {
            (
                at.no_weather,
                at.weather_zone.as_deref(),
                if at.weather_matrix.is_empty() {
                    None
                } else {
                    Some(&at.weather_matrix)
                },
            )
        } else {
            (false, None, None)
        };

        let (rolled_base, rolled_mod) = if area_no_weather || room_no_weather {
            ("clear".to_string(), None)
        } else {
            let (area_base, area_mod) = area_rolls
                .entry(area_id.to_string())
                .or_insert_with(|| {
                    let area_params = oxide_core::ResolutionParams {
                        season: current_season,
                        area_no_weather: false,
                        area_weather_zone: area_zone,
                        area_weather_matrix: area_matrix,
                        room_no_weather: false,
                        room_exclude_weather: &[],
                        room_additional_weather: &empty_map,
                    };
                    let base_weights = oxide_core::resolve_weather_weights(
                        &area_params,
                        weather_config,
                        oxide_core::templates::weather::ConditionType::Base,
                    );
                    let mod_weights = oxide_core::resolve_weather_weights(
                        &area_params,
                        weather_config,
                        oxide_core::templates::weather::ConditionType::Modifier,
                    );
                    (
                        oxide_core::roll_weather(&base_weights),
                        oxide_core::roll_modifier(&mod_weights),
                    )
                })
                .clone();

            if !room_add.is_empty() {
                // Room defines specific weather conditions: roll room-resolved weights to augment/override area weather.
                let room_params = oxide_core::ResolutionParams {
                    season: current_season,
                    area_no_weather: false,
                    area_weather_zone: area_zone,
                    area_weather_matrix: area_matrix,
                    room_no_weather: false,
                    room_exclude_weather: room_exclude,
                    room_additional_weather: room_add,
                };
                let room_base_weights = oxide_core::resolve_weather_weights(
                    &room_params,
                    weather_config,
                    oxide_core::templates::weather::ConditionType::Base,
                );
                let room_mod_weights = oxide_core::resolve_weather_weights(
                    &room_params,
                    weather_config,
                    oxide_core::templates::weather::ConditionType::Modifier,
                );
                let base = if room_base_weights.is_empty() {
                    if room_exclude
                        .iter()
                        .any(|ex| ex.eq_ignore_ascii_case(&area_base))
                    {
                        "clear".to_string()
                    } else {
                        area_base
                    }
                } else {
                    oxide_core::roll_weather(&room_base_weights)
                };
                let modifier = if room_mod_weights.is_empty() {
                    area_mod.filter(|m| !room_exclude.iter().any(|ex| ex.eq_ignore_ascii_case(m)))
                } else {
                    oxide_core::roll_modifier(&room_mod_weights)
                };
                (base, modifier)
            } else {
                let base = if room_exclude
                    .iter()
                    .any(|ex| ex.eq_ignore_ascii_case(&area_base))
                {
                    let fallback_params = oxide_core::ResolutionParams {
                        season: current_season,
                        area_no_weather: false,
                        area_weather_zone: area_zone,
                        area_weather_matrix: area_matrix,
                        room_no_weather: false,
                        room_exclude_weather: room_exclude,
                        room_additional_weather: &empty_map,
                    };
                    let bw = oxide_core::resolve_weather_weights(
                        &fallback_params,
                        weather_config,
                        oxide_core::templates::weather::ConditionType::Base,
                    );
                    oxide_core::roll_weather(&bw)
                } else {
                    area_base
                };
                let modifier =
                    area_mod.filter(|m| !room_exclude.iter().any(|ex| ex.eq_ignore_ascii_case(m)));
                (base, modifier)
            }
        };

        let old_state = world
            .query_one::<&oxide_core::WeatherState>(room_ent)
            .ok()
            .and_then(|mut q| q.get().cloned())
            .unwrap_or_default();

        let mut new_state =
            oxide_core::WeatherState::new(Some(rolled_base.clone()), rolled_mod.clone());
        new_state.effects = oxide_core::get_effective_weather_effects(&new_state, weather_config);

        if old_state != new_state {
            let _ = world.insert(room_ent, (new_state.clone(),));

            if let Some(def) = weather_config.conditions.get(&rolled_base)
                && def.severity == oxide_core::templates::weather::WeatherSeverity::Severe
            {
                let broadcast_msg = format!("\r\n[Weather] {}\r\n", def.description);
                registry.broadcast_to_room(world, room_ent, &broadcast_msg, None);
            }
            if let Some(ref mod_id) = rolled_mod
                && mod_id != &rolled_base
                && let Some(def) = weather_config.conditions.get(mod_id)
                && def.severity == oxide_core::templates::weather::WeatherSeverity::Severe
            {
                let broadcast_msg = format!("\r\n[Weather] {}\r\n", def.description);
                registry.broadcast_to_room(world, room_ent, &broadcast_msg, None);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_phase6_apply_weather_tick_per_area_and_room_overrides() {
        let mut templates = TemplateRegistry::new();
        let weather_cfg: oxide_core::templates::weather::WeatherConfig = toml::from_str(
            r#"
[conditions.rain]
name = "Rain"
description = "Rain pours down."
severity = "minor"
condition_type = "base"

[conditions.storm]
name = "Storm"
description = "A violent storm rages!"
severity = "severe"
condition_type = "base"

[conditions.thunder]
name = "Thunder"
description = "Lightning cracks overhead!"
severity = "severe"
condition_type = "modifier"

[zones.temperate.spring]
rain = 100
"#,
        )
        .unwrap();
        templates.weather = Some(weather_cfg);

        let area: oxide_core::templates::AreaTemplate = toml::from_str(
            r#"
id = "valley"
name = "Valley"
description = "A valley"
weather_zone = "temperate"

[rooms.east]
name = "East Field"
description = "Open field"

[rooms.west]
name = "West Field"
description = "Open field"

[rooms.cave]
name = "Cave"
description = "Sheltered cave"
no_weather = true

[rooms.peak]
name = "Stormy Peak"
description = "Always stormy"
exclude_weather = ["rain"]
[rooms.peak.additional_weather]
storm = 100
thunder = 100
"#,
        )
        .unwrap();
        templates.areas.insert("valley".to_string(), area);

        let mut world = World::new();
        let east = world.spawn((
            oxide_core::RoomKey("valley:east".into()),
            oxide_core::WeatherState::default(),
        ));
        let west = world.spawn((
            oxide_core::RoomKey("valley:west".into()),
            oxide_core::WeatherState::default(),
        ));
        let cave = world.spawn((
            oxide_core::RoomKey("valley:cave".into()),
            oxide_core::WeatherState::new(Some("rain"), None::<String>),
        ));
        let peak = world.spawn((
            oxide_core::RoomKey("valley:peak".into()),
            oxide_core::WeatherState::default(),
        ));

        let watcher = world.spawn((oxide_core::Position::new(peak), oxide_core::Player::new(1)));
        let mut reg = ConnectionRegistry::new();
        let (tx, mut rx) = crate::ClientSender::channel();
        reg.register(watcher, tx);

        apply_weather_tick(&mut world, &reg, &templates, oxide_core::Season::Spring);

        let w_east = world
            .query_one::<&oxide_core::WeatherState>(east)
            .unwrap()
            .get()
            .unwrap()
            .clone();
        let w_west = world
            .query_one::<&oxide_core::WeatherState>(west)
            .unwrap()
            .get()
            .unwrap()
            .clone();
        assert_eq!(w_east.base.as_deref(), Some("rain"));
        assert_eq!(w_west.base.as_deref(), Some("rain"));

        let w_cave = world
            .query_one::<&oxide_core::WeatherState>(cave)
            .unwrap()
            .get()
            .unwrap()
            .clone();
        assert_eq!(w_cave.base.as_deref(), Some("clear"));
        assert_eq!(w_cave.modifier, None);

        let w_peak = world
            .query_one::<&oxide_core::WeatherState>(peak)
            .unwrap()
            .get()
            .unwrap()
            .clone();
        assert_eq!(w_peak.base.as_deref(), Some("storm"));
        assert_eq!(w_peak.modifier.as_deref(), Some("thunder"));

        let mut peak_msgs = String::new();
        while let Ok(b) = rx.try_recv() {
            peak_msgs.push_str(&String::from_utf8_lossy(&b));
        }
        assert!(peak_msgs.contains("A violent storm rages!"));
        assert!(peak_msgs.contains("Lightning cracks overhead!"));
    }
}
