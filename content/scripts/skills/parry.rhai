// content/scripts/skills/parry.rhai
// Parry skill script.
// Restrictions (allowed_classes: ["warrior"]) are enforced automatically by engine CommandRestrictions.
// Parry must be explicitly activated during combat, and automatically deactivates when combat ends.
// Deflect success rate scales with practice level (max 60% success chance at 100% practice level).

fn on_use() {
    let rank = get_skill_rank(actor, "parry");
    if rank == 0 {
        send("You have not practiced the art of parrying.");
        return;
    }

    if has_script_effect(actor, "parrying") {
        remove_script_effect(actor, "parrying");
        send("You lower your guard and stop attempting to parry incoming attacks.");
        echo(actor.name() + " lowers their guard.");
        return;
    }

    let chance = (rank * 60) / 100;
    apply_script_effect_full(
        actor,
        "parrying",
        "Parrying Stance",
        "Parry",
        3600,
        "Actively parrying incoming melee attacks",
        "",
        "",
        "",
        "",
        "You lower your guard and stop parrying.",
        #{
            "expire_conditions": ["exit_combat"]
        }
    );

    send("You focus on parrying incoming attacks!");
    echo(actor.name() + " readies their weapon, watching for incoming strikes.");
}

fn on_combat_hit() {
    let ctx = hit_ctx;
    // Parry only applies if the defender has actively enabled parrying stance
    if !has_script_effect(ctx.target, "parrying") {
        return ctx;
    }

    let rank = get_skill_rank(ctx.target, "parry");
    if rank == 0 {
        return ctx;
    }

    // Success rate depends on practice level: max 60% chance at 100% practice
    let chance = (rank * 60) / 100;
    if rand(1, 100) <= chance {
        let defender_name = ctx.target.name();
        let attacker_name = ctx.attacker.name();

        // Direct messages to defender and attacker
        ctx.target.send("You parry " + attacker_name + "'s attack!");
        ctx.attacker.send(defender_name + " parries your attack!");

        // Scoped room broadcast excluding defender and attacker
        echo_except(defender_name + " parries " + attacker_name + "'s attack!", [ctx.target, ctx.attacker]);

        ctx.abort("");
    }

    return ctx;
}

fn test_parry_stance_toggle() {
    assert(!has_script_effect(actor, "parrying"));
    on_use();
    assert(has_script_effect(actor, "parrying"));
    on_use();
    assert(!has_script_effect(actor, "parrying"));
}

fn test_parry_combat_hit_without_stance() {
    // Defender (hit_ctx.target) does not have parrying stance
    remove_script_effect(hit_ctx.target, "parrying");
    let result_ctx = on_combat_hit();
    assert(!result_ctx.is_aborted);
}

fn test_parry_combat_hit_with_stance() {
    // Make actor (who has rank 100 parry) the defender
    let ctx = hit_ctx;
    ctx.target = actor;
    ctx.attacker = target;
    set_hit_ctx(ctx);
    apply_script_effect(actor, "parrying", "Parrying Stance", 3600);
    assert(has_script_effect(actor, "parrying"));

    let parried = false;
    for i in 0..20 {
        ctx.is_aborted = false;
        set_hit_ctx(ctx);
        let res = on_combat_hit();
        if res.is_aborted {
            parried = true;
            break;
        }
    }
    assert(parried);
}

