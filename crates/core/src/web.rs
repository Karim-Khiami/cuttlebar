//! Searching the web from Start. Cuttlebar only makes the address. The browser
//! opens it, and nothing leaves the PC before that.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Engine {
    #[default]
    Off,
    DuckDuckGo,
    Google,
    Bing,
}

impl Engine {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::DuckDuckGo => "DuckDuckGo",
            Self::Google => "Google",
            Self::Bing => "Bing",
        }
    }

    /// `None` while it is off, or without anything to search for.
    pub fn address(self, words: &str) -> Option<String> {
        let start = match self {
            Self::Off => return None,
            Self::DuckDuckGo => "https://duckduckgo.com/?q=",
            Self::Google => "https://www.google.com/search?q=",
            Self::Bing => "https://www.bing.com/search?q=",
        };
        let words = words.trim();
        (!words.is_empty()).then(|| format!("{start}{}", escaped(words)))
    }
}

/// Everything but the letters and signs that an address may always contain.
fn escaped(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            out.push(byte.into());
        } else {
            out += &format!("%{byte:02X}");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_become_an_address() {
        let google = Engine::Google.address("  50% of 3 & 4\" ").unwrap();
        assert_eq!(google, "https://www.google.com/search?q=50%25%20of%203%20%26%204%22");
        let duck = Engine::DuckDuckGo.address("grüße").unwrap();
        assert_eq!(duck, "https://duckduckgo.com/?q=gr%C3%BC%C3%9Fe");
        assert_eq!(Engine::Bing.address("   "), None);
        assert_eq!(Engine::Off.address("tides"), None);
    }
}
