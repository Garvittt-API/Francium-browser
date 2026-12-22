//! Per-site shield exceptions, stored in `exceptions.json`.

use std::collections::BTreeSet;

use serde_json::{Value, json};
use url::Url;

/// Origins for which blocking is switched off, one list per rule category.
/// The "Disable blocking on this site" switch adds an origin to all three.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShieldExceptions {
    pub ads: BTreeSet<String>,
    pub trackers: BTreeSet<String>,
    pub cookies: BTreeSet<String>,
}

/// The `scheme://host[:port]` of a web address, or `None` for anything else.
pub fn web_origin(input: &str) -> Option<String> {
    let url = Url::parse(input).ok()?;
    matches!(url.scheme(), "http" | "https").then(|| url.origin().ascii_serialization())
}

impl ShieldExceptions {
    pub fn set(&mut self, origin: &str, enabled: bool) {
        for list in [&mut self.ads, &mut self.trackers, &mut self.cookies] {
            if enabled {
                list.insert(origin.to_string());
            } else {
                list.remove(origin);
            }
        }
    }

    pub fn contains(&self, origin: &str) -> bool {
        self.ads.contains(origin) || self.trackers.contains(origin) || self.cookies.contains(origin)
    }

    /// Every excepted origin, sorted, without duplicates.
    pub fn origins(&self) -> Vec<&str> {
        let all: BTreeSet<&str> = [&self.ads, &self.trackers, &self.cookies]
            .into_iter()
            .flatten()
            .map(String::as_str)
            .collect();
        all.into_iter().collect()
    }

    pub fn to_value(&self) -> Value {
        json!({ "ads": self.ads, "trackers": self.trackers, "cookies": self.cookies })
    }

    /// Unknown or malformed entries are dropped rather than failing startup.
    pub fn from_value(value: &Value) -> Self {
        let list = |key: &str| {
            value[key]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .filter_map(web_origin)
                .collect()
        };
        Self {
            ads: list("ads"),
            trackers: list("trackers"),
            cookies: list("cookies"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_and_unset_round_trip_through_json() {
        let mut exceptions = ShieldExceptions::default();
        exceptions.set("https://example.com", true);
        exceptions.set("https://example.com", true);
        exceptions.set("http://localhost:8080", true);

        let text = exceptions.to_value().to_string();
        let loaded = ShieldExceptions::from_value(&serde_json::from_str(&text).unwrap());
        assert_eq!(loaded, exceptions);
        assert!(loaded.contains("https://example.com"));
        assert!(!loaded.contains("https://example.org"));
        assert_eq!(
            loaded.origins(),
            ["http://localhost:8080", "https://example.com"]
        );
        for key in ["ads", "trackers", "cookies"] {
            assert_eq!(loaded.to_value()[key].as_array().unwrap().len(), 2);
        }

        exceptions.set("https://example.com", false);
        exceptions.set("http://localhost:8080", false);
        let text = exceptions.to_value().to_string();
        let loaded = ShieldExceptions::from_value(&serde_json::from_str(&text).unwrap());
        assert_eq!(loaded, ShieldExceptions::default());
    }

    #[test]
    fn only_web_origins_are_accepted() {
        assert_eq!(
            web_origin("https://Example.com:443/path?q"),
            Some("https://example.com".to_string())
        );
        assert_eq!(web_origin("file:///c:/x"), None);
        assert_eq!(web_origin("about:blank"), None);
        let loaded = ShieldExceptions::from_value(&json!({"ads": ["nonsense", 3]}));
        assert_eq!(loaded, ShieldExceptions::default());
    }
}
