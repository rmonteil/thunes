//! Official-rates feed kept in the vault, figures already seen by the user and
//! changes still to show (see `crate::rules::changes`).

use chrono::NaiveDate;

use super::Store;
use crate::error::{Error, Result};
use crate::rules::changes::{self, RuleChange, Snapshot};
use crate::rules::feed::{self, Feed};

const FEED_KEY: &str = "rules_feed";
const FEED_CHECKED_KEY: &str = "rules_feed_checked";
const SEEN_KEY: &str = "rules_seen";
const CHANGES_KEY: &str = "rules_changes";

impl Store {
    fn json_setting<T: serde::de::DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        Ok(self
            .get_setting(key)?
            .and_then(|v| serde_json::from_str(&v).ok()))
    }

    /// Last official-rates feed downloaded (already validated).
    pub fn rules_feed(&self) -> Result<Option<Feed>> {
        self.json_setting(FEED_KEY)
    }

    /// Installs the feed kept in the vault (at unlock).
    pub fn install_rules_feed(&self) -> Result<()> {
        match self.rules_feed()? {
            Some(f) => {
                if feed::install(f).is_err() {
                    feed::clear();
                }
            }
            None => feed::clear(),
        }
        Ok(())
    }

    /// Saves and installs a downloaded feed after validating it.
    pub fn save_rules_feed(&self, f: &Feed, today: NaiveDate) -> Result<()> {
        f.validate().map_err(Error::Invalid)?;
        self.set_setting(FEED_KEY, &serde_json::to_string(f).expect("JSON"))?;
        self.set_rules_feed_checked(today)?;
        feed::install(f.clone()).map_err(Error::Invalid)
    }

    /// Day the feed was last downloaded.
    pub fn rules_feed_checked(&self) -> Result<Option<NaiveDate>> {
        Ok(self
            .get_setting(FEED_CHECKED_KEY)?
            .and_then(|v| v.parse().ok()))
    }

    pub fn set_rules_feed_checked(&self, today: NaiveDate) -> Result<()> {
        self.set_setting(FEED_CHECKED_KEY, &today.to_string())
    }

    /// Compares the figures in use with those already seen, records the
    /// changes to show, and returns the new ones.
    pub fn check_rule_changes(&self, today: NaiveDate) -> Result<Vec<RuleChange>> {
        let seen: Snapshot = self.json_setting(SEEN_KEY)?.unwrap_or_default();
        let now = changes::snapshot(today);
        let new = changes::detect(&seen, &now, today);
        let mut pending = self.rule_changes_all()?;
        changes::merge(&mut pending, new.clone(), today);
        self.set_setting(CHANGES_KEY, &serde_json::to_string(&pending).expect("JSON"))?;
        // Keys of past years stay recorded, so a year coming back is not news.
        let mut merged = seen;
        merged.extend(now);
        self.set_setting(SEEN_KEY, &serde_json::to_string(&merged).expect("JSON"))?;
        Ok(new)
    }

    fn rule_changes_all(&self) -> Result<Vec<RuleChange>> {
        Ok(self.json_setting(CHANGES_KEY)?.unwrap_or_default())
    }

    /// Changes still to show (« À faire »), most recent first.
    pub fn rule_changes(&self, today: NaiveDate) -> Result<Vec<RuleChange>> {
        let mut v: Vec<RuleChange> = self
            .rule_changes_all()?
            .into_iter()
            .filter(|c| (today - c.detected).num_days() <= changes::KEEP_DAYS)
            .collect();
        v.sort_by(|a, b| b.detected.cmp(&a.detected));
        Ok(v)
    }
}

#[cfg(test)]
mod tests {
    use crate::Store;
    use crate::rules::Status;
    use crate::rules::feed::{FORMAT, Feed, RateFrom, clear};

    #[test]
    fn a_new_feed_creates_a_change_once() {
        clear();
        let s = Store::in_memory().unwrap();
        let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 20).unwrap();
        assert!(s.check_rule_changes(today).unwrap().is_empty());
        let f = Feed {
            format: FORMAT,
            livret_a: vec![RateFrom {
                from: "2027-02".into(),
                rate: 0.015,
            }],
            ..Default::default()
        };
        s.save_rules_feed(&f, today).unwrap();
        let new = s.check_rule_changes(today).unwrap();
        assert_eq!(new.len(), 1);
        assert!(s.check_rule_changes(today).unwrap().is_empty());
        assert_eq!(s.rule_changes(today).unwrap().len(), 1);
        assert_eq!(s.rules_feed_checked().unwrap(), Some(today));
        // Restored at unlock.
        clear();
        s.install_rules_feed().unwrap();
        assert_eq!(crate::rules::feed::installed().unwrap().livret_a.len(), 1);
        assert_eq!(crate::rules::income_tax(2026).status, Status::Official);
        clear();
    }
}
