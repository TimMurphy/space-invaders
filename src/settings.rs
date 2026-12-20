//! The operator settings that the original set with DIP switches inside the cabinet, read
//! from a `settings` file in the game's data folder.

use std::path::Path;
use std::{fs, io};

pub const FILE: &str = "settings";

/// The original's operator DIP switches (input port 2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dips {
    /// Ships per game, 3-6 (DIP3 and DIP5).
    pub ships: u32,
    /// Score that awards the extra ship: 1500 or 1000 (DIP6).
    pub extra_ship_at: u32,
    /// Show "*1 PLAYER  1 COIN" / "*2 PLAYERS 2 COINS" on the insert-coin screen (DIP7).
    pub coin_info: bool,
}

impl Default for Dips {
    /// All switches off, as the original shipped.
    fn default() -> Self {
        Dips {
            ships: 3,
            extra_ship_at: 1500,
            coin_info: true,
        }
    }
}

/// Written when no settings file exists, so the options are easy to find.
const DEFAULT_FILE: &str = "\
# Space Invaders operator settings, like the DIP switches in the original cabinet.
# Delete this file to go back to the defaults.

# Ships per game: 3, 4, 5 or 6.
ships = 3

# Score that earns the extra ship: 1500 or 1000.
extra_ship = 1500

# Show the coin table (1 PLAYER 1 COIN / 2 PLAYERS 2 COINS) on the insert-coin screen: on or off.
coin_info = on
";

/// Reads settings from text. Unknown keys and bad values are skipped (keeping that
/// setting's default) and reported in the returned warnings.
pub fn parse(text: &str) -> (Dips, Vec<String>) {
    let mut dips = Dips::default();
    let mut warnings = Vec::new();
    for (n, raw) in text.lines().enumerate() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            warnings.push(format!("line {}: expected `name = value`", n + 1));
            continue;
        };
        let (key, value) = (
            key.trim().to_ascii_lowercase(),
            value.trim().to_ascii_lowercase(),
        );
        let ok = match key.as_str() {
            "ships" => match value.parse() {
                Ok(v @ 3..=6) => {
                    dips.ships = v;
                    true
                }
                _ => false,
            },
            "extra_ship" => match value.as_str() {
                "1500" => {
                    dips.extra_ship_at = 1500;
                    true
                }
                "1000" => {
                    dips.extra_ship_at = 1000;
                    true
                }
                _ => false,
            },
            "coin_info" => match value.as_str() {
                "on" | "yes" | "true" => {
                    dips.coin_info = true;
                    true
                }
                "off" | "no" | "false" => {
                    dips.coin_info = false;
                    true
                }
                _ => false,
            },
            _ => {
                warnings.push(format!("line {}: unknown setting `{key}`", n + 1));
                continue;
            }
        };
        if !ok {
            warnings.push(format!(
                "line {}: bad value `{value}` for `{key}`; using the default",
                n + 1
            ));
        }
    }
    (dips, warnings)
}

/// Loads the settings file. If there is none, writes one with the defaults (so it's easy
/// to find and edit) and uses the defaults.
pub fn load(path: &Path) -> (Dips, Vec<String>) {
    match fs::read_to_string(path) {
        Ok(text) => parse(&text),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let mut warnings = Vec::new();
            let written = path
                .parent()
                .map_or(Ok(()), fs::create_dir_all)
                .and_then(|()| fs::write(path, DEFAULT_FILE));
            if let Err(e) = written {
                warnings.push(format!("couldn't create {}: {e}", path.display()));
            }
            (Dips::default(), warnings)
        }
        Err(e) => (
            Dips::default(),
            vec![format!(
                "couldn't read {}: {e}; using the defaults",
                path.display()
            )],
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_file_parses_to_defaults() {
        assert_eq!(parse(DEFAULT_FILE), (Dips::default(), vec![]));
    }

    #[test]
    fn reads_every_setting() {
        let (d, w) = parse("ships = 5\nextra_ship=1000\n  COIN_INFO = Off  # comment\n");
        assert!(w.is_empty(), "{w:?}");
        assert_eq!(
            d,
            Dips {
                ships: 5,
                extra_ship_at: 1000,
                coin_info: false
            }
        );
    }

    #[test]
    fn bad_values_keep_defaults_and_warn() {
        let (d, w) =
            parse("ships = 9\nextra_ship = 2000\ncoin_info = maybe\nlives = 3\nnonsense\n");
        assert_eq!(d, Dips::default());
        assert_eq!(w.len(), 5, "{w:?}");
    }

    #[test]
    fn missing_file_is_created_with_defaults() {
        let dir = std::env::temp_dir().join(format!("si-settings-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join(FILE);
        let (d, w) = load(&path);
        assert_eq!(d, Dips::default());
        assert!(w.is_empty(), "{w:?}");
        assert_eq!(fs::read_to_string(&path).unwrap(), DEFAULT_FILE);
        fs::write(&path, "ships = 6\n").unwrap();
        assert_eq!(load(&path).0.ships, 6);
        fs::remove_dir_all(&dir).unwrap();
    }
}
