// content/scripts/spells/chain_lightning.rhai
// Chain Lightning spell script.
// Restrictions (allowed_classes: ["mage", "wizard"]) enforced automatically by CommandRestrictions.
// Hits 1st target for 3d8 lightning damage, 75% chance to bounce to 2nd target for 2d6, 50% chance to bounce to 3rd for 1d6.

fn on_use() {
    if is_on_cooldown(actor, "chain_lightning") {
        send("Your hands are still tingling from the last spell cast.");
        return;
    }

    let occupants = entities_in_room();
    let targets = [];
    for ent in occupants {
        if ent != actor && get_hp(ent) > 0 {
            targets.push(ent);
        }
    }

    if targets.len() == 0 {
        send("There is no one here to strike with chain lightning!");
        return;
    }

    let primary = targets[0];
    let primary_name = primary.name();

    send("A crackling arc of electric energy surges from your fingertips toward " + primary_name + "!");
    echo_except(actor.name() + " unleashes a blinding arc of chain lightning at " + primary_name + "!", [actor]);

    let dmg1 = rand(3, 24);
    let dealt1 = damage(primary, dmg1, "lightning");
    primary.send("A devastating bolt of lightning strikes you for " + dealt1 + " damage!");

    set_cooldown(actor, "chain_lightning", 10);

    if targets.len() > 1 && rand(1, 100) <= 75 {
        let sec = targets[1];
        let sec_name = sec.name();
        let dmg2 = rand(2, 12);
        echo("The lightning arcs sharply from " + primary_name + " to strike " + sec_name + "!");
        let dealt2 = damage(sec, dmg2, "lightning");
        sec.send("The arcing lightning shocks you for " + dealt2 + " damage!");

        if targets.len() > 2 && rand(1, 100) <= 50 {
            let tert = targets[2];
            let tert_name = tert.name();
            let dmg3 = rand(1, 6);
            echo("A residual spark jumps from " + sec_name + " to singe " + tert_name + "!");
            let dealt3 = damage(tert, dmg3, "lightning");
            tert.send("A residual spark singes you for " + dealt3 + " damage!");
        }
    }
}

fn test_chain_lightning_cast_and_cooldown() {
    let hp_before = get_hp(target);
    assert(hp_before > 0);
    assert(!is_on_cooldown(actor, "chain_lightning"));

    simulate_skill_use(target);

    // Damage must have been applied to target via combat loop
    assert(get_hp(target) < hp_before);
    assert(is_on_cooldown(actor, "chain_lightning"));
    assert(get_last_message(actor).contains("electric energy surges"));

    // Second cast should be rejected while on cooldown
    let hp_after_first = get_hp(target);
    simulate_skill_use(target);
    assert(get_hp(target) == hp_after_first);
    assert(get_last_message(actor).contains("hands are still tingling"));
}
