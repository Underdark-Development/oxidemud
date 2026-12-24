// content/scripts/skills/detect_invis.rhai
// Applies the "detect_invis" perception flag consumed by oxide_core::targeting.

fn on_use() {
    let rank = get_skill_rank(actor, "detect_invis");
    if rank == 0 {
        send("You have not learned how to pierce illusions of invisibility.");
        return;
    }

    if is_on_cooldown(actor, "detect_invis") {
        send("Your eyes still tingle from your last divination.");
        return;
    }

    set_cooldown(actor, "detect_invis", 10);
    apply_script_effect_full(
        actor,
        "detect_invis",
        "Detect Invisibility",
        "Detect Invisibility",
        300,
        "Able to see invisible creatures",
        "",
        "",
        "",
        "",
        "Your sight settles back to normal.",
        #{
            "expire_conditions": ["timer"]
        }
    );

    send("Your eyes briefly glow silver as hidden light reveals the unseen.");
}

fn test_detect_invis_applies_flag() {
    assert(!has_script_effect(actor, "detect_invis"));
    simulate_skill_use();
    assert(has_script_effect(actor, "detect_invis"));
    assert(is_on_cooldown(actor, "detect_invis"));
}
