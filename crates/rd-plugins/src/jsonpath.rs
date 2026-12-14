//! A tiny JSON path: `$`, `.key`, `["key"]`, `[0]`. Enough to map API responses.

use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Seg {
    Key(String),
    Index(usize),
}

pub fn parse(path: &str) -> Result<Vec<Seg>, String> {
    let rest = path
        .strip_prefix('$')
        .ok_or_else(|| format!("path `{path}` must start with $"))?;
    let b = rest.as_bytes();
    let mut i = 0;
    let mut out = Vec::new();
    while i < b.len() {
        match b[i] {
            b'.' => {
                let start = i + 1;
                let mut end = start;
                while end < b.len() && b[end] != b'.' && b[end] != b'[' {
                    end += 1;
                }
                if end == start {
                    return Err(format!("path `{path}` has an empty key"));
                }
                out.push(Seg::Key(rest[start..end].to_string()));
                i = end;
            }
            b'[' => {
                let close = rest[i..]
                    .find(']')
                    .ok_or_else(|| format!("path `{path}` has an open ["))?
                    + i;
                let inner = &rest[i + 1..close];
                if let Ok(n) = inner.parse::<usize>() {
                    out.push(Seg::Index(n));
                } else if let Some(k) = inner
                    .strip_prefix('"')
                    .and_then(|s| s.strip_suffix('"'))
                    .or_else(|| inner.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')))
                {
                    out.push(Seg::Key(k.to_string()));
                } else {
                    return Err(format!("path `{path}` has a bad index `{inner}`"));
                }
                i = close + 1;
            }
            _ => return Err(format!("path `{path}` is not valid at position {}", i + 1)),
        }
    }
    Ok(out)
}

/// `None` when the path leads nowhere. Missing values stay missing; they are never turned into `0`.
pub fn eval(root: &Value, path: &[Seg]) -> Option<Value> {
    let mut cur = root;
    for seg in path {
        cur = match seg {
            Seg::Key(k) => cur.get(k)?,
            Seg::Index(n) => cur.get(*n)?,
        };
    }
    Some(cur.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn walks_keys_and_indexes() {
        let v = json!({"a": {"b": [10, {"c": "x"}]}, "k y": 1});
        let get = |p: &str| eval(&v, &parse(p).unwrap());
        assert_eq!(get("$.a.b[0]"), Some(json!(10)));
        assert_eq!(get("$.a.b[1].c"), Some(json!("x")));
        assert_eq!(get("$[\"k y\"]"), Some(json!(1)));
        assert_eq!(get("$.a.zzz"), None);
        assert_eq!(get("$"), Some(v.clone()));
    }

    #[test]
    fn rejects_bad_paths() {
        for p in ["a.b", "$.", "$.a[", "$.a[x]", "$a"] {
            assert!(parse(p).is_err(), "{p}");
        }
    }
}
