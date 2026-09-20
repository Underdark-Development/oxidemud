// content/scripts/skills/shield_bash.rhai
// Shield Bash skill script for warriors.
// Smash an opponent with your shield, dealing damage and briefly dazing them.

fn on_use() {
    let rank = get_skill_rank(actor, "shield_bash");
    if rank == 0 {
        send("You have not trained in the technique of shield bashing.");
        return;
    }

    if is_on_cooldown(actor, "shield_bash") {
        send("You must ready your shield before bashing again.");
        return;
    }

    if target == () || target == actor {
        send("Who do you want to bash with your shield?");
        return;
    }

    set_cooldown(actor, "shield_bash", 6);

    let target_name = target.name();
    let dmg = rand(3, 8) + (rank / 15);

    send("You violently slam your shield into " + target_name + "!");
    target.send(actor.name() + " crashes into you with their shield!");
    echo_except(actor.name() + " violently slams their shield into " + target_name + "!", [actor, target]);

    let dealt = damage(target, dmg, "bludgeon");
    send("The impact deals " + dealt + " bludgeoning damage to " + target_name + "!");

    let daze_chance = 40 + (rank * 40) / 100;
    if rand(1, 100) <= daze_chance {
        apply_script_effect_full(
            target,
            "dazed",
            "Dazed",
            "Shield Bash",
            3,
            "Stunned and reeling from a shield bash (-4 hit)",
            "",
            " (dazed)",
            "",
            "is staggering and dazed from a heavy impact.",
            "Your head clears and you shake off the daze.",
            #{
                "expire_conditions": ["exit_combat"]
            }
        );
        send(target_name + " reels back, visibly dazed and off-balance!");
        target.send("You are dazed by the heavy blow and struggle to focus!");
    }
}

fn on_combat_hit() {
    let ctx = hit_ctx;
    if has_script_effect(ctx.attacker, "dazed") {
        ctx.hit_modifier -= 4;
    }
    return ctx;
}

fn test_shield_bash_strike_and_cooldown() {
    let hp_before = get_hp(target);
    assert(hp_before > 0);
    assert(!is_on_cooldown(actor, "shield_bash"));

    on_use();

    assert(get_hp(target) < hp_before);
    assert(is_on_cooldown(actor, "shield_bash"));
}

fn test_shield_bash_dazed_penalty() {
    // When attacker is dazed, combat hit modifier suffers -4 penalty
    apply_script_effect(hit_ctx.attacker, "dazed", "Dazed", 3);
    assert(has_script_effect(hit_ctx.attacker, "dazed"));

    let ctx = on_combat_hit();
    assert(ctx.hit_modifier == -4);

    remove_script_effect(hit_ctx.attacker, "dazed");
    let normal_ctx = on_combat_hit();
    assert(normal_ctx.hit_modifier == 0);
}
