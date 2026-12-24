// content/scripts/skills/backstab.rhai
// High-damage pierce strike; deals double damage from "hidden" or "sneaking".

fn on_use() {
    let rank = get_skill_rank(actor, "backstab");
    if rank == 0 {
        send("You have not trained in the art of backstabbing.");
        return;
    }

    if is_on_cooldown(actor, "backstab") {
        send("You need a moment to regain your balance before striking again.");
        return;
    }

    if target == () || target == actor {
        send("Whom do you wish to backstab?");
        return;
    }

    let from_stealth = has_script_effect(actor, "hidden") || has_script_effect(actor, "sneaking");
    let base_dmg = rand(6, 12) + (rank / 10);
    let total_dmg = if from_stealth { base_dmg * 2 } else { base_dmg };

    if has_script_effect(actor, "hidden") {
        remove_script_effect(actor, "hidden");
    }

    set_cooldown(actor, "backstab", 6);
    let target_name = target.name();

    if from_stealth {
        send("You lunge from the shadows, driving your blade deep into " + target_name + "'s back!");
        target.send(actor.name() + " strikes you viciously from the shadows!");
        echo_except(actor.name() + " lunges from the shadows and backstabs " + target_name + "!", [actor, target]);
    } else {
        send("You twist behind " + target_name + " and thrust sharply!");
        target.send(actor.name() + " slips behind you and drives a blade into your flank!");
        echo_except(actor.name() + " slips behind " + target_name + " for a cruel thrust!", [actor, target]);
    }

    let dealt = damage(target, total_dmg, "pierce");
    send("Your backstab deals " + dealt + " piercing damage to " + target_name + "!");
}

fn test_backstab_from_stealth_breaks_hide_and_damages() {
    let hp_before = get_hp(target);
    apply_script_effect(actor, "hidden", "Hidden", 60);
    assert(has_script_effect(actor, "hidden"));

    simulate_skill_use(target);

    assert(!has_script_effect(actor, "hidden"));
    assert(get_hp(target) < hp_before);
    assert(is_on_cooldown(actor, "backstab"));
    assert(get_last_message(actor).contains("piercing damage"));
}

fn test_backstab_requires_target() {
    simulate_skill_use(());
    assert(get_last_message(actor).contains("Whom do you wish to backstab"));
}
