use crate::regen::PoolRegen;

#[derive(Debug, Clone, Copy, Default)]
pub struct Mana {
    pub current: u16,
    pub max: u16,
}

impl Mana {
    pub fn new(max: u16) -> Self {
        Mana { current: max, max }
    }

    pub fn from_formula_with(level: u16, int: u16, wis: u16, rules: &crate::GameRules) -> Self {
        let r = &rules.regen;
        let max = level.saturating_mul(r.mana_per_level)
            + int.saturating_mul(r.mana_int_mult)
            + wis.saturating_mul(r.mana_wis_mult);
        Mana { current: max, max }
    }

    pub fn from_formula(level: u16, int: u16, wis: u16) -> Self {
        Self::from_formula_with(level, int, wis, &crate::game_rules())
    }

    pub fn fraction(&self) -> f32 {
        if self.max == 0 {
            0.0
        } else {
            self.current as f32 / self.max as f32
        }
    }
}

impl PoolRegen for Mana {
    fn current(&self) -> u16 {
        self.current
    }
    fn max(&self) -> u16 {
        self.max
    }
    fn set_current(&mut self, val: u16) {
        self.current = val;
    }
    fn base_regen() -> u16 {
        crate::game_rules().regen.mana_base_regen
    }
}
