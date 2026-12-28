//! Updates: what counts as a new version, when to look for one, and when to ask
//! about it. Nothing here goes online.
//!
//! The page of the project has a small file about the newest version, the
//! offer. It is signed with a key that only the person who releases has, so
//! nobody else can hand out a program, not even with the password for the page.

use std::fmt;

use serde::Deserialize;

/// Where the offer is.
pub const PAGE: &str = "karim-khiami.github.io";
pub const OFFER: &str = "/tidebar-downloads/update.toml";
/// Where the program is.
pub const STORE: &str = "github.com";
/// For people, if an update doesn't work.
pub const WEBSITE: &str = "https://karim-khiami.github.io/tidebar-downloads/";

/// The public half of the key of `tools/sign.py`: x and y of a point on P-256.
pub const KEY: &str = "f26fde453d532d6f656550c2658dd9ef952436eb59c659267a609c7fb7ee6b854f02976da3161370b99d64558c3585ab38083dacfabf0ae1e6d54867de435510";

/// The program has 2 MB, so anything near this is a mistake.
pub const LARGEST: usize = 50_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version([u32; 3]);

impl Version {
    pub fn parse(text: &str) -> Option<Self> {
        let parts: Option<Vec<u32>> = text.trim().split('.').map(|p| p.parse().ok()).collect();
        Some(Self(parts?.try_into().ok()?))
    }

    /// The version of this program.
    pub fn own() -> Self {
        Self::parse(env!("CARGO_PKG_VERSION")).expect("Cargo.toml has a version with three numbers")
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [major, minor, patch] = self.0;
        write!(f, "{major}.{minor}.{patch}")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    pub version: Version,
    pub size: usize,
    pub sha256: [u8; 32],
    pub signature: [u8; 64],
}

impl Offer {
    /// Reads it. Whether the signature is right is a question for Windows.
    pub fn from_text(text: &str) -> Result<Self, String> {
        #[derive(Deserialize)]
        struct File {
            version: String,
            size: usize,
            sha256: String,
            signature: String,
        }
        let file: File = toml::from_str(text).map_err(|e| format!("the offer: {}", e.message()))?;
        let bad = |what: &str| format!("the offer has a wrong {what}");
        Ok(Self {
            version: Version::parse(&file.version).ok_or_else(|| bad("version"))?,
            size: Some(file.size).filter(|s| *s <= LARGEST).ok_or_else(|| bad("size"))?,
            sha256: from_hex(&file.sha256).ok_or_else(|| bad("checksum"))?,
            signature: from_hex(&file.signature).ok_or_else(|| bad("signature"))?,
        })
    }

    /// What the signature is about. `tools/sign.py` makes the same text.
    pub fn signed_text(&self) -> String {
        let sum: String = self.sha256.iter().map(|b| format!("{b:02x}")).collect();
        format!("tidebar {} {} {sum}", self.version, self.size)
    }

    /// The address of the program, below `STORE`. It is made from the version,
    /// so an offer can't point to another place.
    pub fn path(&self) -> String {
        format!("/Karim-Khiami/tidebar-downloads/releases/download/v{}/tidebar.exe", self.version)
    }
}

pub fn from_hex<const N: usize>(text: &str) -> Option<[u8; N]> {
    let digits = text.trim().as_bytes();
    if digits.len() != N * 2 {
        return None;
    }
    let mut bytes = [0; N];
    for (byte, pair) in bytes.iter_mut().zip(digits.chunks(2)) {
        let digit = |d: u8| char::from(d).to_digit(16);
        *byte = (digit(pair[0])? * 16 + digit(pair[1])?) as u8;
    }
    Some(bytes)
}

/// Where new versions come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Source {
    /// Not at all: `--try`, or a file that isn't the installed one.
    #[default]
    Nowhere,
    Web,
    /// A folder, for the test. It looks at once.
    Folder,
}

/// How a look for a new version went, or an update.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Found {
    Nothing,
    /// The new program is on this PC, and it is the one that was signed.
    Ready(Version),
    /// No network, or an answer that makes no sense.
    Failed,
    /// The user wanted the update, but it couldn't start.
    Stuck,
}

/// Minutes until the first look. The start of the PC is busy enough.
const FIRST: u32 = 2;
const HOUR: u32 = 60;
const DAY: u32 = 24 * HOUR;

#[derive(Debug)]
pub struct Updates {
    source: Source,
    /// Until the next look.
    minutes: u32,
    ready: Option<Version>,
    /// The user knows about it since the last look.
    asked: bool,
}

impl Updates {
    pub fn new(source: Source) -> Self {
        Self { source, minutes: FIRST, ready: None, asked: false }
    }

    /// Call it once a minute. Is it time to look for a new version?
    pub fn minute(&mut self) -> bool {
        self.minutes = self.minutes.saturating_sub(1);
        let now = self.source != Source::Nowhere && self.minutes == 0;
        if now {
            self.minutes = DAY;
        }
        now
    }

    pub fn learn(&mut self, found: Found) {
        match found {
            Found::Ready(version) => (self.ready, self.asked) = (Some(version), false),
            Found::Nothing | Found::Stuck => self.ready = None,
            Found::Failed => self.minutes = HOUR,
        }
    }

    pub fn forget(&mut self) {
        self.ready = None;
    }

    pub fn ready(&self) -> Option<Version> {
        self.ready
    }

    /// The version to ask about. Every look asks only once, so "Later" means
    /// tomorrow.
    pub fn question(&mut self) -> Option<Version> {
        let new = self.ready.filter(|_| !self.asked);
        self.asked = true;
        new
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(version: &str, size: u64) -> String {
        let (sum, signature) = ("0a".repeat(32), "0b".repeat(64));
        format!(
            "version = \"{version}\"\nsize = {size}\nsha256 = \"{sum}\"\nsignature = \"{signature}\""
        )
    }

    #[test]
    fn versions_are_compared_as_numbers() {
        let v = |text| Version::parse(text).unwrap();
        assert!(v("0.10.0") > v("0.9.9") && v("1.0.0") > v("0.99.99"));
        assert!(v("0.4.0") == v(" 0.4.0\n") && v("0.4.0").to_string() == "0.4.0");
        for wrong in ["", "1", "1.2", "1.2.3.4", "1.2.x", "1.2.-3", "../1.2.3"] {
            assert_eq!(Version::parse(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn an_offer_names_only_the_version() {
        let offer = Offer::from_text(&text("1.2.3", 5)).unwrap();
        assert_eq!(offer.signed_text(), format!("tidebar 1.2.3 5 {}", "0a".repeat(32)));
        assert!(offer.path().ends_with("/releases/download/v1.2.3/tidebar.exe"));
    }

    #[test]
    fn a_strange_offer_is_refused() {
        assert!(Offer::from_text("<html>404</html>").is_err());
        assert!(Offer::from_text(&text("1.2.3/../x", 5)).is_err());
        assert!(Offer::from_text(&text("1.2.3", 60_000_000)).is_err());
        assert!(Offer::from_text(&text("1.2.3", 5).replace("0a0a", "0a")).is_err());
        assert!(Offer::from_text(&text("1.2.3", 5).replace("0b0b", "0bzz")).is_err());
        assert!(from_hex::<64>(KEY).is_some());
    }

    #[test]
    fn it_looks_after_the_start_and_then_once_a_day() {
        let mut updates = Updates::new(Source::Web);
        let looks =
            |updates: &mut Updates, minutes: u32| (0..minutes).filter(|_| updates.minute()).count();
        assert_eq!(looks(&mut updates, FIRST), 1);
        assert_eq!(looks(&mut updates, DAY - 1), 0);
        assert_eq!(looks(&mut updates, 1), 1);
        // Without a network it tries again after an hour.
        updates.learn(Found::Failed);
        assert_eq!(looks(&mut updates, HOUR), 1);
        assert_eq!(looks(&mut Updates::new(Source::Nowhere), 3 * DAY), 0);
    }

    #[test]
    fn every_look_asks_once() {
        let mut updates = Updates::new(Source::Web);
        assert_eq!(updates.question(), None);
        let new = Version::parse("9.9.9").unwrap();
        updates.learn(Found::Ready(new));
        assert_eq!((updates.question(), updates.question()), (Some(new), None));
        assert_eq!(updates.ready(), Some(new), "the menu still offers it");
        // No network the next day doesn't take it away, and a good look asks again.
        updates.learn(Found::Failed);
        assert_eq!((updates.question(), updates.ready()), (None, Some(new)));
        updates.learn(Found::Ready(new));
        assert_eq!(updates.question(), Some(new));
        updates.learn(Found::Nothing);
        assert_eq!((updates.question(), updates.ready()), (None, None));
    }
}
