// content/scripts/skills/tactics.rhai
// Tactics skill script for warriors.
// Grants battlefield awareness that improves positioning and accuracy.

fn on_use() {
    let rank = get_skill_rank(actor, "tactics");
    if rank == 0 {
        send("You have not learned tactical combat techniques.");
        return;
    }

    if has_script_effect(actor, "tactical_awareness") {
        send("You are already actively assessing the battlefield.");
        return;
    }

    apply_script_effect_full(
        actor,
        "tactical_awareness",
        "Tactical Awareness",
        "Tactics",
        60,
        "Heightened battlefield awareness (+hit accuracy)",
        "",
        "",
        "",
        "",
        "Your heightened tactical focus subsides.",
        #{
            "expire_conditions": ["exit_combat"]
        }
    );

    send("You survey the battlefield, anticipating your enemy's movements!");
    echo(actor.name() + " shifts their stance, carefully measuring the flow of battle.");
}

fn on_combat_hit() {
    let ctx = hit_ctx;
    if !has_script_effect(ctx.attacker, "tactical_awareness") {
        return ctx;
    }

    let rank = get_skill_rank(ctx.attacker, "tactics");
    if rank == 0 {
        return ctx;
    }

    let bonus = 2 + (rank / 25);
    ctx.hit_modifier += bonus;

    return ctx;
}

fn test_tactics_buff_and_combat_hit() {
    assert(!has_script_effect(actor, "tactical_awareness"));
    let unbuffed_ctx = simulate_combat_hit(actor, target);
    assert(unbuffed_ctx.hit_modifier == 0);

    // Activate tactics
    simulate_skill_use();
    assert(has_script_effect(actor, "tactical_awareness"));
    assert(get_last_message(actor).contains("anticipating your enemy's movements"));

    // Re-activating warns player
    simulate_skill_use();
    assert(get_last_message(actor).contains("already actively assessing"));

    // In combat, attacker gains hit_modifier bonus (2 + 100/25 = 6 at rank 100)
    let buffed_ctx = simulate_combat_hit(actor, target);
    assert(buffed_ctx.hit_modifier == 6);
}
