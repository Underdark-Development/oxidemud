// content/scripts/skills/sneak.rhai
// Applies the "sneaking" stealth flag consumed by oxide_core::targeting.

fn on_use() {
    let rank = get_skill_rank(actor, "sneak");
    if rank == 0 {
        send("You have not practiced moving silently.");
        return;
    }

    if is_on_cooldown(actor, "sneak") {
        send("You need a moment to steady your breathing before sneaking again.");
        return;
    }

    if has_script_effect(actor, "sneaking") {
        send("You are already moving silently.");
        return;
    }

    set_cooldown(actor, "sneak", 5);
    apply_script_effect_full(
        actor,
        "sneaking",
        "Sneaking",
        "Sneak",
        180,
        "Moving silently to avoid casual notice",
        "",
        " (sneaking)",
        "",
        "",
        "You stop muffling your footsteps.",
        #{
            "expire_conditions": ["timer"]
        }
    );

    send("You lower your weight onto the balls of your feet, moving silently.");
}

fn test_sneak_applies_sneaking_effect() {
    assert(!has_script_effect(actor, "sneaking"));
    simulate_skill_use();
    assert(has_script_effect(actor, "sneaking"));
    assert(is_on_cooldown(actor, "sneak"));
    assert(get_last_message(actor).contains("moving silently"));
}
