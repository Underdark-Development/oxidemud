// content/scripts/skills/aimed_shot.rhai
// Careful ranger shot dealing high piercing damage.

fn on_use() {
    let rank = get_skill_rank(actor, "aimed_shot");
    if rank == 0 {
        send("You have not practiced lining up an aimed shot.");
        return;
    }

    if is_on_cooldown(actor, "aimed_shot") {
        send("You are still nocking your next arrow.");
        return;
    }

    if target == () || target == actor {
        send("Whom do you wish to line up in your sights?");
        return;
    }

    set_cooldown(actor, "aimed_shot", 4);
    let target_name = target.name();
    let dmg = rand(6, 12) + (rank / 12);

    send("You exhale slowly and loose a dead-eye shot at " + target_name + "!");
    target.send(actor.name() + " nails you with a precisely aimed shot!");
    echo_except(actor.name() + " looses a carefully aimed shot at " + target_name + "!", [actor, target]);

    let dealt = damage(target, dmg, "pierce");
    send("Your aimed shot strikes " + target_name + " for " + dealt + " piercing damage!");
}

fn test_aimed_shot_deals_damage() {
    let hp_before = get_hp(target);
    simulate_skill_use(target);
    assert(get_hp(target) < hp_before);
    assert(is_on_cooldown(actor, "aimed_shot"));
    assert(get_last_message(actor).contains("piercing damage"));
}
