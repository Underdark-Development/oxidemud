// content/scripts/items/envenom_blade.rhai
// Custom item command script for "envenom" on the Venomous Serpent Dagger.

fn on_command() {
    if is_on_cooldown(actor, "envenom") {
        send("The blade is already glistening with fresh venom.");
        return;
    }

    send("You apply fresh venom to the serpent blade!");
    echo(actor.name() + " runs a vial of dark green venom along their blade.");

    apply_script_effect_full(
        self,
        "envenomed_blade",
        "Envenomed",
        "Envenom Blade",
        60,
        "Coated in virulent poison (+25% poison proc chance)",
        "a dripping venomous ",
        "",
        "a serpent dagger dripping with dark green venom",
        "drips with thick green poison.",
        "The extra venom wears off the blade.",
        #{}
    );

    set_cooldown(actor, "envenom", 45);
}

fn test_envenom_command_applies_effect() {
    set_self(item);
    assert(!has_script_effect(item, "envenomed_blade"));
    assert(!is_on_cooldown(actor, "envenom"));

    simulate_command();

    assert(has_script_effect(item, "envenomed_blade"));
    assert(is_on_cooldown(actor, "envenom"));
    assert(get_last_message(actor).contains("apply fresh venom"));
}

fn test_envenom_command_on_cooldown() {
    set_self(item);
    set_cooldown(actor, "envenom", 30);
    simulate_command();
    assert(get_last_message(actor).contains("already glistening with fresh venom"));
}
