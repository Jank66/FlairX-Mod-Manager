use std::path::{Path, PathBuf};

/// A game supported by XXMI.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Game {
    Zzz,
    Wuthering,
    StarRail,
    Genshin,
    Honkai3,
    Endfield,
}

impl Game {
    /// In the order of `SelectedGameIndex` in `Settings.json`, which counts
    /// from 1; 0 stands for no game.
    pub const ALL: [Game; 6] =
        [Game::Genshin, Game::Honkai3, Game::StarRail, Game::Wuthering, Game::Zzz, Game::Endfield];

    pub fn from_index(index: usize) -> Option<Game> {
        index.checked_sub(1).and_then(|i| Self::ALL.get(i)).copied()
    }

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|g| *g == self).map_or(0, |i| i + 1)
    }

    pub fn tag(self) -> &'static str {
        match self {
            Game::Zzz => "ZZMI",
            Game::Wuthering => "WWMI",
            Game::StarRail => "SRMI",
            Game::Genshin => "GIMI",
            Game::Honkai3 => "HIMI",
            Game::Endfield => "EFMI",
        }
    }

    /// How the program of the game is called, in small letters.
    pub fn programs(self) -> &'static [&'static str] {
        match self {
            Game::Genshin => &["genshinimpact.exe", "yuanshen.exe"],
            Game::Honkai3 => &["bh3.exe"],
            Game::StarRail => &["starrail.exe"],
            Game::Wuthering => &["client-win64-shipping.exe"],
            Game::Zzz => &["zenlesszonezero.exe"],
            Game::Endfield => &["endfield.exe"],
        }
    }

    pub fn is_program(self, name: &str) -> bool {
        self.programs().iter().any(|p| p.eq_ignore_ascii_case(name))
    }

    /// Prefix of the per-game files in `Settings`.
    pub fn short(self) -> &'static str {
        &self.tag()[..2]
    }

    pub fn title(self) -> &'static str {
        match self {
            Game::Zzz => "Zenless Zone Zero",
            Game::Wuthering => "Wuthering Waves",
            Game::StarRail => "Honkai: Star Rail",
            Game::Genshin => "Genshin Impact",
            Game::Honkai3 => "Honkai Impact 3rd",
            Game::Endfield => "Arknights: Endfield",
        }
    }

    /// GameBanana game id and the category that holds its characters.
    pub fn gamebanana(self) -> (u32, u32) {
        match self {
            Game::Zzz => (19567, 30305),
            Game::Wuthering => (20357, 29524),
            Game::StarRail => (18366, 22832),
            Game::Genshin => (8552, 18140),
            Game::Honkai3 => (10349, 23620),
            Game::Endfield => (21842, 42770),
        }
    }

    /// The folder of this game below an XXMI root.
    pub fn dir(self, xxmi_root: &Path) -> PathBuf {
        xxmi_root.join(self.tag())
    }
}
