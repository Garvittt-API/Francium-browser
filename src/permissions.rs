//! Remembered answers to the permission card, stored in `permissions.json`.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::shields::web_origin;

/// Permission name, then origin, then `true` for allow and `false` for block.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Permissions {
    decisions: BTreeMap<String, BTreeMap<String, bool>>,
}

impl Permissions {
    /// `None` means the user has not answered: ask, never assume.
    pub fn decision(&self, name: &str, origin: &str) -> Option<bool> {
        self.decisions.get(name)?.get(origin).copied()
    }

    pub fn remember(&mut self, name: &str, origin: &str, allow: bool) {
        self.decisions
            .entry(name.to_string())
            .or_default()
            .insert(origin.to_string(), allow);
    }

    pub fn forget(&mut self, name: &str, origin: &str) {
        if let Some(origins) = self.decisions.get_mut(name) {
            origins.remove(origin);
            if origins.is_empty() {
                self.decisions.remove(name);
            }
        }
    }

    /// Saved answers for one permission, ordered by origin.
    pub fn saved(&self, name: &str) -> Vec<(&str, bool)> {
        self.decisions
            .get(name)
            .into_iter()
            .flatten()
            .map(|(origin, allow)| (origin.as_str(), *allow))
            .collect()
    }

    pub fn to_value(&self) -> Value {
        let names: BTreeMap<&str, BTreeMap<&str, &str>> = self
            .decisions
            .iter()
            .map(|(name, origins)| {
                let origins = origins
                    .iter()
                    .map(|(origin, allow)| {
                        (origin.as_str(), if *allow { "allow" } else { "block" })
                    })
                    .collect();
                (name.as_str(), origins)
            })
            .collect();
        json!(names)
    }

    /// Anything unreadable is ignored, which means the user is asked again.
    pub fn from_value(value: &Value) -> Self {
        let mut permissions = Self::default();
        for (name, origins) in value.as_object().into_iter().flatten() {
            for (origin, answer) in origins.as_object().into_iter().flatten() {
                let allow = match answer.as_str() {
                    Some("allow") => true,
                    Some("block") => false,
                    _ => continue,
                };
                if let Some(origin) = web_origin(origin) {
                    permissions.remember(name, &origin, allow);
                }
            }
        }
        permissions
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_round_trip_and_unknown_sites_are_not_granted() {
        let mut permissions = Permissions::default();
        permissions.remember("notifications", "https://a.example", true);
        permissions.remember("notifications", "https://b.example", false);
        let loaded = Permissions::from_value(&permissions.to_value());
        assert_eq!(loaded, permissions);
        assert_eq!(
            loaded.decision("notifications", "https://a.example"),
            Some(true)
        );
        assert_eq!(
            loaded.decision("notifications", "https://b.example"),
            Some(false)
        );
        assert_eq!(loaded.decision("notifications", "https://c.example"), None);
        let mut edited = loaded.clone();
        edited.forget("notifications", "https://a.example");
        assert_eq!(edited.decision("notifications", "https://a.example"), None);
        assert_eq!(
            edited.saved("notifications"),
            [("https://b.example", false)]
        );
        edited.forget("notifications", "https://b.example");
        assert_eq!(edited, Permissions::default());
        let junk = json!({"notifications": {"https://a.example": "yes", "x": "allow"}});
        assert_eq!(Permissions::from_value(&junk), Permissions::default());
    }
}
