// content/scripts/skills/meditation.rhai
// Meditation skill script for mages.
// Enters a deep meditative state to recover mana outside combat.

fn on_use() {
    let rank = get_skill_rank(actor, "meditation");
    if rank == 0 {
        send("You have not learned how to meditate.");
        return;
    }

    if has_script_effect(actor, "meditating") {
        remove_script_effect(actor, "meditating");
        send("You open your eyes and break your meditative focus.");
        echo(actor.name() + " stirs and opens their eyes, breaking their meditation.");
        return;
    }

    apply_script_effect_full(
        actor,
        "meditating",
        "Meditation",
        "Meditation",
        3600,
        "In a deep meditative state restoring mana",
        "",
        "",
        "",
        "",
        "You emerge from your meditative trance.",
        #{
            "expire_conditions": ["exit_combat", "change_stance"]
        }
    );

    send("You close your eyes and enter a deep meditative trance.");
    echo(actor.name() + " sits in silence, entering a quiet meditation.");
}

fn test_meditation_toggle_effect() {
    assert(!has_script_effect(actor, "meditating"));

    // First use enters meditation
    simulate_skill_use();
    assert(has_script_effect(actor, "meditating"));
    assert(get_last_message(actor).contains("enter a deep meditative trance"));

    // Second use breaks meditation
    simulate_skill_use();
    assert(!has_script_effect(actor, "meditating"));
    assert(get_last_message(actor).contains("break your meditative focus"));
}
