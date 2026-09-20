// content/scripts/skills/magic_missile.rhai
// Magic Missile spell script for mages.
// Hurls unerring bolts of pure arcane energy at the target.

fn on_use() {
    let rank = get_skill_rank(actor, "magic_missile");
    if rank == 0 {
        send("You have not studied the formula for magic missile.");
        return;
    }

    if is_on_cooldown(actor, "magic_missile") {
        send("Your arcane focus has not yet recovered.");
        return;
    }

    if target == () || target == actor {
        send("Whom do you wish to target with magic missile?");
        return;
    }

    set_cooldown(actor, "magic_missile", 2);

    let target_name = target.name();
    let num_missiles = 1 + (rank / 35);
    if num_missiles > 3 {
        num_missiles = 3;
    }

    send("You extend your hand, launching " + num_missiles + " glowing dart(s) of arcane force at " + target_name + "!");
    target.send(actor.name() + " launches glowing bolts of arcane force directly at you!");
    echo_except(actor.name() + " unleashes glowing darts of magical force at " + target_name + "!", [actor, target]);

    let total_damage = 0;
    for i in 0..num_missiles {
        let missile_dmg = rand(2, 5);
        let dealt = damage(target, missile_dmg, "magic");
        total_damage += dealt;
    }

    send("Your magic missiles strike " + target_name + " for a total of " + total_damage + " arcane damage!");
    target.send("The missiles strike you relentlessly for " + total_damage + " damage!");
}

fn test_magic_missile_strike() {
    let hp_before = get_hp(target);
    assert(hp_before > 0);
    assert(!is_on_cooldown(actor, "magic_missile"));

    // Cast spell to damage target and trigger cooldown
    simulate_skill_use(target);

    assert(get_hp(target) < hp_before);
    assert(is_on_cooldown(actor, "magic_missile"));
    assert(get_last_message(actor).contains("arcane damage"));

    // Second cast while on cooldown must be rejected without dealing further damage
    let hp_after_first = get_hp(target);
    simulate_skill_use(target);
    assert(get_hp(target) == hp_after_first);
    assert(get_last_message(actor).contains("arcane focus has not yet recovered"));
}

fn test_magic_missile_no_target_warning() {
    simulate_skill_use(());
    assert(get_last_message(actor).contains("Whom do you wish to target"));
}
