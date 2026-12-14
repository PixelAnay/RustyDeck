use toml_edit::{value, DocumentMut};

use crate::ConfigError;

/// One migration step. It receives a document at schema `n` and must leave it valid for
/// schema `n + 1`; the runner sets the `schema` key afterwards.
pub type Step = fn(&mut DocumentMut) -> Result<(), String>;

/// Ordered migrations for one kind of file. `steps[i]` upgrades schema `i + 1` to `i + 2`,
/// so the current schema is `steps.len() + 1`.
#[derive(Debug, Clone, Default)]
pub struct Migrations {
    steps: Vec<Step>,
}

impl Migrations {
    pub fn new(steps: Vec<Step>) -> Self {
        Self { steps }
    }

    pub fn current(&self) -> i64 {
        i64::try_from(self.steps.len()).unwrap_or(i64::MAX - 1) + 1
    }

    /// Read the schema number. A missing key means schema 1.
    pub fn schema_of(doc: &DocumentMut, file: &str) -> Result<i64, ConfigError> {
        match doc.get("schema") {
            None => Ok(1),
            Some(item) => match item.as_integer() {
                Some(n) if n >= 1 => Ok(n),
                _ => Err(ConfigError::BadSchema {
                    file: file.to_string(),
                }),
            },
        }
    }

    /// Upgrade `doc` in place. Returns the schema it started from when something changed.
    pub fn apply(&self, doc: &mut DocumentMut, file: &str) -> Result<Option<i64>, ConfigError> {
        let from = Self::schema_of(doc, file)?;
        let current = self.current();
        if from > current {
            return Err(ConfigError::SchemaTooNew {
                file: file.to_string(),
                found: from,
                supported: current,
            });
        }
        if from == current && doc.contains_key("schema") {
            return Ok(None);
        }
        let mut work = doc.clone();
        for v in from..current {
            let idx = usize::try_from(v - 1).unwrap_or(usize::MAX);
            let step = self.steps[idx];
            step(&mut work).map_err(|message| ConfigError::Migration {
                file: file.to_string(),
                to: v + 1,
                message,
            })?;
            work["schema"] = value(v + 1);
        }
        work["schema"] = value(current);
        *doc = work;
        Ok(Some(from))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unnecessary_wraps)]
    use super::*;

    fn rename_title(doc: &mut DocumentMut) -> Result<(), String> {
        let old = doc.remove("name").ok_or("missing name")?;
        doc["title"] = old;
        Ok(())
    }

    fn add_gap(doc: &mut DocumentMut) -> Result<(), String> {
        doc["gap"] = value(8);
        Ok(())
    }

    fn fail(_: &mut DocumentMut) -> Result<(), String> {
        Err("boom".into())
    }

    #[test]
    fn runs_steps_in_order() {
        let m = Migrations::new(vec![rename_title, add_gap]);
        let mut doc: DocumentMut = "schema = 1\nname = \"x\" # keep\n".parse().unwrap();
        assert_eq!(m.apply(&mut doc, "f").unwrap(), Some(1));
        assert_eq!(doc["schema"].as_integer(), Some(3));
        assert_eq!(doc["title"].as_str(), Some("x"));
        assert_eq!(doc["gap"].as_integer(), Some(8));
        assert!(doc.to_string().contains("# keep"));
    }

    #[test]
    fn partial_upgrade_and_noop() {
        let m = Migrations::new(vec![rename_title, add_gap]);
        let mut doc: DocumentMut = "schema = 2\ntitle = \"x\"\n".parse().unwrap();
        assert_eq!(m.apply(&mut doc, "f").unwrap(), Some(2));
        assert_eq!(doc["gap"].as_integer(), Some(8));
        assert_eq!(m.apply(&mut doc, "f").unwrap(), None);
    }

    #[test]
    fn missing_schema_is_v1_and_gets_stamped() {
        let m = Migrations::default();
        let mut doc: DocumentMut = "a = 1\n".parse().unwrap();
        assert_eq!(m.apply(&mut doc, "f").unwrap(), Some(1));
        assert_eq!(doc["schema"].as_integer(), Some(1));
    }

    #[test]
    fn newer_schema_rejected() {
        let m = Migrations::new(vec![add_gap]);
        let mut doc: DocumentMut = "schema = 9\n".parse().unwrap();
        assert!(matches!(
            m.apply(&mut doc, "f"),
            Err(ConfigError::SchemaTooNew { found: 9, .. })
        ));
    }

    #[test]
    fn bad_schema_value_rejected() {
        let m = Migrations::default();
        for text in ["schema = \"1\"\n", "schema = 0\n"] {
            let mut doc: DocumentMut = text.parse().unwrap();
            assert!(matches!(
                m.apply(&mut doc, "f"),
                Err(ConfigError::BadSchema { .. })
            ));
        }
    }

    #[test]
    fn failed_step_leaves_doc_untouched() {
        let m = Migrations::new(vec![add_gap, fail]);
        let mut doc: DocumentMut = "schema = 1\n".parse().unwrap();
        let before = doc.to_string();
        assert!(matches!(
            m.apply(&mut doc, "f"),
            Err(ConfigError::Migration { to: 3, .. })
        ));
        assert_eq!(doc.to_string(), before);
    }
}
