// content/scripts/skills/fireball_spell.rhai
// Room-wide AoE fire spell for mages.

fn on_use() {
    let rank = get_skill_rank(actor, "fireball");
    if rank == 0 {
        send("You have not mastered the incantation for fireball.");
        return;
    }

    if is_on_cooldown(actor, "fireball") {
        send("The air around your palms is still scorching from your last cast.");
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
        send("There are no foes here to engulf in flame.");
        return;
    }

    set_cooldown(actor, "fireball", 6);
    send("You hurl a roaring sphere of flame across the room!");
    echo_except(actor.name() + " unleashes a roaring fireball across the room!", [actor]);

    let total = 0;
    for t in targets {
        let dmg = rand(6, 16) + (rank / 15);
        let dealt = damage(t, dmg, "fire");
        t.send("Seething flames engulf you for " + dealt + " fire damage!");
        total += dealt;
    }

    send("Your fireball sears " + targets.len() + " foe(s) for " + total + " total fire damage!");
}

fn test_fireball_spell_hits_target_and_sets_cooldown() {
    let hp_before = get_hp(target);
    simulate_skill_use(target);
    assert(get_hp(target) < hp_before);
    assert(is_on_cooldown(actor, "fireball"));
    assert(get_last_message(actor).contains("total fire damage"));
}
