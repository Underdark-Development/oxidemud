// content/scripts/skills/enchant.rhai
// Enchant spell script for mages.
// Imbues attacks with temporary magical power.

fn on_use() {
    let rank = get_skill_rank(actor, "enchant");
    if rank == 0 {
        send("You have not learned how to weave enchantments.");
        return;
    }

    if is_on_cooldown(actor, "enchant") {
        send("Your enchanting energies are still recharging.");
        return;
    }

    set_cooldown(actor, "enchant", 60);

    apply_script_effect_full(
        actor,
        "enchanted_weapon",
        "Enchanted Weapon",
        "Enchant",
        300,
        "Attacks imbued with crackling arcane energy",
        "",
        "",
        "",
        "shimmers with a crackling arcane aura.",
        "The magical enchantment fades from your weapon.",
        #{}
    );

    send("You chant words of power, causing crackling arcane runes to trace across your hands and weapon!");
    echo(actor.name() + " chants softly, surrounding their weapon with shimmering arcane runes.");
}

fn on_combat_damage(dmg, dtype) {
    if !has_script_effect(actor, "enchanted_weapon") {
        return dmg;
    }

    let rank = get_skill_rank(actor, "enchant");
    let bonus = 2 + (rank / 20);
    return dmg + bonus;
}

fn test_enchant_buff_and_combat_damage() {
    assert(!has_script_effect(actor, "enchanted_weapon"));
    assert(!is_on_cooldown(actor, "enchant"));

    // Base damage unmodified before enchantment
    let base = simulate_combat_damage(actor, target, 10, "slashing");
    assert(base == 10);

    // Apply enchantment
    simulate_skill_use();
    assert(has_script_effect(actor, "enchanted_weapon"));
    assert(is_on_cooldown(actor, "enchant"));
    assert(get_last_message(actor).contains("arcane runes"));

    // Damage boosted by 2 + (100 / 20) = 7 bonus at rank 100
    let boosted = simulate_combat_damage(actor, target, 10, "slashing");
    assert(boosted == 17);
}
