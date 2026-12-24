// content/scripts/skills/hide.rhai
// Applies the "hidden" stealth flag consumed by oxide_core::targeting.

fn on_use() {
    let rank = get_skill_rank(actor, "hide");
    if rank == 0 {
        send("You do not know how to conceal yourself in the shadows.");
        return;
    }

    if is_on_cooldown(actor, "hide") {
        send("You are still catching your breath from slipping into cover.");
        return;
    }

    if has_script_effect(actor, "hidden") {
        send("You are already hidden from view.");
        return;
    }

    set_cooldown(actor, "hide", 5);
    apply_script_effect_full(
        actor,
        "hidden",
        "Hidden",
        "Hide",
        180,
        "Concealed in shadows and cover",
        "",
        " (hidden)",
        "",
        "",
        "You step back into plain sight.",
        #{
            "expire_conditions": ["timer", "exit_combat"]
        }
    );

    send("You melt quietly into the nearest patch of shadow.");
}

fn test_hide_applies_hidden_effect() {
    assert(!has_script_effect(actor, "hidden"));
    simulate_skill_use();
    assert(has_script_effect(actor, "hidden"));
    assert(is_on_cooldown(actor, "hide"));
    assert(get_last_message(actor).contains("shadow"));
}
