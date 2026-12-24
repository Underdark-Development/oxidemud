// content/scripts/quests/barrow_victory.rhai
// Quest completion script for `bane_of_the_barrow_lord`.
// Executed at top level with `player`, `quest_id`, and `rewards` in scope.

if is_def_var("player") {
    let hero_name = get_name(player);
    send(player, "A warm golden light washes over you as the Ashen King's curse lifts!");
    echo_except(hero_name + " stands tall as a beam of golden sunlight pierces the mist!", [player]);
}
