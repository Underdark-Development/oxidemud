fn on_ai_pulse() {
    let hp = get_hp(self);
    let max_hp = get_max_hp(self);
    if hp > 0 && hp * 5 < max_hp {
        echo(get_name(self) + " screams: 'Arrgh! Me bleed! Run away!'");

        let room = get_room(self);
        let exits = room_exits(room);
        if exits.len() > 0 {
            let r_idx = rand(0, exits.len() - 1);
            let dir = exits[r_idx];
            let dest = room_exit_target(room, dir);

            move_entity(self, dest);
            echo(get_name(self) + " fled to the " + dir + ".");
        }
        return "wander";
    }
    return ();
}

fn test_goblin_ai_pulse_flee() {
    // When healthy (100/100 HP), goblin does not flee
    let healthy_res = simulate_ai_pulse();
    assert(healthy_res == ());

    // Reduce health below flee threshold (hp * 5 < max_hp)
    damage(self, 85, "slashing");
    assert(get_hp(self) > 0);
    assert(get_hp(self) * 5 < get_max_hp(self));

    // When critically wounded, simulate_ai_pulse triggers flee behavior and returns "wander"
    let wounded_res = simulate_ai_pulse();
    assert(wounded_res == "wander");
    assert(get_last_message().contains("screams: 'Arrgh! Me bleed! Run away!'") || get_last_message().contains("fled"));
}
