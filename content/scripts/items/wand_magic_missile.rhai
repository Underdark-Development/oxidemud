// content/scripts/items/wand_magic_missile.rhai
// Wand of Magic Missiles consumable effect script.

fn on_use() {
    let tgt = target;
    if tgt == () || tgt == actor {
        let foes = hostile_targets_in_room();
        if foes.len() == 0 {
            send("The wand hums softly, but there is no hostile target here.");
            return;
        }
        tgt = foes[0];
    }

    let target_name = tgt.name();
    let dmg = rand(3, 9);
    send("You aim the wand at " + target_name + " and fire a glowing bolt of arcane energy!");
    tgt.send(actor.name() + " fires a glowing bolt of arcane energy at you from a wand!");
    echo_except(actor.name() + " fires a bolt of arcane energy from a wand at " + target_name + "!", [actor, tgt]);

    let dealt = damage(tgt, dmg, "arcane");
    send("Your magic missile strikes " + target_name + " for " + dealt + " arcane damage!");
}
