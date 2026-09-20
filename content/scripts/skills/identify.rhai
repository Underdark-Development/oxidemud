// content/scripts/skills/identify.rhai
// Identify divination spell script for mages.
// Reveals hidden attributes, level, and condition of the target.

fn on_use() {
    let rank = get_skill_rank(actor, "identify");
    if rank == 0 {
        send("You have not unlocked the arcane sight required to identify.");
        return;
    }

    if is_on_cooldown(actor, "identify") {
        send("Your third eye requires time to rest before identifying again.");
        return;
    }

    let inspect_target = if target == () { actor } else { target };
    let target_name = inspect_target.name();

    set_cooldown(actor, "identify", 10);

    send("A soft violet radiance envelops " + target_name + " as their essence is revealed:");
    echo_except(actor.name() + " gestures toward " + target_name + ", bathing them in a soft violet glow.", [actor]);

    let lvl = get_level(inspect_target);
    let hp = get_hp(inspect_target);
    let max_hp = get_max_hp(inspect_target);

    send("  Name:   " + target_name);
    send("  Level:  " + lvl);
    send("  Health: " + hp + " / " + max_hp);
}

fn test_identify_target() {
    assert(!is_on_cooldown(actor, "identify"));

    // Identify external target
    simulate_skill_use(target);
    assert(is_on_cooldown(actor, "identify"));
    assert(get_last_message(actor).contains("Health:"));
}

fn test_identify_self_fallback() {
    set_cooldown(actor, "identify", 0);
    assert(!is_on_cooldown(actor, "identify"));

    simulate_skill_use(());
    assert(is_on_cooldown(actor, "identify"));
    assert(get_last_message(actor).contains("Health:"));
}
