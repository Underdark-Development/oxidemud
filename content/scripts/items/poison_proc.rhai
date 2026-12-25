// content/scripts/items/poison_proc.rhai
// Weapon on_hit proc trigger script for Venomous Serpent Dagger.

fn on_trigger() {
    if get_hp(target) > 0 {
        let dealt = damage(target, 5, "poison");
        if dealt > 0 && get_hp(target) > 0 {
            target.send("You feel a burning poison enter your bloodstream!");
            echo_except(target.name() + " gasps as venom enters their wounds!", [target]);

            apply_script_effect_full(
                target,
                "serpent_poison",
                "Poisoned",
                "Serpent Venom",
                2,
                "Suffering from deadly serpent poison (-2 Con, 5 poison damage/sec)",
                "",
                " (poisoned)",
                "",
                "looks pale and is shivering from poison.",
                "The serpent venom leaves your veins.",
                #{}
            );
        }
    }
}

fn test_poison_proc_trigger_applies_damage_and_effect() {
    let hp_before = get_hp(target);
    assert(hp_before > 0);
    assert(!has_script_effect(target, "serpent_poison"));

    simulate_trigger();

    assert(get_hp(target) < hp_before);
    assert(has_script_effect(target, "serpent_poison"));
    assert(get_last_message(target).contains("burning poison enter your bloodstream"));
}
