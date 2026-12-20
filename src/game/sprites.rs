//! Sprite bitmaps, drawn as `#` (lit) and `.` (unlit), top row first.
//!
//! Every bitmap is generated from the original ROM data (addresses noted on each).

/// A monochrome bitmap. Every row must have the same width.
pub struct Sprite {
    pub rows: &'static [&'static str],
}

impl Sprite {
    pub const fn new(rows: &'static [&'static str]) -> Self {
        Sprite { rows }
    }

    pub fn width(&self) -> i32 {
        self.rows[0].len() as i32
    }

    pub fn height(&self) -> i32 {
        self.rows.len() as i32
    }

    /// Whether the pixel at (x, y) inside the sprite is lit. Out of range is unlit.
    pub fn px(&self, x: i32, y: i32) -> bool {
        if x < 0 || y < 0 || y >= self.height() || x >= self.width() {
            return false;
        }
        self.rows[y as usize].as_bytes()[x as usize] == b'#'
    }

    /// Every lit pixel as (x, y) inside the sprite.
    pub fn pixels(&self) -> impl Iterator<Item = (i32, i32)> + '_ {
        self.rows.iter().enumerate().flat_map(|(y, row)| {
            row.bytes()
                .enumerate()
                .filter(|&(_, b)| b == b'#')
                .map(move |(x, _)| (x as i32, y as i32))
        })
    }
}

/// Whether sprite `a` drawn at (ax, ay) shares a lit pixel with sprite `b` drawn at (bx, by).
pub fn overlap(a: &Sprite, ax: i32, ay: i32, b: &Sprite, bx: i32, by: i32) -> bool {
    a.pixels().any(|(x, y)| b.px(ax + x - bx, ay + y - by))
}

/// The player's cannon, in a 16-pixel cell. ROM $1C60.
pub static PLAYER: Sprite = Sprite::new(&[
    "........#.......",
    ".......###......",
    ".......###......",
    "...###########..",
    "..#############.",
    "..#############.",
    "..#############.",
    "..#############.",
]);

/// Player blowing up, two alternating images. ROM $1C70.
pub static PLAYER_EXPLODE: [Sprite; 2] = [
    Sprite::new(&[
        "......#.........",
        "...........#....",
        "......#.#.#.....",
        "...#..#.........",
        ".......##.##....",
        ".#...#.##.#.#...",
        "...########..#..",
        "..##########.#.#",
    ]),
    Sprite::new(&[
        "...#.........#..",
        "#.....#....##..#",
        "...#....##......",
        "......#.......#.",
        ".#..#.##..##...#",
        "..#....###...#..",
        "...#########....",
        "..##.#######..#.",
    ]),
];

/// Top row, 30 points, in a 16-pixel cell. ROM $1C20 / $1C50.
pub static SQUID: [Sprite; 2] = [
    Sprite::new(&[
        ".......##.......",
        "......####......",
        ".....######.....",
        "....##.##.##....",
        "....########....",
        "......#..#......",
        ".....#.##.#.....",
        "....#.#..#.#....",
    ]),
    Sprite::new(&[
        ".......##.......",
        "......####......",
        ".....######.....",
        "....##.##.##....",
        "....########....",
        ".....#.##.#.....",
        "....#......#....",
        ".....#....#.....",
    ]),
];

/// Middle rows, 20 points. ROM $1C10 / $1C40.
pub static CRAB: [Sprite; 2] = [
    Sprite::new(&[
        ".....#.....#....",
        "...#..#...#..#..",
        "...#.#######.#..",
        "...###.###.###..",
        "...###########..",
        "....#########...",
        ".....#.....#....",
        "....#.......#...",
    ]),
    Sprite::new(&[
        ".....#.....#....",
        "......#...#.....",
        ".....#######....",
        "....##.###.##...",
        "...###########..",
        "...#.#######.#..",
        "...#.#.....#.#..",
        "......##.##.....",
    ]),
];

/// Bottom rows, 10 points. ROM $1C00 / $1C30.
pub static OCTOPUS: [Sprite; 2] = [
    Sprite::new(&[
        "......####......",
        "...##########...",
        "..############..",
        "..###..##..###..",
        "..############..",
        ".....##..##.....",
        "....##.##.##....",
        "..##........##..",
    ]),
    Sprite::new(&[
        "......####......",
        "...##########...",
        "..############..",
        "..###..##..###..",
        "..############..",
        "....###..###....",
        "...##..##..##...",
        "....##....##....",
    ]),
];

/// An alien blowing up, in its 16-pixel cell. ROM $1CC0.
pub static ALIEN_EXPLODE: Sprite = Sprite::new(&[
    ".....#...#......",
    "..#...#.#...#...",
    "...#.......#....",
    "....#.....#.....",
    ".##.........##..",
    "....#.....#.....",
    "...#..#.#..#....",
    "..#..#...#..#...",
]);

/// The mystery ship, in a 24-pixel cell. ROM $1D64.
pub static SAUCER: Sprite = Sprite::new(&[
    "........................",
    ".........######.........",
    ".......##########.......",
    "......############......",
    ".....##.##.##.##.##.....",
    "....################....",
    "......###..##..###......",
    ".......#........#.......",
]);

/// The mystery ship blowing up. ROM $1D7C.
pub static SAUCER_EXPLODE: Sprite = Sprite::new(&[
    "...#..#.#......#.#..#...",
    "....#........##....#....",
    ".#.#...####...##........",
    "......#######..###..#...",
    ".....###.#.#.#..###..#..",
    "...#...#####...##.......",
    ".#......#.#...##...#....",
    "...#...#...#....#.......",
]);

/// One shield, 22x16. ROM $1D20.
pub static SHIELD: Sprite = Sprite::new(&[
    "....##############....",
    "...################...",
    "..##################..",
    ".####################.",
    "######################",
    "######################",
    "######################",
    "######################",
    "######################",
    "######################",
    "######################",
    "######################",
    "#######.......########",
    "######.........#######",
    "#####...........######",
    "#####...........######",
]);

/// The player's shot blowing up. ROM $1C91.
pub static PSHOT_EXPLODE: Sprite = Sprite::new(&[
    "#...#..#", "..#...#.", ".######.", "########", "########", ".######.", "..#..#..", "#..#...#",
]);

/// An alien shot blowing up. ROM $1CDC.
pub static ASHOT_EXPLODE: Sprite = Sprite::new(&[
    "..#...", "#...#.", "..##.#", ".####.", "#.###.", ".#####", "#.###.", ".#.#.#",
]);

/// The three alien shot types, 4 animation frames each: rolling (ROM $1CEE),
/// plunger ($1CE2) and squiggly ($1CD0).
pub static ALIEN_SHOTS: [[Sprite; 4]; 3] = [
    [
        Sprite::new(&[".#.", ".#.", ".#.", ".#.", ".#.", ".#.", ".#.", "..."]),
        Sprite::new(&[".#.", ".#.", "##.", ".##", ".#.", "##.", ".##", "..."]),
        Sprite::new(&[".#.", ".#.", ".#.", ".#.", ".#.", ".#.", ".#.", "..."]),
        Sprite::new(&[".##", "##.", ".#.", ".##", "##.", ".#.", ".#.", "..."]),
    ],
    [
        Sprite::new(&[".#.", ".#.", ".#.", ".#.", ".#.", "###", "...", "..."]),
        Sprite::new(&[".#.", ".#.", ".#.", "###", ".#.", ".#.", "...", "..."]),
        Sprite::new(&[".#.", ".#.", "###", ".#.", ".#.", ".#.", "...", "..."]),
        Sprite::new(&["###", ".#.", ".#.", ".#.", ".#.", ".#.", "...", "..."]),
    ],
    [
        Sprite::new(&[".#.", "#..", ".#.", "..#", ".#.", "#..", ".#.", "..."]),
        Sprite::new(&["#..", ".#.", "..#", ".#.", "#..", ".#.", "..#", "..."]),
        Sprite::new(&[".#.", "..#", ".#.", "#..", ".#.", "..#", ".#.", "..."]),
        Sprite::new(&["..#", ".#.", "#..", ".#.", "..#", ".#.", "#..", "..."]),
    ],
];

/// Splash: alien dragging the upside-down Y away. ROM $1BA0 / $1BD0.
pub static ALIEN_UPSIDE_Y: [Sprite; 2] = [
    Sprite::new(&[
        "..........##....",
        "...#.....####...",
        "...#....######..",
        "...###.##.##.##.",
        "...#..#########.",
        "..#.#...#.##.#..",
        ".#...#.#......#.",
        ".#...#..#....#..",
    ]),
    Sprite::new(&[
        "..........##....",
        "....#....####...",
        "....#...######..",
        "....##.##.##.##.",
        "....#.#########.",
        "...#.#...#..#...",
        "..#...#.#.##.#..",
        "..#...##.#..#.#.",
    ]),
];

/// Splash: alien pushing the correct Y into place. ROM $1F80 / $1FB0.
pub static ALIEN_PUSHING_Y: [Sprite; 2] = [
    Sprite::new(&[
        "..........##....",
        "#...#....####...",
        "#...##..######..",
        ".#.#.####.##.##.",
        "..#...#########.",
        "..#.....#.##.#..",
        "..#....#......#.",
        "..#.....#....#..",
    ]),
    Sprite::new(&[
        "..........##....",
        ".#...#...####...",
        ".#...##.######..",
        "..#.#.###.##.##.",
        "...#..#########.",
        "...#.....#..#...",
        "...#....#.##.#..",
        "...#...#.#..#.#.",
    ]),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn all() -> Vec<(&'static str, &'static Sprite)> {
        let mut v: Vec<(&str, &Sprite)> = vec![
            ("PLAYER", &PLAYER),
            ("ALIEN_EXPLODE", &ALIEN_EXPLODE),
            ("SAUCER", &SAUCER),
            ("SAUCER_EXPLODE", &SAUCER_EXPLODE),
            ("SHIELD", &SHIELD),
            ("PSHOT_EXPLODE", &PSHOT_EXPLODE),
            ("ASHOT_EXPLODE", &ASHOT_EXPLODE),
        ];
        for s in PLAYER_EXPLODE
            .iter()
            .chain(&SQUID)
            .chain(&CRAB)
            .chain(&OCTOPUS)
        {
            v.push(("frame", s));
        }
        for kind in &ALIEN_SHOTS {
            for s in kind {
                v.push(("shot", s));
            }
        }
        v
    }

    #[test]
    fn rows_are_rectangular_and_eight_tall() {
        for (name, s) in all() {
            let w = s.rows[0].len();
            for row in s.rows {
                assert_eq!(row.len(), w, "{name}: ragged row {row:?}");
                assert!(
                    row.bytes().all(|b| b == b'#' || b == b'.'),
                    "{name}: bad char"
                );
            }
            if name != "SHIELD" {
                assert_eq!(s.height(), 8, "{name}");
            }
        }
    }

    #[test]
    fn rom_sizes() {
        for s in SQUID.iter().chain(&CRAB).chain(&OCTOPUS) {
            assert_eq!(s.width(), 16);
        }
        assert_eq!(PLAYER.width(), 16);
        assert_eq!(SAUCER.width(), 24);
        assert_eq!(SHIELD.width(), 22);
        assert_eq!(SHIELD.height(), 16);
    }
}
