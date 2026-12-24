// content/scripts/skills/detect_hidden.rhai
// Applies the "detect_hidden" perception flag consumed by oxide_core::targeting.

fn on_use() {
    let rank = get_skill_rank(actor, "detect_hidden");
    if rank == 0 {
        send("You have not trained your senses to spot concealed threats.");
        return;
    }

    if is_on_cooldown(actor, "detect_hidden") {
        send("You need a moment to refocus your senses.");
        return;
    }

    set_cooldown(actor, "detect_hidden", 10);
    apply_script_effect_full(
        actor,
        "detect_hidden",
        "Detect Hidden",
        "Detect Hidden",
        300,
        "Able to spot hidden and sneaking creatures",
        "",
        "",
        "",
        "",
        "Your heightened awareness fades.",
        #{
            "expire_conditions": ["timer"]
        }
    );

    send("You sharpen your focus, scanning every shadow and faint rustle.");
}

fn test_detect_hidden_applies_flag() {
    assert(!has_script_effect(actor, "detect_hidden"));
    simulate_skill_use();
    assert(has_script_effect(actor, "detect_hidden"));
    assert(is_on_cooldown(actor, "detect_hidden"));
}
