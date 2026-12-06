// content/scripts/spells/fireball.rhai
// Fireball scroll effect script.

fn on_use() {
    let occupants = entities_in_room();
    let targets = [];
    for ent in occupants {
        if ent != actor && get_hp(ent) > 0 {
            targets.push(ent);
        }
    }

    if targets.len() == 0 {
        send("A gout of flame blossoms safely into the air, finding no foes.");
        echo_except(actor.name() + " unleashes a harmless burst of flame.", [actor]);
        return;
    }

    let primary = targets[0];
    let dmg = rand(6, 24);
    send("A roaring sphere of fire erupts from the scroll toward " + primary.name() + "!");
    echo_except(actor.name() + " hurls a roaring fireball at " + primary.name() + "!", [actor]);
    let dealt = damage(primary, dmg, "fire");
    primary.send("Engulfing flames sear you for " + dealt + " fire damage!");
}

fn test_fireball_cast() {
    let hp_before = get_hp(target);
    assert(hp_before > 0);
    simulate_skill_use(target);
    assert(get_hp(target) < hp_before);
    assert(get_last_message(actor).contains("roaring sphere of fire"));
}
