// content/scripts/skills/frost_bolt.rhai
// Single-target cold attack spell with a chilling hit penalty.

fn on_use() {
    let rank = get_skill_rank(actor, "frost_bolt");
    if rank == 0 {
        send("You have not studied the frost bolt formula.");
        return;
    }

    if is_on_cooldown(actor, "frost_bolt") {
        send("Your fingertips are still numbed with rime.");
        return;
    }

    if target == () || target == actor {
        send("Whom do you wish to strike with a frost bolt?");
        return;
    }

    set_cooldown(actor, "frost_bolt", 3);
    let target_name = target.name();
    let dmg = rand(4, 10) + (rank / 15);

    send("You hurl a jagged lance of frost at " + target_name + "!");
    target.send(actor.name() + " strikes you with a freezing lance of ice!");
    echo_except(actor.name() + " launches a frost bolt at " + target_name + "!", [actor, target]);

    let dealt = damage(target, dmg, "cold");
    if dealt > 0 && get_hp(target) > 0 {
        apply_script_effect_full(
            target,
            "chilled",
            "Chilled",
            "Frost Bolt",
            10,
            "Numbed by frost (-2 hit)",
            "",
            " (chilled)",
            "",
            "is rimed with a thin sheen of frost.",
            "The numbing chill fades from your limbs.",
            #{}
        );
    }

    send("Your frost bolt chills " + target_name + " for " + dealt + " cold damage!");
}

fn on_combat_hit() {
    let ctx = hit_ctx;
    if has_script_effect(ctx.attacker, "chilled") {
        ctx.hit_modifier -= 2;
    }
    return ctx;
}

fn test_frost_bolt_damages_and_chills() {
    let hp_before = get_hp(target);
    simulate_skill_use(target);
    assert(get_hp(target) < hp_before);
    assert(has_script_effect(target, "chilled"));
    assert(is_on_cooldown(actor, "frost_bolt"));

    let ctx = simulate_combat_hit(target, actor);
    assert(ctx.hit_modifier == -2);
}
