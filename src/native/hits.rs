//! What the digger dies of.
use super::*;

impl World {
    pub(super) fn meet_monsters(&mut self) {
        let me = self.sprites[who::DIGGER];
        let near = |m: &Monster| {
            u16::from(m.x.abs_diff(me.x)) + u16::from(m.y.abs_diff(me.y)) < 10 && m.up()
        };
        if let Some(i) = self.monsters.iter().position(near) {
            self.life.burnt = false;
            self.die(Some(i));
        }
    }

    pub(super) fn die(&mut self, of: Option<usize>) {
        if self.life.dying {
            return;
        }
        self.life.dying = true;
        self.life.shown = false;
        if let Some(i) = of {
            self.monsters[i].ghost = false;
            self.monsters[i].on_foot();
        }
        self.life.timer = 0xA0;
        self.all_quiet();
        who::WORTH.into_iter().for_each(|at| self.sprites[at].code = BLANK);
        self.ask(cue::CAUGHT);
        self.sprites[who::DIGGER].code = 0x4C + u8::from(self.digger.way & 2 != 0);
    }
}
