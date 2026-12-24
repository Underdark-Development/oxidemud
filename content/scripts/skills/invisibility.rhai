// content/scripts/skills/invisibility.rhai
// Applies the "invisible" flag consumed by oxide_core::targeting.

fn on_use() {
    let rank = get_skill_rank(actor, "invisibility");
    if rank == 0 {
        send("You have not mastered the veil of invisibility.");
        return;
    }

    if is_on_cooldown(actor, "invisibility") {
        send("Your arcane veil has not yet reformed.");
        return;
    }

    if has_script_effect(actor, "invisible") {
        send("You are already vanished from sight.");
        return;
    }

    set_cooldown(actor, "invisibility", 15);
    apply_script_effect_full(
        actor,
        "invisible",
        "Invisible",
        "Invisibility",
        180,
        "Hidden from ordinary sight until you attack",
        "",
        " (invis)",
        "",
        "",
        "You shimmer back into view.",
        #{
            "expire_conditions": ["timer", "exit_combat"]
        }
    );

    send("Light bends smoothly around you, and you vanish from sight!");
    echo_except(actor.name() + " shimmers briefly and vanishes.", [actor]);
}

fn test_invisibility_applies_invisible_effect() {
    assert(!has_script_effect(actor, "invisible"));
    simulate_skill_use();
    assert(has_script_effect(actor, "invisible"));
    assert(is_on_cooldown(actor, "invisibility"));
}
