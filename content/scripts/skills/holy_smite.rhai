// content/scripts/skills/holy_smite.rhai
// Radiant magic attack spell for clerics and paladins.

fn on_use() {
    let rank = get_skill_rank(actor, "holy_smite");
    if rank == 0 {
        send("You have not been granted the prayer of holy smite.");
        return;
    }

    if is_on_cooldown(actor, "holy_smite") {
        send("You must pause to gather your devotion before smiting again.");
        return;
    }

    if target == () || target == actor {
        send("Whom do you wish to smite?");
        return;
    }

    set_cooldown(actor, "holy_smite", 4);
    let target_name = target.name();
    let dmg = rand(5, 12) + (rank / 12);

    send("You invoke a blazing column of sacred light upon " + target_name + "!");
    target.send("A blinding pillar of radiant light crashes down on you!");
    echo_except(actor.name() + " calls down a column of radiant light on " + target_name + "!", [actor, target]);

    let dealt = damage(target, dmg, "magic");
    send("The radiant light sears " + target_name + " for " + dealt + " damage!");
}

fn test_holy_smite_deals_damage() {
    let hp_before = get_hp(target);
    simulate_skill_use(target);
    assert(get_hp(target) < hp_before);
    assert(is_on_cooldown(actor, "holy_smite"));
    assert(get_last_message(actor).contains("radiant light sears"));
}
