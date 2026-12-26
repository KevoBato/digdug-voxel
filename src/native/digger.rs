//! Walking and digging.
use super::*;

const IN_TUNNEL: u8 = 0x50;
const DIGGING: u8 = 0x40;

impl World {
    /// Turns the stick into the way to go.
    fn steer(&mut self) {
        let way = self.orders().way;
        let d = &mut self.digger;
        if way == NOWHERE {
            d.idle = true;
        } else {
            d.was = d.way;
            *d = Digger { way, idle: false, turned: d.was != way, ..*d };
        }
    }

    /// It can only turn where the rows and columns cross.
    fn keep_to_grid(&mut self) {
        let me = self.sprites[who::DIGGER];
        let d = &mut self.digger;
        let fits = match d.way {
            UP | DOWN => in_column(me.x),
            LEFT | RIGHT => in_row(me.y),
            _ => true,
        };
        if !fits {
            (d.way, d.idle, d.turned) = (d.was, false, false);
        } else if !self.demo && d.way != d.was {
            d.beat = 2;
        }
    }

    fn look_for_rock(&mut self) {
        let me = self.sprites[who::DIGGER];
        let (x, y) = match self.digger.way {
            UP => (me.x, me.y.wrapping_sub(16)),
            RIGHT => (me.x.wrapping_add(16), me.y),
            DOWN => (me.x, me.y.wrapping_add(16)),
            LEFT => (me.x.wrapping_sub(16), me.y),
            _ => return,
        };
        self.digger.rock_ahead = self.rocks.iter().any(|r| (r.x, r.y) == (x, y));
    }

    pub(super) fn draw_digger(&mut self) {
        let me = &mut self.sprites[who::DIGGER];
        let (sideways, flip) = match self.digger.way {
            UP => (false, 0),
            DOWN => (false, 1),
            RIGHT => (true, 0),
            LEFT => (true, 2),
            _ => return,
        };
        me.flip = flip;
        me.code = if self.hose.out {
            0x10 + u8::from(sideways)
        } else {
            2 * u8::from(sideways) + 4 * u8::from(self.digger.in_tunnel)
        };
    }

    pub(super) fn walk(&mut self) {
        self.steer();
        self.sprites[who::PUMP].put(0, 0);
        if self.sprites[who::DIGGER].y == SURFACE && self.digger.way == UP {
            (self.digger.way, self.digger.idle, self.digger.turned) = (RIGHT, false, false);
            return self.draw_digger();
        }
        self.digger.speed = if self.digger.in_tunnel { IN_TUNNEL } else { DIGGING };
        self.keep_to_grid();
        self.look_for_rock();
        if self.digger.way == NOWHERE || self.digger.idle {
            return self.draw_digger();
        }
        let d = &mut self.digger;
        let (beat, due) = d.beat.overflowing_sub(d.speed);
        d.beat = beat;
        if !due {
            return;
        }
        let turned = d.turned;
        self.draw_digger();
        if turned {
            return;
        }
        self.digger.step = self.digger.step.wrapping_add(1);
        self.sprites[who::DIGGER].code += self.digger.step & 1;
        if !self.digger.rock_ahead {
            self.step_digger();
        }
    }

    fn step_digger(&mut self) {
        let me = &mut self.sprites[who::DIGGER];
        let (x, y) = match self.digger.way {
            UP => (me.x, me.y.wrapping_sub(2)),
            RIGHT => (me.x.wrapping_add(2), me.y),
            DOWN => (me.x, me.y.wrapping_add(2)),
            LEFT => (me.x.wrapping_sub(2), me.y),
            _ => return,
        };
        if (0x11..=0xE1).contains(&x) && (SURFACE..=0xF0).contains(&y) {
            me.put(x, y);
        }
    }

    /// The tiles under it, towards its front when it goes right or down.
    fn stand(&mut self, way: u8) {
        let me = self.sprites[who::DIGGER];
        let ahead = if matches!(way, UP | LEFT) { 0 } else { 6 };
        self.digger.on = four_tiles(me.x.wrapping_add(ahead), me.y.wrapping_add(ahead));
    }

    pub(super) fn dig(&mut self) {
        let before = self.digger.on[0];
        self.stand(self.digger.way);
        self.digger.in_tunnel = self.digger.on.iter().all(|&at| self.tile(at) != tile::DIRT);
        if self.life.crushed {
            return;
        }
        if self.digger.on[0] != before {
            self.dig_front();
            self.dig_front();
        }
        if self.digger.way & 7 != self.digger.was & 7 {
            self.stand(self.digger.was);
            self.round_corners(self.digger.way);
        }
    }

    /// Opens the two tiles ahead, or joins them to a tunnel that crosses.
    fn dig_front(&mut self) {
        let on = self.digger.on;
        // The ways that cross, and what to dig.
        let (tiles, crossing, dug, vertical) = match self.digger.way {
            UP => ([on[2], on[3]], [8, 9], [3, 2], true),
            DOWN => ([on[0], on[1]], [8, 9], [3, 2], true),
            RIGHT => ([on[0], on[2]], [2, 3], [8, 9], false),
            LEFT => ([on[1], on[3]], [2, 3], [8, 9], false),
            _ => return,
        };
        for (at, dug) in tiles.into_iter().zip(dug) {
            match self.tile(at) {
                t if crossing.contains(&t) => return self.set_tile(at, tile::OPEN),
                tile::OPEN | 0x8C..=0x8F => {}
                tile::SKY if vertical => self.set_tile(at, tile::SURFACE_OPEN),
                tile::SKY => {}
                t => {
                    self.digger.dug |= t == tile::DIRT;
                    self.set_tile(at, dug);
                }
            }
        }
    }

    /// Shapes the end or the bend it leaves behind.
    fn round_corners(&mut self, way: u8) {
        let on = self.digger.on;
        let ends = match way {
            UP => [(on[2], 5), (on[3], 4)],
            RIGHT => [(on[0], 6), (on[2], 7)],
            DOWN => [(on[0], 1), (on[1], 0)],
            LEFT => [(on[1], 10), (on[3], 11)],
            _ => return,
        };
        let turned_back = self.life.dying || self.digger.was & 7 == (self.digger.way + 4) & 7;
        for (at, shape) in ends {
            let t = self.tile(at);
            let shaped = if t == tile::DIRT {
                self.digger.dug = true;
                true
            } else {
                !turned_back && matches!(t, 0 | 1 | 4..=7 | 10 | 11)
            };
            if shaped {
                self.set_tile(at, shape);
            }
        }
    }

    /// Where it died, the tunnel gets an end.
    pub(super) fn mend_corners(&mut self) {
        if std::mem::take(&mut self.digger.mend_corners) {
            let back = match self.digger.way {
                UP => DOWN,
                RIGHT => LEFT,
                DOWN => UP,
                LEFT => RIGHT,
                _ => return,
            };
            self.round_corners(back);
        }
    }

    /// Ten points for every second bit of dirt under the surface.
    pub(super) fn count_digs(&mut self) {
        if !std::mem::take(&mut self.digger.dug) {
            return;
        }
        if self.sprites[who::DIGGER].y < 0x18 {
            self.digger.digs = 0;
        } else {
            self.digger.digs += 1;
            if self.digger.digs == 2 {
                self.digger.digs = 0;
                self.add_worth(0);
            }
        }
    }
}
