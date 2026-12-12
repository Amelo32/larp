//! A mod's key/value storage file (`store.kv`): one `key=value` per line,
//! UTF-8, with `\\`, `\n`, `\r` and (in keys) `\=` escaped. Written whole,
//! to a temporary file then renamed, so a crash leaves the old or the new
//! file and never half of one.

use std::collections::BTreeMap;
use std::path::Path;

/// The longest key and value accepted (bytes).
pub const MOST_KEY: usize = 128;
pub const MOST_VALUE: usize = 64 * 1024;
/// The most keys one mod may keep.
pub const MOST_KEYS: usize = 4096;

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Store {
    map: BTreeMap<String, String>,
    dirty: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    Key,
    Value,
    Full,
}

fn escape(s: &str, key: bool, out: &mut String) {
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '=' if key => out.push_str("\\="),
            c => out.push(c),
        }
    }
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

/// Where a line's key ends: the first `=` not escaped.
fn split(line: &str) -> Option<(&str, &str)> {
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b'=' => return Some((&line[..i], &line[i + 1..])),
            _ => i += 1,
        }
    }
    None
}

impl Store {
    pub fn parse(text: &str) -> Store {
        let map = text
            .lines()
            .filter_map(split)
            .map(|(k, v)| (unescape(k), unescape(v)))
            .filter(|(k, v)| !k.is_empty() && k.len() <= MOST_KEY && v.len() <= MOST_VALUE)
            .take(MOST_KEYS)
            .collect();
        Store { map, dirty: false }
    }

    pub fn encode(&self) -> String {
        let mut out = String::new();
        for (k, v) in &self.map {
            escape(k, true, &mut out);
            out.push('=');
            escape(v, false, &mut out);
            out.push('\n');
        }
        out
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.map.get(key).map(String::as_str)
    }

    /// Sets (`Some`) or deletes (`None`) a value.
    pub fn set(&mut self, key: &str, value: Option<&str>) -> Result<(), Refused> {
        if key.is_empty() || key.len() > MOST_KEY {
            return Err(Refused::Key);
        }
        match value {
            Some(v) if v.len() > MOST_VALUE => Err(Refused::Value),
            Some(v) => {
                if !self.map.contains_key(key) && self.map.len() >= MOST_KEYS {
                    return Err(Refused::Full);
                }
                if self.map.get(key).map(String::as_str) != Some(v) {
                    self.map.insert(key.to_owned(), v.to_owned());
                    self.dirty = true;
                }
                Ok(())
            }
            None => {
                if self.map.remove(key).is_some() {
                    self.dirty = true;
                }
                Ok(())
            }
        }
    }

    pub fn dirty(&self) -> bool {
        self.dirty
    }

    pub fn load(path: &Path) -> Store {
        std::fs::read_to_string(path)
            .map(|t| Store::parse(&t))
            .unwrap_or_default()
    }

    /// Writes the file if anything changed since the last save.
    pub fn save(&mut self, path: &Path) -> std::io::Result<()> {
        if !self.dirty {
            return Ok(());
        }
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let temp = path.with_extension("kv.tmp");
        std::fs::write(&temp, self.encode())?;
        std::fs::rename(&temp, path)?;
        self.dirty = false;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anything_round_trips() {
        let mut s = Store::default();
        let awkward = [
            "a=b",
            "line\nbreak",
            "back\\slash",
            "cr\r",
            "=",
            "\\=",
            "ünïcode 家",
        ];
        for (i, k) in awkward.iter().enumerate() {
            s.set(k, Some(awkward[awkward.len() - 1 - i])).unwrap();
        }
        let back = Store::parse(&s.encode());
        for (i, k) in awkward.iter().enumerate() {
            assert_eq!(back.get(k), Some(awkward[awkward.len() - 1 - i]), "{k:?}");
        }
        assert!(!back.dirty());
    }

    #[test]
    fn values_are_set_changed_and_deleted() {
        let mut s = Store::default();
        assert!(!s.dirty());
        s.set("house.owned", Some("1")).unwrap();
        assert!(s.dirty());
        assert_eq!(s.get("house.owned"), Some("1"));
        s.set("house.owned", None).unwrap();
        assert_eq!(s.get("house.owned"), None);
        assert_eq!(s.set("", Some("x")), Err(Refused::Key));
        assert_eq!(
            s.set(&"k".repeat(MOST_KEY + 1), Some("x")),
            Err(Refused::Key)
        );
        assert_eq!(
            s.set("k", Some(&"v".repeat(MOST_VALUE + 1))),
            Err(Refused::Value)
        );
    }

    #[test]
    fn setting_the_same_value_is_no_change() {
        let mut s = Store::parse("a=1\n");
        s.set("a", Some("1")).unwrap();
        assert!(!s.dirty());
    }

    #[test]
    fn junk_lines_are_skipped() {
        let s = Store::parse("no equals here\n=empty key\nok=yes\n\n");
        assert_eq!(s.get("ok"), Some("yes"));
        assert_eq!(s.encode(), "ok=yes\n");
    }

    #[test]
    fn saving_writes_once_and_atomically() {
        let dir = std::env::temp_dir().join(format!("larp-mod-store-test-{}", std::process::id()));
        let path = dir.join("hello").join("store.kv");
        let mut s = Store::default();
        s.set("money", Some("1500")).unwrap();
        s.save(&path).unwrap();
        assert!(!s.dirty());
        assert!(!path.with_extension("kv.tmp").exists());
        assert_eq!(Store::load(&path).get("money"), Some("1500"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
