/// Workarounds for a device. Flags only ever turn on, so rules combine with OR.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Quirks {
    /// `reverse:list-forward` faults or lies on this device; do not rely on it.
    pub reverse_list_broken: bool,
    /// Remove our remote port before adding it, because rebinding fails.
    pub reverse_kill_before_add: bool,
}

impl Quirks {
    fn merge(self, o: Self) -> Self {
        Self {
            reverse_list_broken: self.reverse_list_broken || o.reverse_list_broken,
            reverse_kill_before_add: self.reverse_kill_before_add || o.reverse_kill_before_add,
        }
    }
}

#[derive(Debug, Clone)]
struct Rule {
    model_prefix: Option<&'static str>,
    sdk_min: u32,
    sdk_max: u32,
    quirks: Quirks,
}

/// The single table of per-device quirks, keyed by model prefix and SDK range.
#[derive(Debug, Clone)]
pub struct QuirkTable {
    rules: Vec<Rule>,
}

impl Default for QuirkTable {
    fn default() -> Self {
        Self::builtin()
    }
}

impl QuirkTable {
    pub fn builtin() -> Self {
        Self {
            rules: vec![Rule {
                // Android 5.0 to 6.0: `reverse --list` faults.
                model_prefix: None,
                sdk_min: 21,
                sdk_max: 23,
                quirks: Quirks {
                    reverse_list_broken: true,
                    reverse_kill_before_add: true,
                },
            }],
        }
    }

    /// Combined quirks for a device. Unknown SDK matches only rules without an SDK limit;
    /// unknown model matches only rules without a model prefix.
    pub fn lookup(&self, model: Option<&str>, sdk: Option<u32>) -> Quirks {
        self.rules
            .iter()
            .filter(|r| {
                let sdk_ok = match sdk {
                    Some(s) => (r.sdk_min..=r.sdk_max).contains(&s),
                    None => r.sdk_min == 0 && r.sdk_max == u32::MAX,
                };
                let model_ok = match (r.model_prefix, model) {
                    (None, _) => true,
                    (Some(p), Some(m)) => m.starts_with(p),
                    (Some(_), None) => false,
                };
                sdk_ok && model_ok
            })
            .fold(Quirks::default(), |acc, r| acc.merge(r.quirks))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_android_flagged() {
        let t = QuirkTable::builtin();
        assert!(t.lookup(Some("X"), Some(22)).reverse_list_broken);
        assert!(t.lookup(None, Some(21)).reverse_kill_before_add);
        assert_eq!(t.lookup(Some("X"), Some(30)), Quirks::default());
        assert_eq!(t.lookup(Some("X"), None), Quirks::default());
    }

    #[test]
    fn model_rules_combine() {
        let t = QuirkTable {
            rules: vec![
                Rule {
                    model_prefix: Some("Foo"),
                    sdk_min: 0,
                    sdk_max: u32::MAX,
                    quirks: Quirks {
                        reverse_list_broken: true,
                        reverse_kill_before_add: false,
                    },
                },
                Rule {
                    model_prefix: None,
                    sdk_min: 0,
                    sdk_max: u32::MAX,
                    quirks: Quirks {
                        reverse_list_broken: false,
                        reverse_kill_before_add: true,
                    },
                },
            ],
        };
        let q = t.lookup(Some("FooBar"), None);
        assert!(q.reverse_list_broken && q.reverse_kill_before_add);
        let q = t.lookup(Some("Baz"), None);
        assert!(!q.reverse_list_broken && q.reverse_kill_before_add);
    }
}
