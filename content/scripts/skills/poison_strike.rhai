// content/scripts/skills/poison_strike.rhai
// Piercing strike coated with fast-acting venom.

fn on_use() {
    let rank = get_skill_rank(actor, "poison_strike");
    if rank == 0 {
        send("You have not learned how to deliver a poisoned strike.");
        return;
    }

    if is_on_cooldown(actor, "poison_strike") {
        send("You have no fresh venom ready on your blade.");
        return;
    }

    if target == () || target == actor {
        send("Whom do you wish to poison?");
        return;
    }

    set_cooldown(actor, "poison_strike", 5);
    let target_name = target.name();
    let pierce_dmg = rand(3, 7) + (rank / 20);
    let poison_dmg = rand(2, 5) + (rank / 25);

    send("You rake your venomous blade across " + target_name + "!");
    target.send(actor.name() + " cuts you with a venom-slick blade!");
    echo_except(actor.name() + " strikes " + target_name + " with a poisoned blade!", [actor, target]);

    let d1 = damage(target, pierce_dmg, "pierce");
    let d2 = damage(target, poison_dmg, "poison");

    if (d1 + d2) > 0 && get_hp(target) > 0 {
        apply_script_effect_full(
            target,
            "venom_wound",
            "Poisoned",
            "Poison Strike",
            12,
            "Weakened by fast-acting venom (-2 hit)",
            "",
            " (poisoned)",
            "",
            "sweats and shivers from venom in their wounds.",
            "The burning venom fades from your veins.",
            #{}
        );
    }

    send("You deal " + d1 + " piercing and " + d2 + " poison damage to " + target_name + "!");
}

fn on_combat_hit() {
    let ctx = hit_ctx;
    if has_script_effect(ctx.attacker, "venom_wound") {
        ctx.hit_modifier -= 2;
    }
    return ctx;
}

fn test_poison_strike_damages_and_debuffs() {
    let hp_before = get_hp(target);
    simulate_skill_use(target);
    assert(get_hp(target) < hp_before);
    assert(has_script_effect(target, "venom_wound"));
    assert(is_on_cooldown(actor, "poison_strike"));
    assert(get_last_message(actor).contains("poison damage"));
}
