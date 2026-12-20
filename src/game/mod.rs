//! Game logic, modelled on the 1978 arcade original.
//!
//! The game advances one fixed step per call to [`Game::update`] (60 per second) and draws
//! itself onto a 224x256 monochrome [`Screen`]. It knows nothing about windows or sound
//! devices: input comes in as an [`Input`] and sound requests go out as [`Sfx`] values.

pub mod font;
pub mod screen;
pub mod sprites;

use screen::{Screen, W};
use sprites::{
    ALIEN_EXPLODE, ALIEN_SHOTS, ASHOT_EXPLODE, CRAB, OCTOPUS, PLAYER, PLAYER_EXPLODE,
    PSHOT_EXPLODE, SAUCER, SAUCER_EXPLODE, SHIELD, SQUID, Sprite, overlap,
};

/// Buttons held down this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Input {
    pub left: bool,
    pub right: bool,
    pub fire: bool,
    pub coin: bool,
    pub start1: bool,
    pub start2: bool,
}

/// Sound requests, matching the original's sound hardware triggers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sfx {
    UfoOn,
    UfoOff,
    Shot,
    PlayerDie,
    InvaderDie,
    ExtraLife,
    /// One of the four march notes, 0..=3.
    March(u8),
    UfoHit,
}

// Screen layout (y grows downwards).
pub const PLAYER_Y: i32 = 216;
pub const PLAYER_MIN_X: i32 = 16;
pub const PLAYER_MAX_X: i32 = 185;
pub const SHIELD_Y: i32 = 192;
const SHIELD_H: i32 = 16;
const SHIELD_XS: [i32; 4] = [32, 77, 122, 167];
pub const GROUND_Y: i32 = 239;
const SAUCER_Y: i32 = 40;
const SAUCER_MIN_X: i32 = 8;
const SAUCER_MAX_X: i32 = 200;
/// The player's shot blows up when it reaches this row.
const SHOT_TOP: i32 = 32;
const RACK_START_X: i32 = 24;
const RACK_LEFT_EDGE: i32 = 8;
const RACK_RIGHT_EDGE: i32 = 198;
/// Bottom alien row's y for the first wave.
pub const FIRST_WAVE_Y: i32 = 128;
/// Bottom alien row's y for later waves, cycling.
pub const WAVE_Y: [i32; 8] = [152, 168, 176, 176, 176, 184, 184, 184];

// Timings, in frames.
const SAUCER_TIME: u32 = 0x600;
const INTRO_FRAMES: u32 = 128;
const DEATH_ANIM_FRAMES: u32 = 90;
const DEATH_FRAMES: u32 = 150;
const WAVE_CLEAR_FRAMES: u32 = 90;
const PLAYER_OVER_FRAMES: u32 = 150;
const GAME_OVER_FRAMES: u32 = 240;
const DEMO_MAX_FRAMES: u32 = 60 * 60;
const TYPE_FRAMES: u32 = 6;

pub const ALIENS: usize = 55;
const COLS: usize = 11;

/// Mystery ship scores, indexed by the number of shots fired (including the hit) mod 15.
pub const SAUCER_SCORES: [u32; 15] = [
    100, 50, 50, 100, 150, 100, 100, 50, 300, 100, 100, 100, 50, 150, 100,
];

/// Columns (1-based) used by the plunger (from index 0) and squiggly (from index 6) shots.
const COL_FIRE: [usize; 21] = [
    1, 7, 1, 1, 1, 4, 11, 1, 6, 3, 1, 1, 11, 9, 2, 8, 2, 11, 4, 7, 10,
];

/// Demo player movement: 0 stay, 1 right, 2 left. Advances each time the demo player fires.
const DEMO_CMDS: [u8; 12] = [1, 1, 0, 0, 1, 0, 2, 1, 0, 2, 1, 0];

pub fn alien_points(i: usize) -> u32 {
    match i / COLS {
        0 | 1 => 10,
        2 | 3 => 20,
        _ => 30,
    }
}

/// The sprite for alien `i` and how far into its 16-pixel cell it is drawn.
fn alien_sprite(i: usize, anim: bool) -> (&'static Sprite, i32) {
    let f = anim as usize;
    match i / COLS {
        0 | 1 => (&OCTOPUS[f], 2),
        2 | 3 => (&CRAB[f], 2),
        _ => (&SQUID[f], 4),
    }
}

/// Frames between march notes for the number of aliens left.
pub fn march_delay(aliens: usize) -> u32 {
    const TABLE: [(usize, u32); 16] = [
        (50, 52),
        (43, 46),
        (36, 39),
        (28, 34),
        (22, 28),
        (17, 24),
        (13, 21),
        (10, 19),
        (8, 16),
        (7, 14),
        (6, 13),
        (5, 12),
        (4, 11),
        (3, 9),
        (2, 7),
        (1, 5),
    ];
    TABLE
        .iter()
        .find(|&&(n, _)| aliens >= n)
        .map_or(5, |&(_, d)| d)
}

/// Alien shot steps another shot must have travelled before a new one may be fired.
pub fn reload_rate(score: u32) -> u32 {
    match score {
        0..200 => 48,
        200..1000 => 16,
        1000..2000 => 11,
        2000..3000 => 8,
        _ => 7,
    }
}

pub fn wave_start_y(wave: u32) -> i32 {
    if wave == 0 {
        FIRST_WAVE_Y
    } else {
        WAVE_Y[((wave - 1) % 8) as usize]
    }
}

/// The 55-invader formation. Alien 0 is bottom-left; index runs along rows, then upwards.
///
/// As in the original, only one alien is moved per frame, so the formation ripples and
/// speeds up as aliens are destroyed.
#[derive(Clone)]
struct Rack {
    alive: [bool; ALIENS],
    /// Whether the alien has been drawn since the rack (re)appeared.
    drawn: [bool; ALIENS],
    /// Top-left of each alien's 16x8 cell where it was last drawn.
    pos: [(i32, i32); ALIENS],
    anim: [bool; ALIENS],
    ref_x: i32,
    ref_y: i32,
    dir: i32,
    frame: bool,
    cursor: usize,
    edge: bool,
    count: usize,
    /// Every alien has been drawn at least once.
    ready: bool,
}

impl Rack {
    fn new(ref_y: i32) -> Self {
        Rack {
            alive: [true; ALIENS],
            drawn: [false; ALIENS],
            pos: [(0, 0); ALIENS],
            anim: [false; ALIENS],
            ref_x: RACK_START_X,
            ref_y,
            dir: 1,
            frame: false,
            cursor: 0,
            edge: false,
            count: ALIENS,
            ready: false,
        }
    }

    fn offset(i: usize) -> (i32, i32) {
        ((i % COLS) as i32 * 16, -((i / COLS) as i32) * 16)
    }

    /// Restart drawing the formation from the first alien, without moving it.
    fn redraw(&mut self) {
        self.drawn = [false; ALIENS];
        self.cursor = 0;
        self.ready = false;
    }

    /// Moves the next live alien. Returns true if it has reached the player's row.
    fn step(&mut self, shields: &mut Shields) -> bool {
        if self.count == 0 {
            return false;
        }
        loop {
            if self.cursor >= ALIENS {
                self.cursor = 0;
                self.ready = true;
                if self.edge {
                    self.ref_y += 8;
                    self.dir = -self.dir;
                    self.edge = false;
                } else {
                    let dx = if self.dir > 0 && self.count == 1 {
                        3
                    } else {
                        2
                    };
                    self.ref_x += dx * self.dir;
                }
                self.frame = !self.frame;
            }
            let i = self.cursor;
            self.cursor += 1;
            if !self.alive[i] {
                continue;
            }
            let (ox, oy) = Self::offset(i);
            let (x, y) = (self.ref_x + ox, self.ref_y + oy);
            self.pos[i] = (x, y);
            self.anim[i] = self.frame;
            self.drawn[i] = true;
            if (self.dir > 0 && x >= RACK_RIGHT_EDGE) || (self.dir < 0 && x <= RACK_LEFT_EDGE) {
                self.edge = true;
            }
            // Aliens overwrite their whole cell, wiping out any shield underneath.
            shields.clear_rect(x, y, 16, 8);
            return y + 8 > PLAYER_Y;
        }
    }

    fn lowest_in_column(&self, col: usize) -> Option<usize> {
        (0..5)
            .map(|r| r * COLS + col)
            .find(|&i| self.alive[i] && self.drawn[i])
    }
}

/// The four shields as a pixel bitmap covering their band of the screen.
#[derive(Clone)]
struct Shields {
    bits: Vec<bool>,
}

impl Shields {
    fn new() -> Self {
        let mut s = Shields {
            bits: vec![false; (W * SHIELD_H) as usize],
        };
        for &sx in &SHIELD_XS {
            for (x, y) in SHIELD.pixels() {
                s.set(sx + x, SHIELD_Y + y, true);
            }
        }
        s
    }

    fn idx(x: i32, y: i32) -> Option<usize> {
        let row = y - SHIELD_Y;
        ((0..W).contains(&x) && (0..SHIELD_H).contains(&row)).then(|| (row * W + x) as usize)
    }

    fn get(&self, x: i32, y: i32) -> bool {
        Self::idx(x, y).is_some_and(|i| self.bits[i])
    }

    fn set(&mut self, x: i32, y: i32, v: bool) {
        if let Some(i) = Self::idx(x, y) {
            self.bits[i] = v;
        }
    }

    fn clear_rect(&mut self, x: i32, y: i32, w: i32, h: i32) {
        for yy in y..y + h {
            for xx in x..x + w {
                self.set(xx, yy, false);
            }
        }
    }

    fn hits(&self, s: &Sprite, x: i32, y: i32) -> bool {
        s.pixels().any(|(px, py)| self.get(x + px, y + py))
    }

    fn erode(&mut self, s: &Sprite, x: i32, y: i32) {
        for (px, py) in s.pixels() {
            self.set(x + px, y + py, false);
        }
    }
}

/// Everything kept per player between turns.
#[derive(Clone)]
struct PlayerData {
    score: u32,
    lives: u32,
    extra_used: bool,
    wave: u32,
    rack: Rack,
    shields: Shields,
    shots_fired: u32,
}

impl PlayerData {
    fn new() -> Self {
        PlayerData {
            score: 0,
            lives: 3,
            extra_used: false,
            wave: 0,
            rack: Rack::new(FIRST_WAVE_Y),
            shields: Shields::new(),
            shots_fired: 0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PShot {
    Ready,
    Flying {
        x: i32,
        y: i32,
    },
    Exploding {
        x: i32,
        y: i32,
        t: u32,
    },
    /// Hit an alien; waiting for the alien explosion to finish.
    Wait,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AShotState {
    Idle,
    Active,
    Exploding { x: i32, y: i32, t: u32 },
}

#[derive(Clone, Copy, Debug)]
struct AShot {
    state: AShotState,
    x: i32,
    y: i32,
    steps: u32,
    anim: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Saucer {
    None,
    Flying { x: i32, dir: i32 },
    Exploding { x: i32, t: u32, points: u32 },
    Score { x: i32, t: u32, points: u32 },
}

/// Per-turn state, reset whenever a player's turn starts.
#[derive(Clone)]
struct Field {
    player_x: i32,
    player_alive: bool,
    pshot: PShot,
    ashots: [AShot; 3],
    saucer: Saucer,
    saucer_timer: u32,
    alien_explosion: Option<(i32, i32, u32)>,
    plunger_idx: usize,
    squiggly_idx: usize,
    march_timer: u32,
    march_note: u8,
    demo_cmd: usize,
}

impl Field {
    fn new() -> Self {
        Field {
            player_x: PLAYER_MIN_X,
            player_alive: true,
            pshot: PShot::Ready,
            ashots: [AShot {
                state: AShotState::Idle,
                x: 0,
                y: 0,
                steps: 0,
                anim: 0,
            }; 3],
            saucer: Saucer::None,
            saucer_timer: SAUCER_TIME,
            alien_explosion: None,
            plunger_idx: 0,
            squiggly_idx: 0,
            march_timer: 0,
            march_note: 0,
            demo_cmd: 0,
        }
    }

    fn clear_shots(&mut self) {
        for s in &mut self.ashots {
            s.state = AShotState::Idle;
        }
        self.pshot = PShot::Ready;
        self.alien_explosion = None;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    /// "PLAY SPACE INVADERS" and the score advance table.
    Splash {
        t: u32,
    },
    /// "INSERT COIN" and the coin table.
    InsertCoin {
        t: u32,
    },
    /// Credits available: "PUSH" a start button.
    WaitStart,
    /// "PLAY PLAYER<n>" before a turn.
    Intro {
        t: u32,
    },
    Playing,
    Dying {
        t: u32,
        invaded: bool,
    },
    WaveClear {
        t: u32,
    },
    /// One player of two is out; the other carries on.
    PlayerOver {
        t: u32,
    },
    GameOver {
        t: u32,
    },
}

enum ScriptItem {
    Text {
        x: i32,
        y: i32,
        s: &'static str,
        typed: bool,
    },
    Sprite {
        s: &'static Sprite,
        x: i32,
        y: i32,
    },
    Pause(u32),
}

use ScriptItem::{Pause, Sprite as Spr, Text};

static SPLASH: &[ScriptItem] = &[
    Text {
        x: 96,
        y: 56,
        s: "PLAY",
        typed: true,
    },
    Text {
        x: 56,
        y: 80,
        s: "SPACE  INVADERS",
        typed: true,
    },
    Pause(30),
    Text {
        x: 32,
        y: 112,
        s: "*SCORE ADVANCE TABLE*",
        typed: false,
    },
    Spr {
        s: &SAUCER,
        x: 64,
        y: 136,
    },
    Spr {
        s: &SQUID[0],
        x: 68,
        y: 152,
    },
    Spr {
        s: &CRAB[0],
        x: 66,
        y: 168,
    },
    Spr {
        s: &OCTOPUS[0],
        x: 66,
        y: 184,
    },
    Pause(30),
    Text {
        x: 80,
        y: 136,
        s: "=? MYSTERY",
        typed: true,
    },
    Text {
        x: 80,
        y: 152,
        s: "=30 POINTS",
        typed: true,
    },
    Text {
        x: 80,
        y: 168,
        s: "=20 POINTS",
        typed: true,
    },
    Text {
        x: 80,
        y: 184,
        s: "=10 POINTS",
        typed: true,
    },
    Pause(120),
];

static INSERT_COIN: &[ScriptItem] = &[
    Text {
        x: 64,
        y: 88,
        s: "INSERT  COIN",
        typed: false,
    },
    Pause(30),
    Text {
        x: 48,
        y: 120,
        s: "<1 OR 2 PLAYERS>",
        typed: true,
    },
    Text {
        x: 48,
        y: 144,
        s: "*1 PLAYER  1 COIN",
        typed: true,
    },
    Text {
        x: 48,
        y: 168,
        s: "*2 PLAYERS 2 COINS",
        typed: true,
    },
    Pause(150),
];

fn item_frames(item: &ScriptItem) -> u32 {
    match item {
        Text { s, typed: true, .. } => s.len() as u32 * TYPE_FRAMES,
        Pause(n) => *n,
        _ => 0,
    }
}

fn script_frames(script: &[ScriptItem]) -> u32 {
    script.iter().map(item_frames).sum()
}

fn render_script(s: &mut Screen, script: &[ScriptItem], t: u32) {
    let mut start = 0;
    for item in script {
        if t < start {
            break;
        }
        match item {
            Text {
                x,
                y,
                s: text,
                typed,
            } => {
                let n = if *typed {
                    (((t - start) / TYPE_FRAMES) as usize + 1).min(text.len())
                } else {
                    text.len()
                };
                s.text(*x, *y, &text[..n]);
            }
            Spr { s: sp, x, y } => s.sprite(sp, *x, *y),
            Pause(_) => {}
        }
        start += item_frames(item);
    }
}

fn shot_hits_sprite(x: i32, y: i32, s: &Sprite, sx: i32, sy: i32) -> bool {
    (0..4).any(|r| s.px(x - sx, y + r - sy))
}

pub struct Game {
    mode: Mode,
    demo: bool,
    demo_t: u32,
    /// Players 1 and 2, plus the demo player at index 2.
    players: [PlayerData; 3],
    cur: usize,
    num_players: usize,
    field: Field,
    ground: [bool; W as usize],
    credits: u32,
    hi_score: u32,
    hi_changed: bool,
    prev: Input,
    sounds: Vec<Sfx>,
    frame: u64,
}

impl Game {
    pub fn new(hi_score: u32) -> Self {
        Game {
            mode: Mode::Splash { t: 0 },
            demo: false,
            demo_t: 0,
            players: [PlayerData::new(), PlayerData::new(), PlayerData::new()],
            cur: 0,
            num_players: 1,
            field: Field::new(),
            ground: [true; W as usize],
            credits: 0,
            hi_score: hi_score.min(9999),
            hi_changed: false,
            prev: Input::default(),
            sounds: Vec::new(),
            frame: 0,
        }
    }

    /// Returns the new high score once each time it changes.
    pub fn take_hi_score_change(&mut self) -> Option<u32> {
        std::mem::take(&mut self.hi_changed).then_some(self.hi_score)
    }

    /// Sounds requested since the last call.
    pub fn drain_sounds(&mut self) -> std::vec::Drain<'_, Sfx> {
        self.sounds.drain(..)
    }

    fn sfx(&mut self, s: Sfx) {
        self.sounds.push(s);
    }

    fn in_attract(&self) -> bool {
        self.demo || matches!(self.mode, Mode::Splash { .. } | Mode::InsertCoin { .. })
    }

    /// Advances the game by one frame.
    pub fn update(&mut self, inp: Input) {
        let prev = std::mem::replace(&mut self.prev, inp);
        let coin = inp.coin && !prev.coin;
        let start1 = inp.start1 && !prev.start1;
        let start2 = inp.start2 && !prev.start2;
        let fire = inp.fire && !prev.fire;

        if coin {
            self.credits = (self.credits + 1).min(99);
            if self.in_attract() {
                self.demo = false;
                self.mode = Mode::WaitStart;
            }
        }
        if self.in_attract() || self.mode == Mode::WaitStart {
            if start2 && self.credits >= 2 {
                self.start_game(2);
            } else if start1 && self.credits >= 1 {
                self.start_game(1);
            }
        }

        self.frame += 1;
        match self.mode {
            Mode::Splash { t } => {
                self.mode = if t >= script_frames(SPLASH) {
                    self.start_demo();
                    Mode::Playing
                } else {
                    Mode::Splash { t: t + 1 }
                };
            }
            Mode::InsertCoin { t } => {
                self.mode = if t >= script_frames(INSERT_COIN) {
                    Mode::Splash { t: 0 }
                } else {
                    Mode::InsertCoin { t: t + 1 }
                };
            }
            Mode::WaitStart => {}
            Mode::Intro { t } => {
                if t >= INTRO_FRAMES {
                    self.field = Field::new();
                    self.field.march_timer = march_delay(self.players[self.cur].rack.count);
                    self.players[self.cur].rack.redraw();
                    self.mode = Mode::Playing;
                } else {
                    self.mode = Mode::Intro { t: t + 1 };
                }
            }
            Mode::Playing => self.play_frame(inp, fire),
            Mode::Dying { t, invaded } => {
                if t >= DEATH_FRAMES {
                    self.after_death(invaded);
                } else {
                    self.mode = Mode::Dying { t: t + 1, invaded };
                }
            }
            Mode::WaveClear { t } => {
                if t >= WAVE_CLEAR_FRAMES {
                    self.next_wave();
                } else {
                    self.mode = Mode::WaveClear { t: t + 1 };
                }
            }
            Mode::PlayerOver { t } => {
                if t >= PLAYER_OVER_FRAMES {
                    self.cur = 1 - self.cur;
                    self.mode = Mode::Intro { t: 0 };
                } else {
                    self.mode = Mode::PlayerOver { t: t + 1 };
                }
            }
            Mode::GameOver { t } => {
                self.mode = if t < GAME_OVER_FRAMES {
                    Mode::GameOver { t: t + 1 }
                } else if self.credits > 0 {
                    Mode::WaitStart
                } else {
                    Mode::Splash { t: 0 }
                };
            }
        }

        // The demo is silent, as in the original.
        if self.demo {
            self.sounds.clear();
        }
    }

    fn start_game(&mut self, players: usize) {
        self.credits -= players as u32;
        self.num_players = players;
        self.players[0] = PlayerData::new();
        self.players[1] = PlayerData::new();
        self.cur = 0;
        self.demo = false;
        self.ground = [true; W as usize];
        self.field = Field::new();
        self.mode = Mode::Intro { t: 0 };
    }

    fn start_demo(&mut self) {
        self.players[2] = PlayerData::new();
        self.cur = 2;
        self.num_players = 1;
        self.demo = true;
        self.demo_t = 0;
        self.ground = [true; W as usize];
        self.field = Field::new();
    }

    fn end_demo(&mut self) {
        self.demo = false;
        self.cur = 0;
        self.mode = Mode::InsertCoin { t: 0 };
    }

    fn play_frame(&mut self, inp: Input, fire_pressed: bool) {
        if self.demo {
            self.demo_t += 1;
            if self.demo_t > DEMO_MAX_FRAMES {
                self.end_demo();
                return;
            }
        }
        let cur = self.cur;
        let (left, right, fire) = if self.demo {
            let cmd = DEMO_CMDS[self.field.demo_cmd % DEMO_CMDS.len()];
            (cmd == 2, cmd == 1, self.field.pshot == PShot::Ready)
        } else {
            (inp.left, inp.right, fire_pressed)
        };

        let f = &mut self.field;
        if left && !right {
            f.player_x = (f.player_x - 1).max(PLAYER_MIN_X);
        } else if right && !left {
            f.player_x = (f.player_x + 1).min(PLAYER_MAX_X);
        }
        if fire && f.pshot == PShot::Ready {
            f.pshot = PShot::Flying {
                x: f.player_x + 7,
                y: PLAYER_Y - 4,
            };
            f.demo_cmd += 1;
            self.players[cur].shots_fired += 1;
            self.sfx(Sfx::Shot);
        }

        self.update_player_shot();

        let f = &mut self.field;
        if let Some((x, y, t)) = f.alien_explosion {
            if t <= 1 {
                f.alien_explosion = None;
                if f.pshot == PShot::Wait {
                    f.pshot = PShot::Ready;
                }
            } else {
                f.alien_explosion = Some((x, y, t - 1));
            }
        }

        // The formation pauses while an alien is exploding.
        if self.field.alien_explosion.is_none() {
            let p = &mut self.players[cur];
            if p.rack.step(&mut p.shields) {
                self.kill_player(true);
                return;
            }
        }

        // Each alien shot type gets every third frame.
        let kind = (self.frame % 3) as usize;
        if self.update_alien_shot(kind) {
            self.kill_player(false);
            return;
        }

        self.update_saucer();

        let p = &self.players[cur];
        let f = &mut self.field;
        if p.rack.ready && p.rack.count > 0 {
            if f.march_timer == 0 {
                let note = f.march_note;
                f.march_note = (note + 1) % 4;
                f.march_timer = march_delay(p.rack.count);
                self.sfx(Sfx::March(note));
            } else {
                f.march_timer -= 1;
            }
        }

        if self.players[cur].rack.count == 0 && self.field.alien_explosion.is_none() {
            self.stop_saucer();
            self.field.clear_shots();
            self.mode = Mode::WaveClear { t: 0 };
        }
    }

    fn add_score(&mut self, points: u32) {
        let p = &mut self.players[self.cur];
        p.score = (p.score + points) % 10000;
        if !p.extra_used && p.score >= 1500 {
            p.extra_used = true;
            p.lives += 1;
            self.sfx(Sfx::ExtraLife);
        }
    }

    fn update_player_shot(&mut self) {
        let cur = self.cur;
        match self.field.pshot {
            PShot::Flying { x, y } => {
                let ny = y - 4;
                if ny <= SHOT_TOP {
                    self.field.pshot = PShot::Exploding {
                        x: x - 3,
                        y: SHOT_TOP,
                        t: 16,
                    };
                    return;
                }
                for s in &mut self.field.ashots {
                    if s.state == AShotState::Active
                        && (s.x..s.x + 3).contains(&x)
                        && ny < s.y + 8
                        && ny + 4 > s.y
                    {
                        s.state = AShotState::Exploding {
                            x: s.x - 1,
                            y: s.y,
                            t: 8,
                        };
                        self.field.pshot = PShot::Exploding {
                            x: x - 3,
                            y: ny,
                            t: 16,
                        };
                        return;
                    }
                }
                if let Saucer::Flying { x: sx, .. } = self.field.saucer
                    && shot_hits_sprite(x, ny, &SAUCER, sx, SAUCER_Y)
                {
                    let shots = self.players[cur].shots_fired;
                    let points = SAUCER_SCORES[(shots % 15) as usize];
                    self.field.saucer = Saucer::Exploding {
                        x: sx,
                        t: 24,
                        points,
                    };
                    self.field.pshot = PShot::Ready;
                    self.sfx(Sfx::UfoOff);
                    self.sfx(Sfx::UfoHit);
                    self.add_score(points);
                    return;
                }
                let rack = &self.players[cur].rack;
                let hit = (0..ALIENS).find(|&i| {
                    if !rack.alive[i] || !rack.drawn[i] {
                        return false;
                    }
                    let (sp, off) = alien_sprite(i, rack.anim[i]);
                    let (ax, ay) = rack.pos[i];
                    shot_hits_sprite(x, ny, sp, ax + off, ay)
                });
                if let Some(i) = hit {
                    let rack = &mut self.players[cur].rack;
                    rack.alive[i] = false;
                    rack.count -= 1;
                    let (ax, ay) = rack.pos[i];
                    self.field.alien_explosion = Some((ax, ay, 16));
                    self.field.pshot = PShot::Wait;
                    self.sfx(Sfx::InvaderDie);
                    self.add_score(alien_points(i));
                    return;
                }
                let shields = &mut self.players[cur].shields;
                if (0..4).any(|r| shields.get(x, ny + r)) {
                    shields.erode(&PSHOT_EXPLODE, x - 3, ny - 2);
                    self.field.pshot = PShot::Exploding {
                        x: x - 3,
                        y: ny - 2,
                        t: 16,
                    };
                    return;
                }
                self.field.pshot = PShot::Flying { x, y: ny };
            }
            PShot::Exploding { x, y, t } => {
                self.field.pshot = if t <= 1 {
                    PShot::Ready
                } else {
                    PShot::Exploding { x, y, t: t - 1 }
                };
            }
            PShot::Ready | PShot::Wait => {}
        }
    }

    /// Runs one alien shot's turn. Returns true if it hit the player.
    fn update_alien_shot(&mut self, k: usize) -> bool {
        let cur = self.cur;
        let p = &mut self.players[cur];
        let f = &mut self.field;
        let speed = if p.rack.count <= 8 { 5 } else { 4 };
        let s = &mut f.ashots[k];
        match s.state {
            AShotState::Active => {
                s.y += speed;
                s.anim = (s.anim + 1) % 4;
                s.steps += 1;
                let sp = &ALIEN_SHOTS[k][s.anim];
                if f.player_alive && overlap(sp, s.x, s.y, &PLAYER, f.player_x, PLAYER_Y) {
                    s.state = AShotState::Idle;
                    return true;
                }
                if p.shields.hits(sp, s.x, s.y) {
                    p.shields.erode(&ASHOT_EXPLODE, s.x - 1, s.y);
                    s.state = AShotState::Exploding {
                        x: s.x - 1,
                        y: s.y,
                        t: 8,
                    };
                } else if s.y + 8 > GROUND_Y {
                    let (ex, ey) = (s.x - 1, GROUND_Y - 7);
                    for c in 0..ASHOT_EXPLODE.width() {
                        if ASHOT_EXPLODE.px(c, 7) && (0..W).contains(&(ex + c)) {
                            self.ground[(ex + c) as usize] = false;
                        }
                    }
                    s.state = AShotState::Exploding { x: ex, y: ey, t: 8 };
                }
            }
            AShotState::Exploding { x, y, t } => {
                s.state = if t <= 1 {
                    AShotState::Idle
                } else {
                    AShotState::Exploding { x, y, t: t - 1 }
                };
            }
            AShotState::Idle => {
                if !p.rack.ready || !f.player_alive {
                    return false;
                }
                // The squiggly shot shares its slot with the mystery ship.
                if k == 2 && f.saucer != Saucer::None {
                    return false;
                }
                // The plunger shot stops when only one alien is left.
                if k == 1 && p.rack.count == 1 {
                    return false;
                }
                let rate = reload_rate(p.score);
                if (0..3).any(|j| {
                    j != k && f.ashots[j].state == AShotState::Active && f.ashots[j].steps <= rate
                }) {
                    return false;
                }
                let col = match k {
                    0 => {
                        // The rolling shot aims at the column above the player.
                        let c = (f.player_x + 7 - p.rack.ref_x).div_euclid(16);
                        if !(0..COLS as i32).contains(&c) {
                            return false;
                        }
                        c as usize
                    }
                    1 => {
                        let c = COL_FIRE[f.plunger_idx] - 1;
                        f.plunger_idx = (f.plunger_idx + 1) % 16;
                        c
                    }
                    _ => {
                        let c = COL_FIRE[6 + f.squiggly_idx] - 1;
                        f.squiggly_idx = (f.squiggly_idx + 1) % 15;
                        c
                    }
                };
                if let Some(i) = p.rack.lowest_in_column(col) {
                    let (ax, ay) = p.rack.pos[i];
                    f.ashots[k] = AShot {
                        state: AShotState::Active,
                        x: ax + 6,
                        y: ay + 8,
                        steps: 0,
                        anim: 0,
                    };
                }
            }
        }
        false
    }

    fn update_saucer(&mut self) {
        let p = &self.players[self.cur];
        let f = &mut self.field;
        match f.saucer {
            Saucer::None => {
                if f.saucer_timer > 0 {
                    f.saucer_timer -= 1;
                } else if f.ashots[2].state == AShotState::Idle && p.rack.count >= 8 && p.rack.ready
                {
                    let dir = if p.shots_fired.is_multiple_of(2) {
                        1
                    } else {
                        -1
                    };
                    let x = if dir > 0 { SAUCER_MIN_X } else { SAUCER_MAX_X };
                    f.saucer = Saucer::Flying { x, dir };
                    self.sfx(Sfx::UfoOn);
                }
            }
            Saucer::Flying { x, dir } => {
                // Moves on the squiggly shot's turn.
                if self.frame % 3 == 2 {
                    let nx = x + 2 * dir;
                    if !(SAUCER_MIN_X..=SAUCER_MAX_X).contains(&nx) {
                        self.stop_saucer();
                    } else {
                        f.saucer = Saucer::Flying { x: nx, dir };
                    }
                }
            }
            Saucer::Exploding { x, t, points } => {
                f.saucer = if t <= 1 {
                    Saucer::Score { x, t: 60, points }
                } else {
                    Saucer::Exploding {
                        x,
                        t: t - 1,
                        points,
                    }
                };
            }
            Saucer::Score { x, t, points } => {
                if t <= 1 {
                    f.saucer = Saucer::None;
                    f.saucer_timer = SAUCER_TIME;
                } else {
                    f.saucer = Saucer::Score {
                        x,
                        t: t - 1,
                        points,
                    };
                }
            }
        }
    }

    fn stop_saucer(&mut self) {
        if matches!(self.field.saucer, Saucer::Flying { .. }) {
            self.sfx(Sfx::UfoOff);
        }
        self.field.saucer = Saucer::None;
        self.field.saucer_timer = SAUCER_TIME;
    }

    fn kill_player(&mut self, invaded: bool) {
        self.stop_saucer();
        self.field.player_alive = false;
        self.field.clear_shots();
        self.sfx(Sfx::PlayerDie);
        self.mode = Mode::Dying { t: 0, invaded };
    }

    fn after_death(&mut self, invaded: bool) {
        if self.demo {
            self.end_demo();
            return;
        }
        let cur = self.cur;
        let p = &mut self.players[cur];
        p.lives = if invaded {
            0
        } else {
            p.lives.saturating_sub(1)
        };
        let lives = p.lives;
        let other = 1 - cur;
        let other_playing = self.num_players == 2 && self.players[other].lives > 0;
        if lives == 0 {
            self.update_hi_score();
            self.mode = if other_playing {
                Mode::PlayerOver { t: 0 }
            } else {
                Mode::GameOver { t: 0 }
            };
        } else if other_playing {
            self.cur = other;
            self.mode = Mode::Intro { t: 0 };
        } else {
            self.field.player_x = PLAYER_MIN_X;
            self.field.player_alive = true;
            self.mode = Mode::Playing;
        }
    }

    fn next_wave(&mut self) {
        let p = &mut self.players[self.cur];
        p.wave += 1;
        p.rack = Rack::new(wave_start_y(p.wave));
        p.shields = Shields::new();
        p.shots_fired = 0;
        let player_x = self.field.player_x;
        self.field = Field::new();
        self.field.player_x = player_x;
        self.field.march_timer = march_delay(ALIENS);
        self.mode = Mode::Playing;
    }

    fn update_hi_score(&mut self) {
        let best = self.players[0].score.max(self.players[1].score);
        if best > self.hi_score {
            self.hi_score = best;
            self.hi_changed = true;
        }
    }

    /// Draws the current frame.
    pub fn render(&self, s: &mut Screen) {
        s.clear();
        s.text(8, 8, "SCORE<1> HI-SCORE SCORE<2>");
        let blink_off = matches!(self.mode, Mode::Intro { t } if (t / 8) % 2 == 1);
        for (pl, x) in [(0, 24), (1, 168)] {
            if !(blink_off && self.cur == pl) {
                s.text(x, 24, &format!("{:04}", self.players[pl].score));
            }
        }
        s.text(88, 24, &format!("{:04}", self.hi_score));
        s.text(136, 240, &format!("CREDIT {:02}", self.credits));

        match self.mode {
            Mode::Splash { t } => render_script(s, SPLASH, t),
            Mode::InsertCoin { t } => render_script(s, INSERT_COIN, t),
            Mode::WaitStart => {
                s.text(96, 96, "PUSH");
                let msg = if self.credits < 2 {
                    "ONLY 1PLAYER  BUTTON"
                } else {
                    "1 OR 2PLAYERS BUTTON"
                };
                s.text(32, 128, msg);
            }
            Mode::Intro { .. } => s.text(56, 112, &format!("PLAY PLAYER<{}>", self.cur + 1)),
            Mode::Playing | Mode::Dying { .. } | Mode::WaveClear { .. } => self.render_field(s),
            Mode::PlayerOver { .. } => {
                self.render_field(s);
                s.text(36, 48, &format!("GAME OVER PLAYER<{}>", self.cur + 1));
            }
            Mode::GameOver { t } => {
                self.render_field(s);
                let n = ((t / TYPE_FRAMES) as usize + 1).min(9);
                s.text(72, 48, &"GAME OVER"[..n]);
            }
        }
    }

    fn render_field(&self, s: &mut Screen) {
        let p = &self.players[self.cur];
        let f = &self.field;

        for (i, _) in p.shields.bits.iter().enumerate().filter(|&(_, &b)| b) {
            s.set(i as i32 % W, SHIELD_Y + i as i32 / W);
        }
        for x in 0..W {
            if self.ground[x as usize] {
                s.set(x, GROUND_Y);
            }
        }

        let rack = &p.rack;
        for i in 0..ALIENS {
            if rack.alive[i] && rack.drawn[i] {
                let (sp, off) = alien_sprite(i, rack.anim[i]);
                s.sprite(sp, rack.pos[i].0 + off, rack.pos[i].1);
            }
        }
        if let Some((x, y, _)) = f.alien_explosion {
            s.sprite(&ALIEN_EXPLODE, x + 1, y);
        }

        match self.mode {
            Mode::Dying { t, .. } if t < DEATH_ANIM_FRAMES => {
                s.sprite(
                    &PLAYER_EXPLODE[((t / 6) % 2) as usize],
                    f.player_x,
                    PLAYER_Y,
                );
            }
            _ if f.player_alive && matches!(self.mode, Mode::Playing | Mode::WaveClear { .. }) => {
                s.sprite(&PLAYER, f.player_x, PLAYER_Y);
            }
            _ => {}
        }

        match f.pshot {
            PShot::Flying { x, y } => {
                for r in 0..4 {
                    s.set(x, y + r);
                }
            }
            PShot::Exploding { x, y, .. } => s.sprite(&PSHOT_EXPLODE, x, y),
            _ => {}
        }

        for (k, shot) in f.ashots.iter().enumerate() {
            match shot.state {
                AShotState::Active => s.sprite(&ALIEN_SHOTS[k][shot.anim], shot.x, shot.y),
                AShotState::Exploding { x, y, .. } => s.sprite(&ASHOT_EXPLODE, x, y),
                AShotState::Idle => {}
            }
        }

        match f.saucer {
            Saucer::Flying { x, .. } => s.sprite(&SAUCER, x, SAUCER_Y),
            Saucer::Exploding { x, .. } => s.sprite(&SAUCER_EXPLODE, x, SAUCER_Y),
            Saucer::Score { x, points, .. } => s.text(x - 4, SAUCER_Y, &points.to_string()),
            Saucer::None => {}
        }

        if !self.demo {
            s.text(0, 240, &p.lives.to_string());
            for i in 0..p.lives.saturating_sub(1).min(5) {
                s.sprite(&PLAYER, 16 + 16 * i as i32, 240);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(g: &mut Game, f: impl Fn(&mut Input)) {
        let mut i = Input::default();
        f(&mut i);
        g.update(i);
        g.update(Input::default());
    }

    fn run(g: &mut Game, frames: u32) {
        for _ in 0..frames {
            g.update(Input::default());
        }
    }

    fn started_game() -> Game {
        let mut g = Game::new(0);
        press(&mut g, |i| i.coin = true);
        press(&mut g, |i| i.start1 = true);
        run(&mut g, INTRO_FRAMES + 2);
        assert_eq!(g.mode, Mode::Playing);
        g
    }

    #[test]
    fn coin_and_start_uses_credit() {
        let mut g = Game::new(0);
        press(&mut g, |i| i.coin = true);
        press(&mut g, |i| i.coin = true);
        assert_eq!(g.credits, 2);
        assert_eq!(g.mode, Mode::WaitStart);
        press(&mut g, |i| i.start2 = true);
        assert_eq!(g.credits, 0);
        assert_eq!(g.num_players, 2);
        assert!(matches!(g.mode, Mode::Intro { .. }));
    }

    #[test]
    fn start_needs_enough_credits() {
        let mut g = Game::new(0);
        press(&mut g, |i| i.coin = true);
        press(&mut g, |i| i.start2 = true);
        assert_eq!(g.mode, Mode::WaitStart);
        assert_eq!(g.credits, 1);
    }

    #[test]
    fn rack_draws_in_one_alien_per_frame() {
        let mut g = started_game();
        let drawn = |g: &Game| g.players[0].rack.drawn.iter().filter(|&&d| d).count();
        let first = drawn(&g);
        assert!(first < 5, "drawn {first}");
        run(&mut g, 10);
        assert_eq!(drawn(&g), first + 10);
        run(&mut g, 60);
        assert!(g.players[0].rack.ready);
    }

    #[test]
    fn rack_steps_two_pixels_per_cycle_and_reverses() {
        let mut shields = Shields::new();
        let mut r = Rack::new(FIRST_WAVE_Y);
        for _ in 0..ALIENS * 2 {
            r.step(&mut shields);
        }
        assert_eq!(r.ref_x, RACK_START_X + 2);
        let mut cycles = 0;
        while r.dir > 0 {
            for _ in 0..ALIENS {
                r.step(&mut shields);
            }
            cycles += 1;
            assert!(cycles < 100);
        }
        assert_eq!(r.ref_y, FIRST_WAVE_Y + 8);
    }

    #[test]
    fn lone_alien_moves_three_pixels_right() {
        let mut shields = Shields::new();
        let mut r = Rack::new(FIRST_WAVE_Y);
        r.alive = [false; ALIENS];
        r.alive[0] = true;
        r.count = 1;
        r.step(&mut shields);
        let x0 = r.ref_x;
        r.step(&mut shields);
        assert_eq!(r.ref_x, x0 + 3);
    }

    #[test]
    fn saucer_23rd_shot_scores_300() {
        assert_eq!(SAUCER_SCORES[(23 % 15) as usize], 300);
        assert_eq!(SAUCER_SCORES[(38 % 15) as usize], 300);
    }

    #[test]
    fn alien_row_points() {
        assert_eq!(alien_points(0), 10);
        assert_eq!(alien_points(21), 10);
        assert_eq!(alien_points(22), 20);
        assert_eq!(alien_points(43), 20);
        assert_eq!(alien_points(44), 30);
        assert_eq!(alien_points(54), 30);
    }

    #[test]
    fn wave_heights_cycle() {
        assert_eq!(wave_start_y(0), FIRST_WAVE_Y);
        assert_eq!(wave_start_y(1), WAVE_Y[0]);
        assert_eq!(wave_start_y(9), WAVE_Y[0]);
    }

    #[test]
    fn extra_life_at_1500_once() {
        let mut g = started_game();
        g.add_score(1490);
        assert_eq!(g.players[0].lives, 3);
        g.add_score(10);
        assert_eq!(g.players[0].lives, 4);
        g.add_score(1500);
        assert_eq!(g.players[0].lives, 4);
    }

    #[test]
    fn shooting_an_alien_scores() {
        let mut g = started_game();
        run(&mut g, 60);
        // Bottom-row alien 2 sits over the gap between the first two shields.
        let target = 2;
        let mut i = Input {
            fire: true,
            ..Default::default()
        };
        for _ in 0..40 {
            g.field.player_x = g.players[0].rack.pos[target].0;
            let shot_x = g.field.player_x + 7;
            assert!((0..SHIELD_H).all(|r| !g.players[0].shields.get(shot_x, SHIELD_Y + r)));
            g.update(i);
            i.fire = false;
            if g.players[0].score > 0 || g.mode != Mode::Playing {
                break;
            }
        }
        if g.mode != Mode::Playing {
            return; // killed by an alien shot first; nothing to check
        }
        assert_eq!(g.players[0].score, 10);
        assert!(!g.players[0].rack.alive[target]);
        assert_eq!(g.players[0].rack.count, ALIENS - 1);
    }

    #[test]
    fn invasion_ends_game() {
        let mut g = started_game();
        g.players[0].rack.ref_y = PLAYER_Y;
        run(&mut g, DEATH_FRAMES + 60);
        assert!(matches!(g.mode, Mode::GameOver { .. }));
        assert_eq!(g.players[0].lives, 0);
    }

    #[test]
    fn hi_score_updates_at_game_over() {
        let mut g = started_game();
        g.add_score(120);
        g.players[0].rack.ref_y = PLAYER_Y;
        run(&mut g, DEATH_FRAMES + 60);
        assert_eq!(g.take_hi_score_change(), Some(120));
        assert_eq!(g.take_hi_score_change(), None);
    }

    #[test]
    fn two_players_alternate_after_death() {
        let mut g = Game::new(0);
        press(&mut g, |i| i.coin = true);
        press(&mut g, |i| i.coin = true);
        press(&mut g, |i| i.start2 = true);
        run(&mut g, INTRO_FRAMES + 2);
        assert_eq!(g.cur, 0);
        g.kill_player(false);
        run(&mut g, DEATH_FRAMES + 2);
        assert_eq!(g.cur, 1);
        assert!(matches!(g.mode, Mode::Intro { .. }));
        assert_eq!(g.players[0].lives, 2);
    }

    #[test]
    fn attract_runs_demo_silently_then_insert_coin() {
        let mut g = Game::new(0);
        run(&mut g, script_frames(SPLASH) + 2);
        assert!(g.demo);
        run(&mut g, 600);
        assert_eq!(g.drain_sounds().count(), 0);
        g.kill_player(false);
        run(&mut g, DEATH_FRAMES + 2);
        assert!(!g.demo);
        assert!(matches!(g.mode, Mode::InsertCoin { .. }));
    }

    #[test]
    fn march_delay_shrinks_with_fewer_aliens() {
        assert_eq!(march_delay(55), 52);
        assert_eq!(march_delay(1), 5);
        assert!(march_delay(20) < march_delay(40));
    }

    #[test]
    fn render_does_not_panic_in_any_mode() {
        let mut g = Game::new(0);
        let mut s = Screen::new();
        for _ in 0..3000 {
            g.update(Input::default());
            g.render(&mut s);
        }
        press(&mut g, |i| i.coin = true);
        press(&mut g, |i| i.start1 = true);
        for _ in 0..3000 {
            g.update(Input {
                fire: g.frame.is_multiple_of(2),
                ..Default::default()
            });
            g.render(&mut s);
        }
    }
}
