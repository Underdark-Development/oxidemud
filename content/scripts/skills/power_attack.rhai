// content/scripts/skills/power_attack.rhai
// Power Attack skill script for warriors.
// A heavy strike that trades accuracy for raw damage.

fn on_use() {
    let rank = get_skill_rank(actor, "power_attack");
    if rank == 0 {
        send("You have not trained in the art of power attacking.");
        return;
    }

    if is_on_cooldown(actor, "power_attack") {
        send("You need a moment to recover your balance before power attacking again.");
        return;
    }

    if target == () || target == actor {
        // Toggle power attack stance if no external target
        if has_script_effect(actor, "power_stance") {
            remove_script_effect(actor, "power_stance");
            send("You relax your grip, returning to a balanced fighting stance.");
            echo(actor.name() + " eases their aggressive posture.");
        } else {
            let params = #{
                "expire_conditions": ["exit_combat", "change_stance"]
            };
            apply_script_effect_full(
                actor,
                "power_stance",
                "Power Attack Stance",
                "Power Attack",
                3600,
                "Trading accuracy (-2 hit) for extra physical damage",
                "",
                "",
                "",
                "",
                "You drop your aggressive power stance.",
                params
            );
            send("You tighten your grip and put all your weight behind your swings!");
            echo(actor.name() + " adopts an aggressive, heavy-handed stance.");
        }
        return;
    }

    // Direct power strike against target
    set_cooldown(actor, "power_attack", 3);

    let base_dmg = rand(8, 16) + (rank / 10);
    let target_name = target.name();

    send("You wind up and deliver a crushing blow to " + target_name + "!");
    target.send(actor.name() + " slams into you with devastating force!");
    echo_except(actor.name() + " delivers a heavy power attack to " + target_name + "!", [actor, target]);

    let dealt = damage(target, base_dmg, "bludgeon");
    send("Your heavy strike hits " + target_name + " for " + dealt + " damage!");
}

fn on_combat_hit() {
    let ctx = hit_ctx;
    if !has_script_effect(ctx.attacker, "power_stance") {
        return ctx;
    }

    // Penalty to accuracy
    ctx.hit_modifier -= 2;
    return ctx;
}

fn on_combat_damage(dmg, dtype) {
    let rank = get_skill_rank(actor, "power_attack");
    if rank == 0 || !has_script_effect(actor, "power_stance") {
        return dmg;
    }

    let bonus = (rank * 8) / 100;
    return dmg + bonus;
}

fn test_power_attack_direct_strike() {
    let hp_before = get_hp(target);
    assert(hp_before > 0);
    assert(!is_on_cooldown(actor, "power_attack"));

    // Direct strike against target
    simulate_skill_use(target);

    assert(get_hp(target) < hp_before);
    assert(is_on_cooldown(actor, "power_attack"));
    assert(get_messages(actor)[0].contains("crushing blow"));
}

fn test_power_attack_stance_and_combat_mods() {
    // When target is actor or null, toggles power stance
    assert(!has_script_effect(actor, "power_stance"));

    simulate_skill_use(actor);
    assert(has_script_effect(actor, "power_stance"));
    assert(get_last_message(actor).contains("put all your weight behind your swings"));

    // Verify combat hit penalty (-2)
    let ctx = simulate_combat_hit(actor, target);
    assert(ctx.hit_modifier == -2);

    // Verify combat damage bonus (+8 at rank 100)
    let dmg = simulate_combat_damage(actor, target, 10, "slashing");
    assert(dmg == 18);

    // Toggle stance off
    simulate_skill_use(actor);
    assert(!has_script_effect(actor, "power_stance"));
    assert(get_last_message(actor).contains("relax your grip"));

    let ctx_off = simulate_combat_hit(actor, target);
    assert(ctx_off.hit_modifier == 0);
    let dmg_off = simulate_combat_damage(actor, target, 10, "slashing");
    assert(dmg_off == 10);
}
