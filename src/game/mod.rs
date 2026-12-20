//! Game logic, modelled on the 1978 arcade original's ROM.
//!
//! The game advances one fixed step per call to [`Game::update`] (60 per second) and draws
//! itself onto a 224x256 monochrome [`Screen`]. It knows nothing about windows or sound
//! devices: input comes in as an [`Input`] and sound requests go out as [`Sfx`] values.
//!
//! Rules, positions and timings follow Computer Archeology's annotated disassembly of the
//! original code; `$xxxx` comments cite ROM addresses. ROM coordinates convert to ours as
//! x = Xr - 32 and, for an 8-pixel-tall image, y_top = 248 - Yr.

pub mod font;
pub mod screen;
pub mod sprites;

use crate::settings::Dips;
use screen::{Screen, W};
use sprites::{
    ALIEN_EXPLODE, ALIEN_PUSHING_Y, ALIEN_SHOTS, ALIEN_UPSIDE_Y, ASHOT_EXPLODE, CRAB, OCTOPUS,
    PLAYER, PLAYER_EXPLODE, PSHOT_EXPLODE, SAUCER, SAUCER_EXPLODE, SHIELD, SQUID, Sprite, overlap,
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
/// Player row (Yr $20).
pub const PLAYER_Y: i32 = 216;
/// Player limits (Xr $30..=$D9, $038F/$0382). The player starts and respawns at the left.
pub const PLAYER_MIN_X: i32 = 16;
pub const PLAYER_MAX_X: i32 = 185;
pub const SHIELD_Y: i32 = 192;
const SHIELD_H: i32 = 16;
const SHIELD_XS: [i32; 4] = [32, 77, 122, 167];
/// The ground line ($01CF).
pub const GROUND_Y: i32 = 239;
/// Saucer row (Yr $D0) and its start/exit columns (Xr $29/$E0, removed outside $28..$E0).
const SAUCER_Y: i32 = 40;
const SAUCER_LEFT_START: i32 = 9;
const SAUCER_RIGHT_START: i32 = 192;
const SAUCER_MIN_X: i32 = 8;
const SAUCER_MAX_X: i32 = 192;
/// The saucer countdown only runs once the rack is below its first-rack height ($0916).
const SAUCER_GATE_Y: i32 = 128;
/// Top pixel of a newly fired player shot (Yr $28).
const PSHOT_START_Y: i32 = 212;
/// The player's shot blows up once its top reaches this row (Yr $D8, $14E4).
const PSHOT_TOP_Y: i32 = 36;
/// An alien shot ends once its top passes below this row (Yr < $15, $05F3).
const ASHOT_GROUND_Y: i32 = 227;
/// An alien shot can only hit the player while its top is in these rows (Yr $1E-$26).
const ASHOT_PLAYER_ROWS: std::ops::RangeInclusive<i32> = 210..=218;
const RACK_START_X: i32 = 24;
/// Columns RackBump scans for lit pixels ($159E/$15B7), and the rows scanned.
const RACK_LEFT_SCAN_X: i32 = 9;
const RACK_RIGHT_SCAN_X: i32 = 213;
const RACK_SCAN_ROWS: std::ops::Range<i32> = 40..224;
/// An alien selected below this row means the invaders have landed (Yr < $28, $016B).
const INVADED_Y: i32 = 208;
/// Bottom alien row's y for the first rack (Yr $78).
pub const FIRST_WAVE_Y: i32 = 128;
/// Bottom alien row's y for racks 2-9, cycling (AlienStartTable $1DA3).
pub const WAVE_Y: [i32; 8] = [152, 168, 176, 176, 176, 184, 184, 184];

// Timings, in frames unless noted.
const SAUCER_TIME: u32 = 0x600;
/// Saucer hit sequence, in saucer ticks (one per 3 frames): explosion from $1F, score at $18.
const SAUCER_HIT_TICKS: u32 = 0x20;
const SAUCER_SCORE_TICK: u32 = 0x18;
/// "PLAY PLAYER<n>" prompt ($08A4).
const PROMPT_FRAMES: u32 = 176;
/// The player object's start delay ($1B10 mirror: $0080).
const PLAYER_DELAY: u32 = 128;
/// Aliens can't fire until this long after the player appears ($206A = $30).
const ALIEN_FIRE_DELAY: u32 = 48;
/// Player blow-up: 12 image changes, 5 frames apart ($02A7, $2017 = $0C).
const DEATH_STEP: u32 = 5;
const DEATH_FRAMES: u32 = DEATH_STEP * 12;
const ALIEN_EXPLOSION_FRAMES: u32 = 16;
const PSHOT_EXPLOSION_FRAMES: u32 = 16;
/// Alien shot blow-up counter ($2078 starts at 4).
const ASHOT_BLOW: u32 = 4;
const RACK_CLEAR_FRAMES: u32 = 48;
const SHORT_DELAY: u32 = 64;
const LONG_DELAY: u32 = 128;
/// Delay before the first march note ($2096 = $40).
const FIRST_MARCH_DELAY: u32 = 64;
const TYPE_FRAMES: u32 = 6;

pub const ALIENS: usize = 55;
const COLS: usize = 11;

/// Mystery ship scores (SaucerScrTab $1D54). Only 15 of its 16 entries are reachable.
pub const SAUCER_SCORES: [u32; 15] = [
    100, 50, 50, 100, 150, 100, 100, 50, 300, 100, 100, 100, 50, 150, 100,
];

/// Columns (1-based) used by the plunger (from index 0) and squiggly (from index 6) shots
/// (ColFireTable $1D00).
const COL_FIRE: [usize; 21] = [
    1, 7, 1, 1, 1, 4, 11, 1, 6, 3, 1, 1, 11, 9, 2, 8, 2, 11, 4, 7, 10,
];

/// Demo player movement: 0 stay, 1 right, 2 left ($1F74). The ROM's pointer wraps after 10
/// entries, so the last two are never used.
const DEMO_CMDS: [u8; 10] = [1, 1, 0, 0, 1, 0, 2, 1, 0, 2];

pub fn alien_points(i: usize) -> u32 {
    match i / COLS {
        0 | 1 => 10,
        2 | 3 => 20,
        _ => 30,
    }
}

/// The sprite for alien `i`; all are 16-pixel cells.
fn alien_sprite(i: usize, anim: bool) -> &'static Sprite {
    let f = anim as usize;
    match i / COLS {
        0 | 1 => &OCTOPUS[f],
        2 | 3 => &CRAB[f],
        _ => &SQUID[f],
    }
}

/// Frames between march notes for the number of aliens left ($1A11/$1A21).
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

/// Alien shot steps that block another alien shot from firing, by the player's score.
/// The ROM compares the score's hundreds (BCD) with 02/10/20/30 ($1CB8, $1AA1).
pub fn reload_rate(score: u32) -> u32 {
    match score / 100 {
        0..=2 => 48,
        3..=10 => 16,
        11..=20 => 11,
        21..=30 => 8,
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
    /// Horizontal step applied each time the cursor wraps: +2, -2, or +3 for a lone alien.
    dx: i32,
    /// The rack bumped an edge; drop 8 at the next wrap.
    drop_pending: bool,
    frame: bool,
    cursor: usize,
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
            dx: 2,
            drop_pending: false,
            frame: false,
            cursor: 0,
            count: ALIENS,
            ready: false,
        }
    }

    fn offset(i: usize) -> (i32, i32) {
        ((i % COLS) as i32 * 16, -((i / COLS) as i32) * 16)
    }

    /// Restart drawing the formation from the first alien, without moving it. A pending
    /// drop is forgotten, as the ROM's mirror copy clears it.
    fn redraw(&mut self) {
        self.drawn = [false; ALIENS];
        self.cursor = 0;
        self.ready = false;
        self.drop_pending = false;
    }

    /// Moves the next live alien. Returns true if it has reached the player's area.
    fn step(&mut self, shields: &mut Shields) -> bool {
        if self.count == 0 {
            return false;
        }
        loop {
            if self.cursor >= ALIENS {
                // MoveRefAlien: drop (if bumped) and step sideways in one move.
                self.cursor = 0;
                self.ready = true;
                if self.drop_pending {
                    self.ref_y += 8;
                    self.drop_pending = false;
                }
                self.ref_x += self.dx;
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
            // The ROM writes a 16x16 block: the alien plus the 8 rows above it.
            shields.clear_rect(x, y - 8, 16, 16);
            return y > INVADED_Y;
        }
    }

    /// RackBump: reverse at once if a lit pixel touches the edge being moved towards.
    fn bump(&mut self, right_edge_lit: bool, left_edge_lit: bool) {
        if self.dx > 0 && right_edge_lit {
            self.dx = -2;
            self.drop_pending = true;
        } else if self.dx < 0 && left_edge_lit {
            // A lone alien moves right at 3 ($18F8).
            self.dx = if self.count == 1 { 3 } else { 2 };
            self.drop_pending = true;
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
}

impl PlayerData {
    fn new(ships: u32) -> Self {
        PlayerData {
            score: 0,
            lives: ships,
            extra_used: false,
            wave: 0,
            rack: Rack::new(FIRST_WAVE_Y),
            shields: Shields::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PlayerState {
    /// Not on screen yet; the player object starts when the timer runs out.
    Waiting(u32),
    Alive,
    /// Blowing up; frames since the hit.
    Dying {
        t: u32,
        invaded: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PShot {
    Ready,
    /// Just fired: drawn at its start position, moves from the next frame.
    Fired {
        x: i32,
    },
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
    /// Hit something. `blow` counts down per shot step: at 4 the shot still shows, at 3-1
    /// the explosion shows, at 0 it is erased (taking shield and ground pixels with it).
    Blowing {
        blow: u32,
    },
}

#[derive(Clone, Copy, Debug)]
struct AShot {
    state: AShotState,
    x: i32,
    y: i32,
    /// Steps taken; 0 only once the shot has been fully reset.
    steps: u32,
    anim: usize,
}

const IDLE_SHOT: AShot = AShot {
    state: AShotState::Idle,
    x: 0,
    y: 0,
    steps: 0,
    anim: 0,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SaucerState {
    None,
    Flying {
        x: i32,
        dir: i32,
    },
    /// Hit; `ticks` counts down once per saucer tick from SAUCER_HIT_TICKS.
    Hit {
        x: i32,
        ticks: u32,
    },
}

/// Per-turn state. The ROM restores all of this from its "RAM mirror" at the start of each
/// rack and at each change of player.
#[derive(Clone)]
struct Field {
    player_x: i32,
    player: PlayerState,
    /// False while the player is blowing up and until it reappears: the rack and the
    /// march freeze.
    player_ok: bool,
    fire_bounce: bool,
    pshot: PShot,
    ashots: [AShot; 3],
    alien_fire: bool,
    alien_fire_delay: u32,
    /// Set when a plunger shot ends with one alien left.
    skip_plunger: bool,
    /// The rolling shot skips its first chance to fire after each reset.
    rolling_skip: bool,
    plunger_idx: usize,
    squiggly_idx: usize,
    saucer: SaucerState,
    saucer_timer: u32,
    saucer_due: bool,
    /// Start column and direction of the next saucer.
    saucer_next: (i32, i32),
    /// Player shots removed; picks the saucer's direction.
    shot_count: u32,
    saucer_score_idx: usize,
    alien_explosion: Option<(i32, i32, u32)>,
    march_timer: u32,
    march_note: u8,
}

impl Field {
    fn new(player_delay: u32) -> Self {
        Field {
            player_x: PLAYER_MIN_X,
            player: if player_delay > 0 {
                PlayerState::Waiting(player_delay)
            } else {
                PlayerState::Alive
            },
            player_ok: true,
            fire_bounce: false,
            pshot: PShot::Ready,
            ashots: [IDLE_SHOT; 3],
            alien_fire: false,
            alien_fire_delay: ALIEN_FIRE_DELAY,
            skip_plunger: false,
            rolling_skip: true,
            plunger_idx: 0,
            squiggly_idx: 0,
            saucer: SaucerState::None,
            saucer_timer: SAUCER_TIME,
            saucer_due: false,
            saucer_next: (SAUCER_LEFT_START, 2),
            shot_count: 0,
            saucer_score_idx: 0,
            alien_explosion: None,
            march_timer: FIRST_MARCH_DELAY,
            march_note: 1,
        }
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
    /// "PLAY PLAYER<n>" before a turn; the player then waits `player_delay` frames.
    Prompt {
        t: u32,
        player_delay: u32,
    },
    Playing,
    /// Pause with the field still shown, then the other player's turn.
    SwitchWait {
        t: u32,
    },
    /// Pause after the last alien, then a new rack.
    RackClear {
        t: u32,
    },
    /// Two-player game: "GAME OVER  PLAYER<n>" for the player who is out.
    PlayerOut {
        t: u32,
    },
    GameOver {
        t: u32,
    },
}

/// One step of an attract-mode screen. Items are applied in order onto the screen, the way
/// the ROM writes to video memory, so later items can overwrite or erase earlier ones.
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
    /// SplashSprite ($1868): a sprite moving 1 px per frame from `from` towards `to`. It
    /// isn't drawn on the move that reaches `to`, so it rests one pixel short. Its image
    /// alternates every 4 moves, and each draw overwrites its whole 16x8 cell.
    Walk {
        imgs: &'static [Sprite; 2],
        from: i32,
        to: i32,
        y: i32,
    },
    Erase {
        x: i32,
        y: i32,
        w: i32,
        h: i32,
    },
    /// The squiggly shot fired at the extra "C" ($189E), which then blanks the C.
    ShootC,
}

use ScriptItem::{Erase, Pause, ShootC, Sprite as Spr, Text, Walk};

/// Splash screen ($0AEA-$0B47). The plain and animated versions alternate.
static SPLASH_PLAY: &[ScriptItem] = &[
    Pause(SHORT_DELAY),
    Text {
        x: 96,
        y: 64,
        s: "PLAY",
        typed: true,
    },
];

/// "PLAy" with the upside-down Y ($1CFA); '^' is that character.
static SPLASH_PLAY_UPSIDE_DOWN: &[ScriptItem] = &[
    Pause(SHORT_DELAY),
    Text {
        x: 96,
        y: 64,
        s: "PLA^",
        typed: true,
    },
];

static SPLASH_TABLE: &[ScriptItem] = &[
    Text {
        x: 56,
        y: 88,
        s: "SPACE  INVADERS",
        typed: true,
    },
    Pause(SHORT_DELAY),
    Text {
        x: 32,
        y: 120,
        s: "*SCORE ADVANCE TABLE*",
        typed: false,
    },
    // The saucer's cell is 24 wide with the ship in its middle 16 columns.
    Spr {
        s: &SAUCER,
        x: 60,
        y: 136,
    },
    Spr {
        s: &SQUID[0],
        x: 64,
        y: 152,
    },
    Spr {
        s: &CRAB[1],
        x: 64,
        y: 168,
    },
    Spr {
        s: &OCTOPUS[0],
        x: 64,
        y: 184,
    },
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
    Pause(LONG_DELAY),
];

/// An alien walks in, drags the upside-down Y off, and pushes a correct one in
/// ($1A95, $1BB0, $1FC9), then its body is cleared away leaving the Y ($0B3F).
static SPLASH_FIX_Y: &[ScriptItem] = &[
    Walk {
        imgs: &SQUID,
        from: 222,
        to: 126,
        y: 64,
    },
    Walk {
        imgs: &ALIEN_UPSIDE_Y,
        from: 120,
        to: 223,
        y: 64,
    },
    Pause(SHORT_DELAY),
    Walk {
        imgs: &ALIEN_PUSHING_Y,
        from: 223,
        to: 119,
        y: 64,
    },
    Pause(SHORT_DELAY),
    Erase {
        x: 125,
        y: 64,
        w: 10,
        h: 8,
    },
    Pause(LONG_DELAY),
];

/// Insert-coin screen ($0B89-$0BE5).
static COIN_HEADER: &[ScriptItem] = &[
    Pause(SHORT_DELAY),
    Text {
        x: 64,
        y: 112,
        s: "INSERT  COIN",
        typed: false,
    },
];

/// The extra C that makes "INSERT CCOIN" ($0BA6).
static COIN_EXTRA_C: &[ScriptItem] = &[Text {
    x: EXTRA_C_X,
    y: EXTRA_C_Y,
    s: "C",
    typed: false,
}];

static COIN_PLAYERS: &[ScriptItem] = &[Text {
    x: 48,
    y: 144,
    s: "<1 OR 2 PLAYERS>  ",
    typed: true,
}];

/// The coin table, shown only when the coin-info DIP switch is on ($0BB7).
static COIN_INFO: &[ScriptItem] = &[
    Text {
        x: 48,
        y: 168,
        s: "*1 PLAYER  1 COIN ",
        typed: true,
    },
    Text {
        x: 48,
        y: 192,
        s: "*2 PLAYERS 2 COINS",
        typed: true,
    },
];

static COIN_PAUSE: &[ScriptItem] = &[Pause(LONG_DELAY)];

/// An alien walks along the top to above the extra C ($1FD5) and shoots it.
static COIN_SHOOT_C: &[ScriptItem] = &[
    Walk {
        imgs: &SQUID,
        from: 2,
        to: 116,
        y: 40,
    },
    ShootC,
    Pause(LONG_DELAY),
];

const EXTRA_C_X: i32 = 120;
const EXTRA_C_Y: i32 = 112;
/// The shot at the C ($1BC0): starts at Xr $9B / Yr $C8 after a 16-frame timer, then
/// falls 1 px per frame. Its blow-up counter starts at 7.
const C_SHOT_X: i32 = 123;
const C_SHOT_Y: i32 = 48;
const C_SHOT_DELAY: u32 = 16;
const C_SHOT_BLOW: u32 = 7;

fn splash_script(animated: bool) -> [&'static [ScriptItem]; 3] {
    if animated {
        [SPLASH_PLAY_UPSIDE_DOWN, SPLASH_TABLE, SPLASH_FIX_Y]
    } else {
        [SPLASH_PLAY, SPLASH_TABLE, &[]]
    }
}

fn coin_script(animated: bool, coin_info: bool) -> [&'static [ScriptItem]; 6] {
    let info: &[ScriptItem] = if coin_info { COIN_INFO } else { &[] };
    if animated {
        [
            COIN_HEADER,
            COIN_EXTRA_C,
            COIN_PLAYERS,
            info,
            COIN_PAUSE,
            COIN_SHOOT_C,
        ]
    } else {
        [COIN_HEADER, &[], COIN_PLAYERS, info, COIN_PAUSE, &[]]
    }
}

const GAME_OVER_PLAYER: &str = "GAME OVER  PLAYER< >";

/// Moves of the shot at the C until it first touches the C's pixels.
fn c_shot_hit_step() -> u32 {
    let mut c = Screen::new();
    c.text(EXTRA_C_X, EXTRA_C_Y, "C");
    (1..200)
        .find(|&n| {
            ALIEN_SHOTS[2][(n % 4) as usize]
                .pixels()
                .any(|(x, y)| c.get(C_SHOT_X + x, C_SHOT_Y + n as i32 + y))
        })
        .expect("the shot reaches the C")
}

fn item_frames(item: &ScriptItem) -> u32 {
    match item {
        Text { s, typed: true, .. } => s.len() as u32 * TYPE_FRAMES,
        Pause(n) => *n,
        Walk { from, to, .. } => from.abs_diff(*to),
        ShootC => C_SHOT_DELAY + c_shot_hit_step() + C_SHOT_BLOW,
        _ => 0,
    }
}

fn script_frames(parts: &[&[ScriptItem]]) -> u32 {
    parts.iter().flat_map(|p| p.iter()).map(item_frames).sum()
}

/// Characters of a typed message shown after `t` frames.
fn typed(text: &str, t: u32) -> &str {
    &text[..((t / TYPE_FRAMES) as usize + 1).min(text.len())]
}

fn render_script(s: &mut Screen, parts: &[&[ScriptItem]], t: u32) {
    let mut start = 0;
    for item in parts.iter().flat_map(|p| p.iter()) {
        if t < start {
            break;
        }
        let e = t - start;
        match item {
            Text {
                x,
                y,
                s: text,
                typed: is_typed,
            } => {
                let shown = if *is_typed { typed(text, e) } else { text };
                s.text(*x, *y, shown);
            }
            Spr { s: sp, x, y } => s.sprite(sp, *x, *y),
            Pause(_) => {}
            Walk { imgs, from, to, y } => {
                let dir = (to - from).signum();
                let moves = from.abs_diff(*to);
                let n = (e + 1).min(moves - 1);
                let (first, cur) = (from + dir, from + dir * n as i32);
                // Every earlier draw overwrote its cell, wiping the path behind it.
                s.clear_rect(first.min(cur), *y, (cur - first).abs() + 16, 8);
                let img = if n & 4 != 0 { &imgs[0] } else { &imgs[1] };
                s.sprite(img, cur, *y);
            }
            Erase { x, y, w, h } => s.clear_rect(*x, *y, *w, *h),
            ShootC => render_c_shot(s, e),
        }
        start += item_frames(item);
    }
}

fn render_c_shot(s: &mut Screen, e: u32) {
    if e < C_SHOT_DELAY {
        return;
    }
    let hit = c_shot_hit_step();
    let step = e - C_SHOT_DELAY + 1;
    let n = step.min(hit);
    let (x, y) = (C_SHOT_X, C_SHOT_Y + n as i32);
    if step < hit + C_SHOT_BLOW - 3 {
        s.sprite(&ALIEN_SHOTS[2][(n % 4) as usize], x, y);
    } else if step < hit + C_SHOT_BLOW {
        s.sprite(&ASHOT_EXPLODE, x - 2, y + 2);
    } else {
        // Done: the C is replaced by a space.
        s.clear_rect(EXTRA_C_X, EXTRA_C_Y, 8, 8);
    }
}

fn shot_hits_sprite(x: i32, y: i32, s: &Sprite, sx: i32, sy: i32) -> bool {
    (0..4).any(|r| s.px(x - sx, y + r - sy))
}

pub struct Game {
    /// Operator settings (the original's DIP switches).
    dips: Dips,
    mode: Mode,
    /// Whether this attract cycle uses the animated variants. Starts plain ($20EC = 1).
    splash_animate: bool,
    demo: bool,
    demo_cmd: usize,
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
    /// The playfield as last drawn, for RackBump's pixel scan.
    scan: Screen,
}

impl Game {
    pub fn new(hi_score: u32, dips: Dips) -> Self {
        Game {
            dips,
            mode: Mode::Splash { t: 0 },
            splash_animate: false,
            demo: false,
            demo_cmd: 0,
            players: std::array::from_fn(|_| PlayerData::new(dips.ships)),
            cur: 0,
            num_players: 1,
            field: Field::new(PLAYER_DELAY),
            ground: [true; W as usize],
            credits: 0,
            hi_score: hi_score.min(9999),
            hi_changed: false,
            prev: Input::default(),
            sounds: Vec::new(),
            frame: 0,
            scan: Screen::new(),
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
                if t >= script_frames(&splash_script(self.splash_animate)) {
                    self.start_demo();
                } else {
                    self.mode = Mode::Splash { t: t + 1 };
                }
            }
            Mode::InsertCoin { t } => {
                self.mode =
                    if t >= script_frames(&coin_script(self.splash_animate, self.dips.coin_info)) {
                        // The next attract cycle uses the other variant ($0BDA).
                        self.splash_animate = !self.splash_animate;
                        Mode::Splash { t: 0 }
                    } else {
                        Mode::InsertCoin { t: t + 1 }
                    };
            }
            Mode::WaitStart => {}
            Mode::Prompt { t, player_delay } => {
                if t >= PROMPT_FRAMES {
                    self.field = Field::new(player_delay);
                    self.players[self.cur].rack.redraw();
                    self.mode = Mode::Playing;
                } else {
                    self.mode = Mode::Prompt {
                        t: t + 1,
                        player_delay,
                    };
                }
            }
            Mode::Playing => self.play_frame(inp),
            Mode::SwitchWait { t } => {
                if t >= LONG_DELAY {
                    self.cur = 1 - self.cur;
                    // After a switch the player can move at once ($0319).
                    self.mode = Mode::Prompt {
                        t: 0,
                        player_delay: 0,
                    };
                } else {
                    self.mode = Mode::SwitchWait { t: t + 1 };
                }
            }
            Mode::RackClear { t } => {
                if t >= RACK_CLEAR_FRAMES {
                    self.next_wave();
                } else {
                    self.mode = Mode::RackClear { t: t + 1 };
                }
            }
            Mode::PlayerOut { t } => {
                let len = GAME_OVER_PLAYER.len() as u32 * TYPE_FRAMES + SHORT_DELAY;
                if t < len {
                    self.mode = Mode::PlayerOut { t: t + 1 };
                } else if self.players[1 - self.cur].lives > 0 {
                    self.mode = Mode::SwitchWait { t: 0 };
                } else {
                    self.mode = Mode::GameOver { t: 0 };
                }
            }
            Mode::GameOver { t } => {
                self.mode = if t < 10 * TYPE_FRAMES + LONG_DELAY {
                    Mode::GameOver { t: t + 1 }
                } else if self.credits > 0 {
                    Mode::WaitStart
                } else {
                    Mode::InsertCoin { t: 0 }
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
        self.players[0] = PlayerData::new(self.dips.ships);
        self.players[1] = PlayerData::new(self.dips.ships);
        self.cur = 0;
        self.demo = false;
        self.ground = [true; W as usize];
        self.field = Field::new(PLAYER_DELAY);
        self.mode = Mode::Prompt {
            t: 0,
            player_delay: PLAYER_DELAY,
        };
    }

    fn start_demo(&mut self) {
        self.players[2] = PlayerData::new(self.dips.ships);
        self.cur = 2;
        self.num_players = 1;
        self.demo = true;
        self.ground = [true; W as usize];
        self.field = Field::new(PLAYER_DELAY);
        self.mode = Mode::Playing;
    }

    fn end_demo(&mut self) {
        self.demo = false;
        self.cur = 0;
        self.mode = Mode::InsertCoin { t: 0 };
    }

    fn play_frame(&mut self, inp: Input) {
        let cur = self.cur;

        // Fleet sound: counts down while the player is OK and plays every N frames.
        let count = self.players[cur].rack.count;
        if self.field.player_ok && count > 0 {
            let f = &mut self.field;
            f.march_timer = f.march_timer.saturating_sub(1);
            if f.march_timer == 0 {
                let note = f.march_note;
                f.march_note = (note + 1) % 4;
                f.march_timer = march_delay(count);
                self.sfx(Sfx::March(note));
            }
        }

        if let Some((x, y, t)) = self.field.alien_explosion {
            self.field.alien_explosion = (t > 0).then(|| (x, y, t - 1));
            if t == 0 && self.field.pshot == PShot::Wait {
                self.field.pshot = PShot::Ready;
                self.shot_removed();
            }
        }

        if self.player_object(inp) {
            return; // the turn ended
        }
        self.update_player_shot();

        // Each alien shot type has every third frame; the squiggly's slot is shared with
        // the saucer.
        let slot = (self.frame % 3) as usize;
        if slot == 2 && self.saucer_tick() {
            // the saucer used the slot
        } else if self.update_alien_shot(slot) {
            self.kill_player(false);
        }

        // TimeToSaucer (not in the demo).
        if !self.demo && self.players[cur].rack.ref_y > SAUCER_GATE_Y {
            let f = &mut self.field;
            f.saucer_timer -= 1;
            if f.saucer_timer == 0 {
                f.saucer_timer = SAUCER_TIME;
                f.saucer_due = true;
            }
        }

        // CursorNextAlien: frozen while an alien explodes or the player isn't OK.
        if self.field.alien_explosion.is_none() && self.field.player_ok {
            let p = &mut self.players[cur];
            if p.rack.step(&mut p.shields)
                && !matches!(self.field.player, PlayerState::Dying { .. })
            {
                self.kill_player(true);
            }
        }

        // RackBump scans the drawn screen's edge columns.
        let mut scan = std::mem::take(&mut self.scan);
        scan.clear();
        self.render_field(&mut scan);
        let lit = |x: i32| RACK_SCAN_ROWS.clone().any(|y| scan.get(x, y));
        let (right, left) = (lit(RACK_RIGHT_SCAN_X), lit(RACK_LEFT_SCAN_X));
        self.scan = scan;
        self.players[cur].rack.bump(right, left);

        if self.players[cur].rack.count == 0
            && self.field.alien_explosion.is_none()
            && self.field.player == PlayerState::Alive
        {
            self.mode = Mode::RackClear { t: 0 };
        }
    }

    /// Runs the player object. Returns true if the turn ended.
    fn player_object(&mut self, inp: Input) -> bool {
        let f = &mut self.field;
        match f.player {
            PlayerState::Waiting(t) => {
                if t > 1 {
                    f.player = PlayerState::Waiting(t - 1);
                } else {
                    f.player = PlayerState::Alive;
                    f.player_ok = true;
                }
            }
            PlayerState::Alive => {
                let (left, right, fire) = if self.demo {
                    let cmd = DEMO_CMDS[self.demo_cmd];
                    (cmd == 2, cmd == 1, true)
                } else {
                    (inp.left, inp.right, inp.fire)
                };
                // Right wins if both are held ($0366).
                if right {
                    f.player_x = (f.player_x + 1).min(PLAYER_MAX_X);
                } else if left {
                    f.player_x = (f.player_x - 1).max(PLAYER_MIN_X);
                }
                // fireBounce: after a shot, fire must be released while no shot is active.
                if f.pshot == PShot::Ready {
                    if !fire {
                        f.fire_bounce = false;
                    } else if !f.fire_bounce || self.demo {
                        f.fire_bounce = true;
                        f.pshot = PShot::Fired { x: f.player_x + 8 };
                        if self.demo {
                            self.demo_cmd = (self.demo_cmd + 1) % DEMO_CMDS.len();
                        }
                        self.sfx(Sfx::Shot);
                    }
                }
                let f = &mut self.field;
                if !f.alien_fire {
                    f.alien_fire_delay = f.alien_fire_delay.saturating_sub(1);
                    f.alien_fire = f.alien_fire_delay == 0;
                }
            }
            PlayerState::Dying { t, invaded } => {
                if t + 1 >= DEATH_FRAMES {
                    return self.after_death(invaded);
                }
                f.player = PlayerState::Dying { t: t + 1, invaded };
            }
        }
        false
    }

    fn add_score(&mut self, points: u32) {
        if self.demo {
            return; // the demo player scores nothing ($0A63)
        }
        let extra_at = self.dips.extra_ship_at;
        let p = &mut self.players[self.cur];
        p.score = (p.score + points) % 10000;
        if !p.extra_used && p.score >= extra_at {
            p.extra_used = true;
            p.lives += 1;
            self.sfx(Sfx::ExtraLife);
        }
    }

    /// EndOfBlowup: the player's shot has gone. Counts it for the saucer's score table and
    /// picks the next saucer's direction.
    fn shot_removed(&mut self) {
        let f = &mut self.field;
        f.shot_count = f.shot_count.wrapping_add(1);
        f.saucer_score_idx = (f.saucer_score_idx + 1) % SAUCER_SCORES.len();
        if f.saucer == SaucerState::None {
            f.saucer_next = if f.shot_count % 2 == 1 {
                (SAUCER_LEFT_START, 2)
            } else {
                (SAUCER_RIGHT_START, -2)
            };
        }
    }

    fn update_player_shot(&mut self) {
        let cur = self.cur;
        match self.field.pshot {
            PShot::Fired { x } => {
                self.field.pshot = PShot::Flying {
                    x,
                    y: PSHOT_START_Y + 4,
                };
                // Drawn at the start position this frame; the move below takes it there.
                self.update_player_shot();
            }
            PShot::Flying { x, y } => {
                let ny = y - 4;
                if ny <= PSHOT_TOP_Y {
                    self.field.pshot = PShot::Exploding {
                        x: x - 3,
                        y: ny - 2,
                        t: PSHOT_EXPLOSION_FRAMES,
                    };
                    return;
                }
                for s in &mut self.field.ashots {
                    if s.state == AShotState::Active
                        && (s.x..s.x + 3).contains(&x)
                        && ny < s.y + 8
                        && ny + 4 > s.y
                    {
                        s.state = AShotState::Blowing { blow: ASHOT_BLOW };
                        self.field.pshot = PShot::Exploding {
                            x: x - 3,
                            y: ny - 2,
                            t: PSHOT_EXPLOSION_FRAMES,
                        };
                        return;
                    }
                }
                if let SaucerState::Flying { x: sx, .. } = self.field.saucer
                    && shot_hits_sprite(x, ny, &SAUCER, sx, SAUCER_Y)
                {
                    self.field.saucer = SaucerState::Hit {
                        x: sx,
                        ticks: SAUCER_HIT_TICKS,
                    };
                    self.field.pshot = PShot::Ready;
                    self.shot_removed();
                    self.sfx(Sfx::UfoOff);
                    return;
                }
                let rack = &self.players[cur].rack;
                let hit = (0..ALIENS).find(|&i| {
                    rack.alive[i]
                        && rack.drawn[i]
                        && shot_hits_sprite(
                            x,
                            ny,
                            alien_sprite(i, rack.anim[i]),
                            rack.pos[i].0,
                            rack.pos[i].1,
                        )
                });
                if let Some(i) = hit {
                    let rack = &mut self.players[cur].rack;
                    rack.alive[i] = false;
                    rack.count -= 1;
                    let (ax, ay) = rack.pos[i];
                    self.field.alien_explosion = Some((ax, ay, ALIEN_EXPLOSION_FRAMES));
                    self.field.pshot = PShot::Wait;
                    self.sfx(Sfx::InvaderDie);
                    self.add_score(alien_points(i));
                    return;
                }
                if (0..4).any(|r| self.players[cur].shields.get(x, ny + r)) {
                    self.field.pshot = PShot::Exploding {
                        x: x - 3,
                        y: ny - 2,
                        t: PSHOT_EXPLOSION_FRAMES,
                    };
                    return;
                }
                self.field.pshot = PShot::Flying { x, y: ny };
            }
            PShot::Exploding { x, y, t } => {
                if t <= 1 {
                    // The erase takes shield pixels with it.
                    self.players[cur].shields.erode(&PSHOT_EXPLODE, x, y);
                    self.field.pshot = PShot::Ready;
                    self.shot_removed();
                } else {
                    self.field.pshot = PShot::Exploding { x, y, t: t - 1 };
                }
            }
            PShot::Ready | PShot::Wait => {}
        }
    }

    /// Runs one alien shot's turn. Returns true if it hit the player.
    fn update_alien_shot(&mut self, k: usize) -> bool {
        let cur = self.cur;
        let p = &mut self.players[cur];
        let f = &mut self.field;
        // alienShotDelta: 4, or 5 with fewer than 9 aliens ($08DB).
        let speed = if p.rack.count < 9 { 5 } else { 4 };
        let s = &mut f.ashots[k];
        match s.state {
            AShotState::Active => {
                s.y += speed;
                s.anim = (s.anim + 1) % 4;
                s.steps += 1;
                let sp = &ALIEN_SHOTS[k][s.anim];
                if s.y > ASHOT_GROUND_Y {
                    s.state = AShotState::Blowing { blow: ASHOT_BLOW };
                } else if ASHOT_PLAYER_ROWS.contains(&s.y)
                    && f.player == PlayerState::Alive
                    && overlap(sp, s.x, s.y, &PLAYER, f.player_x, PLAYER_Y)
                {
                    s.state = AShotState::Blowing { blow: ASHOT_BLOW };
                    return true;
                } else if p.shields.hits(sp, s.x, s.y) {
                    s.state = AShotState::Blowing { blow: ASHOT_BLOW };
                }
            }
            AShotState::Blowing { blow } => {
                if blow > 1 {
                    s.state = AShotState::Blowing { blow: blow - 1 };
                } else {
                    // Erasing the shot and its explosion cuts them out of shields and ground.
                    let (ex, ey) = (s.x - 2, s.y + 2);
                    for (sp, x, y) in [
                        (&ASHOT_EXPLODE, ex, ey),
                        (&ALIEN_SHOTS[k][s.anim], s.x, s.y),
                    ] {
                        p.shields.erode(sp, x, y);
                        for (px, py) in sp.pixels() {
                            if y + py == GROUND_Y && (0..W).contains(&(x + px)) {
                                self.ground[(x + px) as usize] = false;
                            }
                        }
                    }
                    if k == 1 && p.rack.count == 1 {
                        f.skip_plunger = true;
                    }
                    if k == 0 {
                        f.rolling_skip = true;
                    }
                    *s = IDLE_SHOT;
                }
            }
            AShotState::Idle => {
                if !f.alien_fire {
                    return false;
                }
                if k == 0 && std::mem::take(&mut f.rolling_skip) {
                    return false;
                }
                if k == 1 && f.skip_plunger {
                    return false;
                }
                // Another shot that has started but not travelled `rate` steps blocks firing,
                // even while it is blowing up ($057C).
                let rate = reload_rate(p.score);
                if (0..3).any(|j| j != k && f.ashots[j].steps != 0 && rate >= f.ashots[j].steps) {
                    return false;
                }
                let col = match k {
                    0 => {
                        // The rolling shot aims at the column above the player's barrel.
                        let c = (f.player_x + 8 - p.rack.ref_x).div_euclid(16);
                        if c < 0 {
                            return false;
                        }
                        (c as usize).min(COLS - 1)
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
                    // Appears below the alien's middle; first drawn after its first step.
                    f.ashots[k] = AShot {
                        state: AShotState::Active,
                        x: ax + 7,
                        y: ay + 10,
                        steps: 1,
                        anim: 3,
                    };
                }
            }
        }
        false
    }

    /// The saucer's share of the squiggly shot's slot. Returns true if it used the slot.
    fn saucer_tick(&mut self) -> bool {
        let count = self.players[self.cur].rack.count;
        let f = &mut self.field;
        match f.saucer {
            SaucerState::None => {
                if !(f.saucer_due && f.ashots[2].steps == 0 && count >= 8) {
                    return false;
                }
                let (x, dir) = f.saucer_next;
                f.saucer = SaucerState::Flying { x, dir };
                self.sfx(Sfx::UfoOn);
            }
            SaucerState::Flying { x, dir } => {
                let nx = x + dir;
                if (SAUCER_MIN_X..=SAUCER_MAX_X).contains(&nx) {
                    f.saucer = SaucerState::Flying { x: nx, dir };
                } else {
                    self.end_saucer();
                    self.sfx(Sfx::UfoOff);
                }
            }
            SaucerState::Hit { x, ticks } => {
                let ticks = ticks - 1;
                f.saucer = SaucerState::Hit { x, ticks };
                if ticks == SAUCER_HIT_TICKS - 1 {
                    self.sfx(Sfx::UfoHit);
                } else if ticks == SAUCER_SCORE_TICK {
                    let points = SAUCER_SCORES[f.saucer_score_idx];
                    self.add_score(points);
                } else if ticks == 0 {
                    self.end_saucer();
                }
            }
        }
        true
    }

    /// Resets the saucer for its next trip ($0704). The countdown carries on.
    fn end_saucer(&mut self) {
        let f = &mut self.field;
        f.saucer = SaucerState::None;
        f.saucer_due = false;
        f.saucer_next = (SAUCER_LEFT_START, 2);
    }

    fn kill_player(&mut self, invaded: bool) {
        let f = &mut self.field;
        if matches!(f.player, PlayerState::Dying { .. }) {
            return;
        }
        // Shots and the saucer carry on; the rack, march and alien fire stop.
        f.player = PlayerState::Dying { t: 0, invaded };
        f.player_ok = false;
        f.alien_fire = false;
        f.alien_fire_delay = ALIEN_FIRE_DELAY;
        self.sfx(Sfx::PlayerDie);
    }

    /// The blow-up has finished. Returns true if the turn ended.
    fn after_death(&mut self, invaded: bool) -> bool {
        if self.demo {
            self.stop_saucer_sound();
            self.end_demo();
            return true;
        }
        let cur = self.cur;
        let p = &mut self.players[cur];
        p.lives = if invaded {
            0
        } else {
            p.lives.saturating_sub(1)
        };
        let lives = p.lives;
        let other_playing = self.num_players == 2 && self.players[1 - cur].lives > 0;
        if lives == 0 {
            self.stop_saucer_sound();
            if self.players[cur].score > self.hi_score {
                self.hi_score = self.players[cur].score;
                self.hi_changed = true;
            }
            self.mode = if self.num_players == 2 {
                Mode::PlayerOut { t: 0 }
            } else {
                Mode::GameOver { t: 0 }
            };
            true
        } else if other_playing {
            self.stop_saucer_sound();
            self.mode = Mode::SwitchWait { t: 0 };
            true
        } else {
            // Same player again: back at the left after the start delay.
            let f = &mut self.field;
            f.player_x = PLAYER_MIN_X;
            f.player = PlayerState::Waiting(PLAYER_DELAY);
            false
        }
    }

    fn stop_saucer_sound(&mut self) {
        if matches!(self.field.saucer, SaucerState::Flying { .. }) {
            self.sfx(Sfx::UfoOff);
        }
    }

    fn next_wave(&mut self) {
        self.stop_saucer_sound();
        let p = &mut self.players[self.cur];
        p.wave += 1;
        p.rack = Rack::new(wave_start_y(p.wave));
        p.shields = Shields::new();
        self.field = Field::new(PLAYER_DELAY);
        self.mode = Mode::Playing;
    }

    /// Draws the current frame.
    pub fn render(&self, s: &mut Screen) {
        s.clear();
        s.text(8, 8, "SCORE<1> HI-SCORE SCORE<2>");
        // The prompt blinks the score 4 frames on, 4 off ($08AE).
        let blink_off = matches!(self.mode, Mode::Prompt { t, .. } if (PROMPT_FRAMES - t.min(PROMPT_FRAMES)) & 4 != 0);
        for (pl, x) in [(0, 24), (1, 168)] {
            if !(blink_off && self.cur == pl) {
                s.text(x, 24, &format!("{:04}", self.players[pl].score));
            }
        }
        s.text(88, 24, &format!("{:04}", self.hi_score));
        s.text(136, 240, &format!("CREDIT {:02}", self.credits));

        match self.mode {
            Mode::Splash { t } => render_script(s, &splash_script(self.splash_animate), t),
            Mode::InsertCoin { t } => {
                render_script(s, &coin_script(self.splash_animate, self.dips.coin_info), t)
            }
            Mode::WaitStart => {
                s.text(96, 96, "PUSH");
                let msg = if self.credits < 2 {
                    "ONLY 1PLAYER  BUTTON"
                } else {
                    "1 OR 2PLAYERS BUTTON"
                };
                s.text(32, 120, msg);
            }
            Mode::Prompt { .. } => s.text(56, 112, &format!("PLAY PLAYER<{}>", self.cur + 1)),
            Mode::Playing | Mode::SwitchWait { .. } | Mode::RackClear { .. } => {
                self.render_field(s);
                self.render_lives(s);
            }
            Mode::PlayerOut { t } => {
                self.render_field(s);
                self.render_lives(s);
                let n = typed(GAME_OVER_PLAYER, t).len();
                s.text(32, 224, &GAME_OVER_PLAYER[..n]);
                if n > 18 {
                    s.text(176, 224, &(self.cur + 1).to_string());
                }
            }
            Mode::GameOver { t } => {
                self.render_field(s);
                self.render_lives(s);
                s.text(72, 56, typed(&GAME_OVER_PLAYER[..10], t));
            }
        }
    }

    fn render_lives(&self, s: &mut Screen) {
        if self.demo {
            return;
        }
        let lives = self.players[self.cur].lives;
        s.text(8, 240, &lives.to_string());
        for i in 0..lives.saturating_sub(1).min(7) {
            s.sprite(&PLAYER, 24 + 16 * i as i32, 240);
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
                s.sprite(alien_sprite(i, rack.anim[i]), rack.pos[i].0, rack.pos[i].1);
            }
        }
        if let Some((x, y, _)) = f.alien_explosion {
            s.sprite(&ALIEN_EXPLODE, x, y);
        }

        match f.player {
            PlayerState::Alive => s.sprite(&PLAYER, f.player_x, PLAYER_Y),
            // The normal image for 5 frames, then 11 changes starting with the second image.
            PlayerState::Dying { t, .. } if t < DEATH_STEP => {
                s.sprite(&PLAYER, f.player_x, PLAYER_Y)
            }
            PlayerState::Dying { t, .. } => {
                let img = 1 - ((t - DEATH_STEP) / DEATH_STEP % 2) as usize;
                s.sprite(&PLAYER_EXPLODE[img], f.player_x, PLAYER_Y);
            }
            PlayerState::Waiting(_) => {}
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
                AShotState::Active if shot.steps >= 2 => {
                    s.sprite(&ALIEN_SHOTS[k][shot.anim], shot.x, shot.y)
                }
                AShotState::Blowing { blow } if blow >= ASHOT_BLOW => {
                    s.sprite(&ALIEN_SHOTS[k][shot.anim], shot.x, shot.y)
                }
                AShotState::Blowing { .. } => s.sprite(&ASHOT_EXPLODE, shot.x - 2, shot.y + 2),
                _ => {}
            }
        }

        match f.saucer {
            SaucerState::Flying { x, .. } => s.sprite(&SAUCER, x, SAUCER_Y),
            SaucerState::Hit { x, ticks } if ticks > SAUCER_SCORE_TICK => {
                if ticks < SAUCER_HIT_TICKS {
                    s.sprite(&SAUCER_EXPLODE, x, SAUCER_Y);
                }
            }
            SaucerState::Hit { x, .. } => {
                let points = SAUCER_SCORES[f.saucer_score_idx];
                s.text(x, SAUCER_Y, &format!("{points:>3}"));
            }
            SaucerState::None => {}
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

    /// A one-player game that has just reached Playing (player still waiting to appear).
    fn started_game() -> Game {
        let mut g = Game::new(0, Dips::default());
        press(&mut g, |i| i.coin = true);
        press(&mut g, |i| i.start1 = true);
        while g.mode != Mode::Playing {
            g.update(Input::default());
        }
        g
    }

    /// Runs until the player has appeared.
    fn player_visible(g: &mut Game) {
        while g.field.player != PlayerState::Alive {
            g.update(Input::default());
        }
    }

    #[test]
    fn coin_and_start_uses_credit() {
        let mut g = Game::new(0, Dips::default());
        press(&mut g, |i| i.coin = true);
        press(&mut g, |i| i.coin = true);
        assert_eq!(g.credits, 2);
        assert_eq!(g.mode, Mode::WaitStart);
        press(&mut g, |i| i.start2 = true);
        assert_eq!(g.credits, 0);
        assert_eq!(g.num_players, 2);
        assert!(matches!(g.mode, Mode::Prompt { .. }));
    }

    #[test]
    fn start_needs_enough_credits() {
        let mut g = Game::new(0, Dips::default());
        press(&mut g, |i| i.coin = true);
        press(&mut g, |i| i.start2 = true);
        assert_eq!(g.mode, Mode::WaitStart);
        assert_eq!(g.credits, 1);
    }

    #[test]
    fn prompt_lasts_176_frames_then_player_waits_128() {
        let mut g = Game::new(0, Dips::default());
        press(&mut g, |i| i.coin = true);
        press(&mut g, |i| i.start1 = true);
        let mut frames = 1; // the frame that pressed start
        while g.mode != Mode::Playing {
            g.update(Input::default());
            frames += 1;
        }
        assert!(
            (PROMPT_FRAMES..=PROMPT_FRAMES + 2).contains(&frames),
            "{frames}"
        );
        let mut waited = 0;
        while g.field.player != PlayerState::Alive {
            g.update(Input::default());
            waited += 1;
        }
        assert_eq!(waited, PLAYER_DELAY);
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
    fn rack_bumps_drop_and_reverse_in_one_move() {
        let mut shields = Shields::new();
        let mut r = Rack::new(FIRST_WAVE_Y);
        for _ in 0..ALIENS * 2 {
            r.step(&mut shields);
        }
        assert_eq!(r.ref_x, RACK_START_X + 2);
        let x = r.ref_x;
        r.bump(true, false);
        assert_eq!(r.dx, -2);
        for _ in 0..ALIENS {
            r.step(&mut shields);
        }
        assert_eq!(r.ref_y, FIRST_WAVE_Y + 8);
        assert_eq!(r.ref_x, x - 2);
    }

    #[test]
    fn rack_reaches_right_edge_column_213() {
        let mut g = started_game();
        let mut frames = 0;
        while g.players[0].rack.dx > 0 {
            g.update(Input::default());
            frames += 1;
            assert!(frames < 20_000);
        }
        let rightmost = (0..ALIENS)
            .filter(|&i| g.players[0].rack.alive[i])
            .map(|i| g.players[0].rack.pos[i].0)
            .max()
            .unwrap();
        // Octopus/crab pixels reach cell column 13, so the bump comes at cell x 200.
        assert_eq!(rightmost, 200);
    }

    #[test]
    fn lone_alien_moves_three_right_after_a_left_bump() {
        let mut r = Rack::new(FIRST_WAVE_Y);
        r.count = 1;
        r.dx = -2;
        r.bump(false, true);
        assert_eq!(r.dx, 3);
        r.count = 2;
        r.dx = -2;
        r.bump(false, true);
        assert_eq!(r.dx, 2);
    }

    #[test]
    fn saucer_8th_and_23rd_shot_score_300() {
        assert_eq!(SAUCER_SCORES[8], 300);
        assert_eq!(SAUCER_SCORES[23 % 15], 300);
        assert_eq!(SAUCER_SCORES[38 % 15], 300);
    }

    #[test]
    fn saucer_direction_follows_removed_shots() {
        let mut g = started_game();
        g.shot_removed();
        assert_eq!(g.field.saucer_next, (SAUCER_LEFT_START, 2));
        g.shot_removed();
        assert_eq!(g.field.saucer_next, (SAUCER_RIGHT_START, -2));
    }

    #[test]
    fn saucer_timer_waits_for_the_rack_to_drop() {
        let mut g = started_game();
        run(&mut g, 300);
        assert_eq!(g.field.saucer_timer, SAUCER_TIME);
        g.players[0].rack.ref_y = FIRST_WAVE_Y + 8;
        run(&mut g, 10);
        assert!(g.field.saucer_timer < SAUCER_TIME);
    }

    #[test]
    fn reload_rate_thresholds() {
        assert_eq!(reload_rate(0), 48);
        assert_eq!(reload_rate(290), 48);
        assert_eq!(reload_rate(300), 16);
        assert_eq!(reload_rate(1090), 16);
        assert_eq!(reload_rate(1100), 11);
        assert_eq!(reload_rate(2100), 8);
        assert_eq!(reload_rate(3100), 7);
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
    fn aliens_hold_fire_until_48_frames_after_the_player_appears() {
        let mut g = started_game();
        player_visible(&mut g);
        for _ in 0..ALIEN_FIRE_DELAY - 1 {
            g.update(Input::default());
            assert!(g.field.ashots.iter().all(|s| s.state == AShotState::Idle));
        }
        assert!(!g.field.alien_fire);
        g.update(Input::default());
        assert!(g.field.alien_fire);
    }

    #[test]
    fn fire_needs_a_release_between_shots() {
        let mut g = started_game();
        player_visible(&mut g);
        let fire = Input {
            fire: true,
            ..Default::default()
        };
        g.update(fire);
        assert!(matches!(g.field.pshot, PShot::Flying { .. }));
        // Hold fire until the shot is gone: no second shot.
        while g.field.pshot != PShot::Ready {
            g.update(fire);
        }
        g.update(fire);
        assert_eq!(g.field.pshot, PShot::Ready);
        g.update(Input::default());
        g.update(fire);
        assert!(matches!(g.field.pshot, PShot::Flying { .. }));
    }

    #[test]
    fn shot_starts_at_the_barrel() {
        let mut g = started_game();
        player_visible(&mut g);
        g.update(Input {
            fire: true,
            ..Default::default()
        });
        assert_eq!(
            g.field.pshot,
            PShot::Flying {
                x: PLAYER_MIN_X + 8,
                y: PSHOT_START_Y
            }
        );
    }

    #[test]
    fn shooting_an_alien_scores() {
        let mut g = started_game();
        player_visible(&mut g);
        g.field.alien_fire = false;
        g.field.alien_fire_delay = u32::MAX;
        // Bottom-row alien 2 sits over the gap between the first two shields.
        let target = 2;
        let mut fire = true;
        for _ in 0..60 {
            g.field.player_x = g.players[0].rack.pos[target].0 - 1;
            g.update(Input {
                fire,
                ..Default::default()
            });
            fire = false;
            if g.players[0].score > 0 {
                break;
            }
        }
        assert_eq!(g.players[0].score, 10);
        assert!(!g.players[0].rack.alive[target]);
        assert_eq!(g.players[0].rack.count, ALIENS - 1);
    }

    #[test]
    fn death_lasts_60_frames_then_player_waits_at_the_left() {
        let mut g = started_game();
        player_visible(&mut g);
        g.field.player_x = 100;
        g.kill_player(false);
        let mut frames = 0;
        while matches!(g.field.player, PlayerState::Dying { .. }) {
            g.update(Input::default());
            frames += 1;
        }
        assert_eq!(frames, DEATH_FRAMES);
        assert_eq!(g.field.player, PlayerState::Waiting(PLAYER_DELAY));
        assert_eq!(g.field.player_x, PLAYER_MIN_X);
        assert_eq!(g.players[0].lives, 2);
        assert!(
            !g.field.player_ok,
            "the rack stays frozen until the player is back"
        );
    }

    #[test]
    fn invasion_ends_game() {
        let mut g = started_game();
        player_visible(&mut g);
        g.players[0].rack.ref_y = INVADED_Y + 8;
        run(&mut g, DEATH_FRAMES + 60);
        assert!(matches!(g.mode, Mode::GameOver { .. }));
        assert_eq!(g.players[0].lives, 0);
    }

    #[test]
    fn hi_score_updates_at_game_over() {
        let mut g = started_game();
        player_visible(&mut g);
        g.add_score(120);
        g.players[0].rack.ref_y = INVADED_Y + 8;
        run(&mut g, DEATH_FRAMES + 60);
        assert_eq!(g.take_hi_score_change(), Some(120));
        assert_eq!(g.take_hi_score_change(), None);
    }

    #[test]
    fn game_over_goes_to_insert_coin() {
        let mut g = started_game();
        player_visible(&mut g);
        g.players[0].rack.ref_y = INVADED_Y + 8;
        while !matches!(g.mode, Mode::GameOver { .. }) {
            g.update(Input::default());
        }
        run(&mut g, 10 * TYPE_FRAMES + LONG_DELAY + 1);
        assert!(matches!(g.mode, Mode::InsertCoin { .. }));
    }

    #[test]
    fn two_players_alternate_after_death() {
        let mut g = Game::new(0, Dips::default());
        press(&mut g, |i| i.coin = true);
        press(&mut g, |i| i.coin = true);
        press(&mut g, |i| i.start2 = true);
        while g.mode != Mode::Playing {
            g.update(Input::default());
        }
        player_visible(&mut g);
        assert_eq!(g.cur, 0);
        g.kill_player(false);
        while g.mode == Mode::Playing {
            g.update(Input::default());
        }
        assert!(matches!(g.mode, Mode::SwitchWait { .. }));
        run(&mut g, LONG_DELAY + 1);
        assert_eq!(g.cur, 1);
        assert!(matches!(g.mode, Mode::Prompt { .. }));
        assert_eq!(g.players[0].lives, 2);
        while g.mode != Mode::Playing {
            g.update(Input::default());
        }
        // After a switch the player can move at once.
        assert_eq!(g.field.player, PlayerState::Alive);
    }

    #[test]
    fn attract_runs_demo_silently_then_insert_coin() {
        let mut g = Game::new(0, Dips::default());
        run(&mut g, script_frames(&splash_script(false)) + 2);
        assert!(g.demo);
        run(&mut g, 600);
        assert_eq!(g.drain_sounds().count(), 0);
        if g.demo {
            g.kill_player(false);
            run(&mut g, DEATH_FRAMES + 2);
        }
        assert!(!g.demo);
        assert!(matches!(
            g.mode,
            Mode::InsertCoin { .. } | Mode::Splash { .. }
        ));
    }

    /// Runs the attract loop (without coins) until the given screen starts.
    fn until_mode(g: &mut Game, want: impl Fn(&Mode) -> bool) {
        for _ in 0..200_000 {
            if want(&g.mode) {
                return;
            }
            g.update(Input::default());
            if g.demo {
                g.kill_player(false); // keep the demo short
            }
        }
        panic!("never reached the wanted mode");
    }

    #[test]
    fn attract_alternates_plain_and_animated() {
        let mut g = Game::new(0, Dips::default());
        assert!(!g.splash_animate, "the first cycle is plain");
        until_mode(&mut g, |m| matches!(m, Mode::InsertCoin { .. }));
        until_mode(&mut g, |m| matches!(m, Mode::Splash { .. }));
        assert!(g.splash_animate);
        until_mode(&mut g, |m| matches!(m, Mode::InsertCoin { .. }));
        until_mode(&mut g, |m| matches!(m, Mode::Splash { .. }));
        assert!(!g.splash_animate);
    }

    #[test]
    fn splash_alien_fixes_the_y() {
        let parts = splash_script(true);
        let end = script_frames(&parts) - 1;
        let mut s = Screen::new();
        // Before the fix: the upside-down Y.
        let before = script_frames(&parts[..2]) - 1;
        render_script(&mut s, &parts, before);
        let mut upside = Screen::new();
        upside.text(120, 64, "^");
        for x in 120..128 {
            for y in 64..72 {
                assert_eq!(s.get(x, y), upside.get(x, y), "({x},{y}) before");
            }
        }
        // After: the pushed-in Y's first five columns at x 120, nothing to its right.
        render_script(&mut s, &parts, end);
        for y in 64..72 {
            for x in 120..125 {
                assert_eq!(
                    s.get(x, y),
                    ALIEN_PUSHING_Y[0].px(x - 120, y - 64),
                    "({x},{y})"
                );
            }
            for x in 125..224 {
                assert!(!s.get(x, y), "({x},{y}) should be clear");
            }
        }
        assert!(s.get(96 + 1, 64 + 1), "PLA stays");
    }

    #[test]
    fn coin_screen_shoots_the_extra_c() {
        let parts = coin_script(true, true);
        let shot_start = script_frames(&parts[..5]) + item_frames(&COIN_SHOOT_C[0]);
        let mut s = Screen::new();
        render_script(&mut s, &parts, shot_start);
        let c_lit = |s: &Screen| (0..8).any(|dx| (0..8).any(|dy| s.get(120 + dx, 112 + dy)));
        assert!(c_lit(&s), "the extra C is there before the shot");
        render_script(&mut s, &parts, shot_start + item_frames(&ShootC));
        assert!(!c_lit(&s), "the extra C is gone after the shot");
        let hit = c_shot_hit_step();
        assert!((55..75).contains(&hit), "shot falls about 60 px, got {hit}");
    }

    #[test]
    fn walks_rest_one_pixel_short_of_their_target() {
        let walk = &SPLASH_FIX_Y[0];
        let Walk { from, to, y, .. } = walk else {
            unreachable!()
        };
        let mut s = Screen::new();
        render_script(
            &mut s,
            &[std::slice::from_ref(walk)],
            item_frames(walk) + 10,
        );
        let lit: Vec<i32> = (0..W)
            .filter(|&x| (0..8).any(|dy| s.get(x, y + dy)))
            .collect();
        // The squid is lit in cell columns 4..=11; it rests at x = to + 1.
        assert_eq!(*lit.first().unwrap(), to + 1 + 4, "from {from}");
        assert_eq!(*lit.last().unwrap(), to + 1 + 11);
    }

    fn game_with(dips: Dips) -> Game {
        let mut g = Game::new(0, dips);
        press(&mut g, |i| i.coin = true);
        press(&mut g, |i| i.start1 = true);
        while g.mode != Mode::Playing {
            g.update(Input::default());
        }
        g
    }

    #[test]
    fn dip_ships_per_game() {
        for ships in 3..=6 {
            let g = game_with(Dips {
                ships,
                ..Dips::default()
            });
            assert_eq!(g.players[0].lives, ships);
        }
    }

    #[test]
    fn dip_extra_ship_at_1000() {
        let mut g = game_with(Dips {
            extra_ship_at: 1000,
            ..Dips::default()
        });
        g.add_score(990);
        assert_eq!(g.players[0].lives, 3);
        g.add_score(10);
        assert_eq!(g.players[0].lives, 4);
    }

    #[test]
    fn dip_coin_info_off_hides_the_coin_table() {
        let coin_line_shown = |coin_info: bool| {
            let parts = coin_script(false, coin_info);
            let mut s = Screen::new();
            render_script(&mut s, &parts, script_frames(&parts) - 1);
            // "*1 PLAYER  1 COIN" is at y 168.
            (0..W).any(|x| (168..176).any(|y| s.get(x, y)))
        };
        assert!(coin_line_shown(true));
        assert!(!coin_line_shown(false));
        // Without the table the screen still keeps its two-second pause.
        assert_eq!(
            script_frames(&coin_script(false, false)),
            SHORT_DELAY + 18 * TYPE_FRAMES + LONG_DELAY
        );
    }

    #[test]
    fn demo_scores_nothing() {
        let mut g = Game::new(0, Dips::default());
        run(&mut g, script_frames(&splash_script(false)) + 2);
        assert!(g.demo);
        g.add_score(100);
        assert_eq!(g.players[2].score, 0);
    }

    #[test]
    fn march_delay_shrinks_with_fewer_aliens() {
        assert_eq!(march_delay(55), 52);
        assert_eq!(march_delay(1), 5);
        assert!(march_delay(20) < march_delay(40));
    }

    #[test]
    fn render_does_not_panic_in_any_mode() {
        let mut g = Game::new(0, Dips::default());
        let mut s = Screen::new();
        for _ in 0..3000 {
            g.update(Input::default());
            g.render(&mut s);
        }
        press(&mut g, |i| i.coin = true);
        press(&mut g, |i| i.coin = true);
        press(&mut g, |i| i.start2 = true);
        for n in 0..20_000u32 {
            g.update(Input {
                fire: n % 2 == 0,
                right: (n / 200) % 2 == 0,
                left: (n / 200) % 2 == 1,
                ..Default::default()
            });
            g.render(&mut s);
        }
    }
}
