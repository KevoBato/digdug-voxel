//! Credits, turns, and what happens from one round to the next.
use super::*;

/// Ticks from being caught until the next life.
mod end {
    pub const GOES_AWAY: u8 = 0x64;
    pub const FALLS_APART: u8 = 0x50;
    pub const STEPS: [(u8, u8); 3] = [(0x34, 0x15), (0x20, 0x16), (0x14, 0x17)];
    /// One that was crushed has been lying there already.
    pub const CRUSHED: u8 = 0x22;
    pub const PAUSE: u8 = 0x3C;
}
const READY_FOR: u8 = 0x78;

impl World {
    pub(super) fn first_picture(&mut self) {
        self.tiles[..0x3FF].fill(tile::DIRT);
        [0x3ED, 0x3EE, 0x3F7, 0x3F8].into_iter().for_each(|at| self.tiles[at] = 0x10);
        self.next_round();
        self.write_one_up();
        self.write_high_score();
        self.draw_best_score();
    }

    /// The game's own part of a tick, before the digger's.
    pub(super) fn run(&mut self) {
        self.clock = self.clock.wrapping_add(1);
        if std::mem::take(&mut self.veggie.points_due) {
            self.add_points(100 * score::from_digits(&[self.veggie.worth]));
            if !self.demo {
                self.draw_scores();
                if !self.stages.game {
                    self.darken_bar();
                }
            }
        }
        let before = std::mem::replace(&mut self.credits_before, self.controls.credits);
        let credits = self.controls.credits;
        if credits > before && !self.name_due && !self.draw_best && credits < 90 {
            self.sounds.coins = credits - before;
        }
        if credits < before {
            self.playing = true;
            self.turn = 0;
            self.two_players = before - credits > 1;
        } else if !self.playing {
            return if credits == 0 && before == 0 { self.wait_for_coins() } else { self.wait_for_start() };
        } else {
            self.title_on = false;
            if !self.demo && !self.sounding(cue::ROUND_WON) {
                self.play();
            }
        }
        self.finish_tick();
    }

    fn play(&mut self) {
        if !self.stages.game {
            if !self.paused {
                self.clear_for_game();
                self.pause = self.rules.pause;
                self.paused = true;
                if self.pause > 0 {
                    return;
                }
            }
            self.paused = false;
            self.stages.game = true;
            return self.begin_game();
        }
        if !self.stages.ground {
            self.stages.ground = true;
            return self.lay_ground();
        }
        if !self.stages.things {
            self.stages.things = true;
            self.set_level();
            self.backdrop.colours = (self.round().wrapping_sub(1) % 12) >> 2;
            self.place_everyone();
            self.draw_lives();
            self.hide_fire();
            self.plain_backdrop();
            return;
        }
        self.give_spare_lives();
        self.draw_scores();
        if !self.stages.here {
            self.stages.here = true;
            return self.begin_life();
        }
        if self.life.running || self.get_ready() {
            self.life.running = true;
            self.live();
        }
    }

    pub(super) fn plain_backdrop(&mut self) {
        self.backdrop = Backdrop { colours: self.backdrop.colours, ..Default::default() };
    }

    fn clear_for_game(&mut self) {
        self.tiles[0x40..0x3FF].fill(tile::DIRT);
        self.untouched_waiting();
        self.players.iter_mut().for_each(|p| p.score = 0);
    }

    fn begin_game(&mut self) {
        if !self.controls.stick.held {
            self.may_go_on = false;
        }
        self.reset_game();
        let (first, second) = (self.players[0].round, self.players[1].round);
        // Both tunnels are the first round's, or the one to go on with.
        let from = if self.goes_on() { second } else { 1 };
        self.players[0].round = from;
        for p in &mut self.players {
            (p.walk_begun, p.walked) = (false, false);
        }
        self.level = from;
        self.dig_tunnels();
        self.players[0].round = first;
        self.swap_ground();
        for p in &mut self.players {
            p.next_bonus = self.rules.next_bonus;
        }
    }

    fn goes_on(&self) -> bool {
        self.rules.go_on && self.may_go_on
    }

    /// Ground, lives and rounds as they are at the start.
    pub(super) fn reset_game(&mut self) {
        self.untouched_ground();
        self.players.iter_mut().for_each(|p| p.lives = self.rules.lives);
        self.draw_lives();
        let (first, second) = if self.demo {
            (2, 2)
        } else if self.goes_on() {
            (self.players[0].round.saturating_sub(1), self.players[1].round.max(1))
        } else {
            (0, 1)
        };
        (self.players[0].round, self.players[1].round) = (first, second);
        (self.level, self.pace) = (first, first);
        self.hide_fire();
        for p in &mut self.players {
            (p.had_both, p.fallen, p.ripe) = (false, 0, 0);
        }
        self.veggie.points_due = false;
        self.hose.let_go = 0;
    }

    fn lay_ground(&mut self) {
        self.untouched_ground();
        self.lay_round();
        self.hide_fire();
        let p = self.player();
        (p.fallen, p.ripe) = (0, 0);
        let l = &mut self.life;
        (l.rock_fell, l.exit_timer, l.exit_due, l.exit_open, l.running) = (false, 0, false, false, false);
        (l.escaping, l.rock_falling, self.still) = (false, false, false);
        (self.veggie.out, self.veggie.eaten) = (false, false);
        self.hide_veggie();
        self.plain_backdrop();
    }

    pub(super) fn lay_round(&mut self) {
        self.no_monsters();
        self.next_round();
        self.dig_tunnels();
    }

    /// True once it may begin.
    fn get_ready(&mut self) -> bool {
        if !self.life.ready_shown {
            self.show_player();
            self.put_sprites(who::READY, 0x1CC7, 0x1CCD, 3);
            self.life.ready_left = READY_FOR;
            self.life.ready_shown = true;
            if !self.players[self.turn].walked {
                self.ask(cue::START);
            }
            return false;
        }
        if self.sounding(cue::START) {
            return false;
        }
        if self.life.ready_left > 0 {
            if self.life.ready_left == 1 {
                self.clear_words();
            }
            self.life.ready_left -= 1;
            return false;
        }
        self.player().walked = true;
        true
    }

    fn show_player(&mut self) {
        self.put_sprites(who::PLAYER_WORD, 0x130D, 0x1313, 3);
        let code = 0x6A + self.turn as u8;
        self.sprites[who::PLAYER_NUMBER] = Sprite { code, colour: 12, x: 0x89, y: 0x70, flip: 0 };
    }

    fn show_game_over(&mut self) {
        self.put_sprites(who::GAME_OVER, 0x1305, 0x12FD, 4);
    }

    fn clear_words(&mut self) {
        for at in (who::GAME_OVER..who::GAME_OVER + 8).chain(who::READY..who::READY + 3) {
            self.sprites[at] = Sprite { flip: self.sprites[at].flip, ..Default::default() };
        }
    }

    /// A tick of a running round.
    pub(super) fn live(&mut self) {
        if self.life.crushed_flat && !self.demo {
            self.hush(cue::LAST_ONE);
            self.hush(cue::HURRY);
            if self.life.crushed_left == 0 {
                self.life.dying = true;
            } else {
                self.life.crushed_left -= 1;
            }
        }
        if !self.life.begun {
            self.life.begun = true;
            self.clock = 0;
            self.chance = 0;
            (self.digger.step, self.digger.beat) = (0, 0);
        }
        if !self.life.rock_falling && self.life.dying {
            return self.run_end();
        }
        if self.round_is_won() {
            return self.win_round();
        }
        self.plain_backdrop();
        self.write_high_score();
        if !self.demo {
            self.last_round = self.players[0].round;
        }
        self.move_everyone();
        self.sounds.asked[cue::MONSTERS] = u8::from(!self.life.crushed);
        if self.life.crushed {
            self.hide_hose();
        } else {
            self.use_hose();
            self.meet_monsters();
        }
    }

    /// Everyone has a turn every other tick, rocks every fourth.
    fn move_everyone(&mut self) {
        let (rocks, monsters): (&[usize], _) = match self.clock & 3 {
            3 => (&[2, 3], 4..8),
            2 => (&[4, 5], 0..4),
            1 => (&[6], 4..8),
            _ => (&[1], 0..4),
        };
        rocks.iter().for_each(|&n| self.move_rock(n));
        monsters.for_each(|i| self.move_monster(i));
    }

    fn round_is_won(&mut self) -> bool {
        let busy = self.sprites[who::CRUSH_WORTH[0]].y != 0
            || self.sprites[who::WORTH[0]].y != 0
            || matches!(self.sprites[who::DIGGER].code, 8 | 9 | 12 | 13)
            || self.sounding(cue::SPARE_LIFE)
            || !self.demo && self.monsters.iter().any(|m| matches!(m.code, 0x82 | 0x85));
        if busy {
            return false;
        }
        for m in &mut self.monsters {
            if !m.gone {
                return false;
            }
            m.locked = false;
        }
        !self.life.crushed
    }

    fn win_round(&mut self) {
        self.all_quiet();
        self.sprites[who::PUMP].put(0, 0);
        self.hide_hose();
        let l = &mut self.life;
        (l.crushed, l.crushed_flat, l.skip, l.quickest) = (false, false, false, false);
        l.ready_shown = false;
        self.hose.out = false;
        self.ask(cue::ROUND_WON);
        self.stages = Stages { game: true, ..Default::default() };
        let p = self.player();
        p.lives = p.lives.wrapping_add(1);
        if self.turn == 0 {
            let l = &mut self.life;
            (l.burnt, l.few_left, l.warned) = (false, false, false);
        }
    }

    /// It lies there, falls apart, and someone goes on.
    fn run_end(&mut self) {
        self.hush(cue::MONSTERS);
        if self.life.shown {
            return if self.life.timer > 0 { self.life.timer -= 1 } else { self.next_turn() };
        }
        self.life.timer = self.life.timer.wrapping_sub(1);
        let left = self.life.timer;
        match left {
            end::GOES_AWAY => self.everyone_goes(),
            end::FALLS_APART => {
                self.ask(cue::DYING);
                if std::mem::take(&mut self.life.skip) {
                    self.life.timer = end::CRUSHED;
                } else {
                    self.digger.mend_corners = true;
                }
                self.fall_apart(0x14);
            }
            0 if self.demo => self.end_game(),
            0 => {
                self.sprites[who::MARK].put(0, 0);
                let me = &mut self.sprites[who::DIGGER];
                me.code = BLANK;
                me.put(0, 0x50);
                self.life.shown = true;
                self.life.timer = end::PAUSE;
            }
            _ => {
                let Some(&(at, code)) = end::STEPS.iter().find(|(at, _)| *at == left) else { return };
                if at == end::STEPS[0].0 && self.players[self.turn].fallen == 2 {
                    self.player().fallen = 3;
                }
                self.fall_apart(code);
            }
        }
    }

    fn fall_apart(&mut self, code: u8) {
        let sideways = self.digger.way & 2 != 0;
        self.sprites[who::DIGGER].code = code + if sideways { 4 } else { 0 };
        if sideways {
            self.clear_worths();
        }
    }

    fn clear_worths(&mut self) {
        self.sprites[who::CRUSH_WORTH[0]..64].iter_mut().for_each(|s| s.put(0, 0));
    }

    fn everyone_goes(&mut self) {
        let l = &mut self.life;
        if l.crushed_flat {
            (l.crushed, l.crushed_flat, l.quickest, l.skip) = (false, false, false, true);
        }
        (l.burnt, l.few_left, l.warned) = (false, false, false);
        for m in &mut self.monsters {
            (m.flip, m.breathing, m.locked, m.code) = (0, false, false, BLANK);
        }
        self.hide_veggie();
        self.hide_fire();
        self.hide_hose();
        self.sprites[who::PUMP].put(0, 0);
        self.clear_worths();
    }

    fn next_turn(&mut self) {
        let other = &self.players[self.turn ^ 1];
        let alone = !self.two_players && self.turn == 0 || other.out;
        if self.players[self.turn].lives != 0 {
            if !alone {
                self.change_turns();
            }
            return self.begin_again();
        }
        self.player().out = true;
        if alone {
            return self.finish_game();
        }
        if !self.card {
            self.show_player();
            self.show_game_over();
            (self.card, self.card_left) = (true, 0x78);
            (self.name_due, self.name_held) = (true, true);
        } else if self.card_left > 0 {
            self.card_left -= 1;
        } else {
            self.name_held = false;
            if !self.name_due {
                self.clear_words();
                self.change_turns();
                self.begin_again();
            }
        }
    }

    fn begin_again(&mut self) {
        (self.stages.things, self.stages.here) = (false, false);
        let l = &mut self.life;
        (l.dying, l.ready_shown, l.shown) = (false, false, false);
        (l.crushed, l.crushed_flat, l.skip, l.quickest) = (false, false, false, false);
        (self.card, self.over) = (false, false);
        let h = &mut self.hose;
        (h.out, h.hooked, h.pumping, h.popping) = (false, false, false, false);
    }

    fn finish_game(&mut self) {
        if !self.over {
            self.ask(cue::GAME_OVER);
            (self.over, self.over_left) = (true, 0x41);
            (self.name_due, self.name_held) = (true, true);
            (self.title_on, self.demo, self.title_begun) = (false, false, false);
            self.title.step = 0;
            self.title.set_up = false;
        } else if self.over_left > 0 {
            if self.over_left == 0x38 && self.sounding(cue::GAME_OVER) {
                return;
            }
            self.show_game_over();
            self.over_left -= 1;
            self.no_monsters();
        } else {
            self.end_game();
        }
    }

    fn end_game(&mut self) {
        self.name_held = false;
        if self.name_due {
            return;
        }
        self.clear_words();
        self.playing = false;
        self.turn = 0;
        self.stages = Stages::default();
        let l = &mut self.life;
        (l.ready_shown, l.dying, l.shown) = (false, false, false);
        (l.crushed, l.crushed_flat, l.skip, l.quickest) = (false, false, false, false);
        self.hose = Hose { way: self.hose.way, left: self.hose.left, cycle: self.hose.cycle, let_go: self.hose.let_go, who: self.hose.who, ..Default::default() };
        (self.digger.rock_ahead, self.digger.in_tunnel) = (false, false);
        (self.start_shown, self.card, self.over) = (false, false, false);
        for p in &mut self.players {
            (p.out, p.had_bonus) = (false, false);
        }
        self.title.counter = title::OVER;
        self.title.round = self.players[0].round;
        self.may_go_on = true;
        self.offering = false;
    }

    /// Puts what moved into the picture.
    pub(super) fn finish_tick(&mut self) {
        if self.title_on && self.title.step != title::DEMO {
            return;
        }
        self.count_digs();
        self.sprites[who::FIRE].iter_mut().for_each(|s| s.colour = 5);
        if self.name_due {
            return;
        }
        for (s, r) in self.sprites[who::ROCKS..].iter_mut().zip(&self.rocks) {
            s.put(r.x, r.y);
        }
        for (s, m) in self.sprites[who::MONSTERS..].iter_mut().zip(&self.monsters) {
            *s = Sprite { code: m.code, colour: m.colour, x: m.x, y: m.y, flip: m.flip };
        }
    }

    /// The bar at the top on black.
    pub(super) fn darken_bar(&mut self) {
        for t in self.tiles[0x3C0..0x3FF].iter_mut().filter(|t| **t == tile::SURFACE_OPEN) {
            *t = tile::OPEN;
        }
    }

    pub(super) fn lighten_bar(&mut self) {
        for t in self.tiles[0x3C0..0x3FF].iter_mut().filter(|t| **t == tile::OPEN) {
            *t = tile::SURFACE_OPEN;
        }
    }

    /// Both halves of the blinking, so everything is written once.
    pub(super) fn draw_whole_bar(&mut self) {
        self.clock = self.clock & 0xFF00 | 0xFE;
        self.draw_scores();
        self.clock = self.clock & 0xFF00 | 1;
        self.draw_scores();
    }

    fn write_bar_titles(&mut self) {
        self.write_high_score();
        self.write_one_up();
        if self.two_players {
            self.write_two_up();
        }
    }

    fn may_offer(&self) -> bool {
        !self.title_on && self.goes_on()
    }

    fn wait_for_coins(&mut self) {
        if self.may_offer() {
            return self.offer_to_go_on();
        }
        self.may_go_on = false;
        self.title_on = true;
        if self.demo {
            self.write_bar_titles();
            if self.title.step == title::DEMO && self.title.set_up {
                match self.title.counter {
                    title::WAITS => return self.begin_demo(),
                    title::PLAYS => self.live(),
                    _ => {}
                }
            }
        }
        self.finish_tick();
    }

    fn begin_demo(&mut self) {
        let l = &mut self.life;
        (l.rock_fell, l.exit_due, l.exit_open, l.running) = (false, false, false, false);
        self.reset_game();
        self.lay_round();
        self.hide_veggie();
        self.place_everyone();
        self.draw_whole_bar();
        self.lighten_bar();
        self.begin_life();
        self.finish_tick();
    }

    /// "PUSH START"
    fn wait_for_start(&mut self) {
        if self.goes_on() {
            return self.offer_to_go_on();
        }
        self.may_go_on = false;
        self.draw_round(self.last_round);
        self.set_level();
        self.still = false;
        self.hush(cue::EAT);
        self.title_on = false;
        if self.demo {
            return;
        }
        self.write_bar_titles();
        if self.start_shown {
            self.no_monsters();
            self.hide_all_sprites();
            self.stages = Stages::default();
            let start_shown = self.start_shown;
            self.end_flags();
            self.start_shown = start_shown;
            let one = self.controls.credits == 1;
            if one {
                self.write_line(0x12D, 0x306F, 13);
            } else {
                self.write_line(0x12D, 0x307C, 14);
            }
            self.write_credits();
            self.write_bonuses();
        } else {
            self.start_shown = true;
            self.sprites.iter_mut().for_each(|s| *s = Sprite { code: BLANK, colour: BLANK, ..Default::default() });
            self.draw_whole_bar();
            self.darken_bar();
            self.clear_page();
            self.write_line(0x0FA, 0x308A, 17);
            self.write_line(0x19C, 0x309B, 8);
            self.write_bonus_lines();
            self.backdrop.black = true;
        }
    }

    /// Nothing is left of the last game.
    fn end_flags(&mut self) {
        self.playing = false;
        let l = &mut self.life;
        (l.ready_shown, l.dying, l.shown) = (false, false, false);
        let h = &mut self.hose;
        (h.out, h.hooked, h.pumping, h.armed, h.popping) = (false, false, false, false, false);
        (self.digger.rock_ahead, self.digger.in_tunnel) = (false, false);
        (self.card, self.over) = (false, false);
        for p in &mut self.players {
            (p.out, p.had_bonus) = (false, false);
        }
    }

    pub(super) fn hide_all_sprites(&mut self) {
        self.sprites.iter_mut().for_each(|s| *s = Sprite { flip: s.flip, ..Default::default() });
    }

    fn clear_page(&mut self) {
        self.tiles[..0x3C0].fill(tile::DIRT);
        self.show_round();
    }

    fn write_credits(&mut self) {
        for i in 0..6 {
            self.tiles[0x16 + i] = self.tables.main[0x3062 + i];
        }
        let credits = digits(self.controls.credits);
        self.tiles[0x13] = 0x10 + (credits & 15);
        self.tiles[0x14] = if credits >> 4 == 0 { tile::DIRT } else { 0x10 + (credits >> 4) };
    }

    /// How many points a spare life takes.
    fn write_bonus_lines(&mut self) {
        self.write_line(0x0EA, 0x30A3, 17);
        for (n, (at, words)) in [(0x0B1, 0x30B4), (0x0B4, 0x30C8), (0x0B7, 0x30DC)].into_iter().enumerate() {
            if self.rules.bonuses as usize > n {
                self.write_line(at, words, 20);
            }
        }
    }

    fn write_bonuses(&mut self) {
        let shown = self.rules.bonuses as usize;
        let thousands = |points: u32| [(points / 1000 % 10) as u8, (points / 10_000 % 10) as u8];
        let points = [self.rules.first_bonus, self.rules.next_bonus, self.rules.next_bonus];
        for (n, (at, points)) in [0x1B1, 0x1B4, 0x1B7].into_iter().zip(points).enumerate().take(shown) {
            let [ones, tens] = thousands(points);
            self.tiles[at] = 0x50 + ones;
            self.tiles[at + 0x20] = if n == 0 && tens == 0 { tile::DIRT } else { 0x50 + tens };
        }
    }

    /// Going on where the last game ended, for a while.
    fn offer_to_go_on(&mut self) {
        if !self.offering {
            self.offering = true;
            self.offer_left = (0x17, 0x3A);
            self.no_monsters();
            self.hide_all_sprites();
            self.clear_page();
            self.draw_scores();
            self.write_bar_titles();
            self.darken_bar();
            self.backdrop.black = true;
            return;
        }
        self.write_credits();
        let (mut seconds, mut ticks) = self.offer_left;
        ticks += 1;
        if ticks == 60 {
            ticks = 0;
            seconds = seconds.wrapping_sub(1);
            if seconds == 0x0F {
                seconds = 0x09;
            }
            if seconds >= 0x40 {
                self.may_go_on = false;
                return;
            }
            self.tiles[0x1D7] = 0x50 + (seconds & 15);
            self.tiles[0x1F7] = 0x50 + (seconds >> 4);
        }
        self.offer_left = (seconds, ticks);
        for (at, words, long) in [(0x257, 0x1D68, 4), (0x0D4, 0x1D6C, 20), (0x292, 0x1D96, 6), (0x0CE, 0x1D80, 22), (0x06C, 0x1D4F, 25)] {
            self.write_line(at, words, long);
        }
        self.write_line(0x0E6, if ticks < 30 { 0x1DAF } else { 0x1D9C }, 19);
        self.write_starts();
    }

    /// Which buttons start a game with the credits there are.
    fn write_starts(&mut self) {
        let lines = match self.controls.credits {
            0 => [Some((0x12A, 0x1DC2, 15)), None],
            1 => [Some((0x12A, 0x1DC2, 15)), Some((0x130, 0x1DDF, 13))],
            _ => [Some((0x110, 0x1DD1, 14)), Some((0x12A, 0x1DAF, 15))],
        };
        for (at, words, long) in lines.into_iter().flatten() {
            self.write_line(at, words, long);
        }
    }
}
