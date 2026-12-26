//! What is going on, for tools and the inspector to show.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MonsterStatus {
    Unused,
    DefeatedPopped,
    DefeatedCrushed,
    Escaped,
    Walking,
    Ghosting,
    BreathingFire,
    Escaping,
    Inflating,
    Popping,
    Crushed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RockStatus {
    Unused,
    Resting,
    Wobbling,
    Falling,
    Shattering,
    Shattered,
}

#[derive(Clone, Debug)]
pub struct Watched {
    pub monsters: [MonsterStatus; MONSTERS],
    pub rocks: [RockStatus; ROCKS],
    pub round: u8,
    /// Which of the layouts it has, from 1.
    pub layout: u8,
    pub monster_speed: u8,
    pub walking: bool,
    pub digging: bool,
    /// How deep the digger is, from 1. The surface is 0.
    pub depth: u8,
    pub escaping: bool,
    pub rocks_fallen: u8,
    pub veggie_name: &'static str,
    pub veggie_points: u32,
    pub veggie_out: bool,
    pub veggie_eaten: bool,
    pub veggie_left: u16,
}

impl MonsterStatus {
    pub fn here(self) -> bool {
        use MonsterStatus::*;
        matches!(self, Walking | Ghosting | BreathingFire | Escaping | Inflating | Popping | Crushed)
    }
}

fn veggie(round: u8) -> &'static str {
    match round {
        0 | 1 => "CARROT",
        2 => "TURNIP",
        3 => "MUSHROOM",
        4 | 5 => "CUCUMBER",
        6 | 7 => "EGGPLANT",
        8 | 9 => "GREEN PEPPER",
        10 | 11 => "TOMATO",
        12 | 13 => "GARLIC",
        14 | 15 => "WATERMELON",
        16 | 17 => "GALAXIAN",
        _ => "PINEAPPLE",
    }
}

impl World {
    fn monster_status(&self, m: &Monster) -> MonsterStatus {
        let on = m.x > 1;
        match m {
            _ if m.crushed && m.x > 0 => MonsterStatus::Crushed,
            _ if m.air == 4 && !m.popped && on && m.x != 0xF1 => MonsterStatus::Popping,
            _ if !m.gone && on && m.y > 1 => match m {
                _ if m.air > 0 => MonsterStatus::Inflating,
                _ if m.ghost => MonsterStatus::Ghosting,
                _ if m.fygar && m.breathing => MonsterStatus::BreathingFire,
                _ if self.life.escaping => MonsterStatus::Escaping,
                _ => MonsterStatus::Walking,
            },
            _ if m.x == 1 => MonsterStatus::Escaped,
            _ if m.x == 0xF1 || m.code == BLANK || m.air == 4 => MonsterStatus::DefeatedPopped,
            _ if matches!(m.code, 0x22 | 0x26) => MonsterStatus::DefeatedCrushed,
            _ => MonsterStatus::Unused,
        }
    }

    pub fn watch(&self) -> Watched {
        let me = self.sprites[who::DIGGER];
        let p = &self.players[self.turn];
        let round = p.round.max(1);
        let walking = self.sounding(cue::WALK);
        let kind = usize::from(round.min(18)) - 1;
        let digits = [self.tables.sub.get(0x1B57 + 4 * kind + 2).copied().unwrap_or(0)];
        Watched {
            monsters: self.monsters.map(|m| self.monster_status(&m)),
            rocks: self.rocks.map(|r| match r {
                _ if r.x == 0 && r.y != 0x90 => RockStatus::Unused,
                _ if r.x == 0 || r.gone => RockStatus::Shattered,
                _ if r.breaking => RockStatus::Shattering,
                _ if r.wobbling && r.timer > 0 => RockStatus::Wobbling,
                _ if r.wobbling || r.free => RockStatus::Falling,
                _ => RockStatus::Resting,
            }),
            round,
            layout: if round >= 16 { (round & 3) + 12 } else { round },
            monster_speed: self.speeds.ghost,
            walking,
            digging: walking && !self.digger.in_tunnel,
            depth: if me.y < 0x20 { 0 } else { ((me.y - 8) >> 6) + 1 },
            escaping: self.life.escaping,
            rocks_fallen: p.fallen,
            veggie_name: veggie(round),
            veggie_points: 100 * score::from_digits(&digits),
            veggie_out: self.veggie.out,
            veggie_eaten: self.veggie.eaten,
            veggie_left: if self.veggie.out { 600u16.saturating_sub(p.ripe) } else { 0 },
        }
    }
}

impl Monster {
    /// Ticks until it loses some air.
    pub fn air_timer(&self) -> u8 {
        self.air_timer
    }
}

impl Rock {
    /// Ticks until it falls.
    pub fn timer(&self) -> u8 {
        self.timer
    }
}
