//! Portable Nextcloud Library reading places. Text offsets in this module are UTF-8 bytes.
use crate::Result;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
pub struct Edition {
    pub file: String,
    pub revision: String,
    pub sha256: String,
    pub binding: String,
    pub bytes: u64,
}
#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Point {
    Page {
        page: usize,
    },
    Epub {
        section: usize,
        resource: String,
        quote: String,
    },
}
impl Point {
    pub fn label(&self) -> String {
        match self {
            Self::Page { page } => format!("page {page}"),
            Self::Epub { section, quote, .. } => format!("section {} · {quote}", section + 1),
        }
    }
}
#[derive(Serialize, Deserialize)]
pub struct Passage {
    pub protocol: String,
    pub version: u8,
    pub edition: Edition,
    pub point: Point,
}

pub fn digest(v: &str) -> bool {
    v.len() == 64
        && v.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn clean(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}
pub fn offset_of(text: &str, quote: &str) -> Result<usize> {
    if quote.is_empty() || quote.chars().count() > 96 || clean(quote) != quote {
        return Err("Unsupported excerpt.".into());
    }
    // Normalize whitespace and retain byte offsets in the original UTF-8 string.
    let mut normalized = String::new();
    let mut offsets = Vec::new();
    let mut space = false;
    for (i, c) in text.char_indices() {
        if c.is_whitespace() {
            if !space {
                normalized.push(' ');
                offsets.push(i)
            }
            space = true;
        } else {
            space = false;
            normalized.push(c);
            offsets.extend(std::iter::repeat_n(i, c.len_utf8()));
        }
    }
    let i = normalized
        .find(quote)
        .ok_or("Passage absent in this edition.")?;
    let after = i + normalized[i..].chars().next().unwrap().len_utf8();
    if normalized[after..].contains(quote) {
        return Err("This passage occurs more than once.".into());
    }
    Ok(offsets[i])
}
pub fn resource(path: &str) -> String {
    format!("{:x}", Sha256::digest(path.as_bytes()))
}
pub fn excerpt_at(chapter: &str, offset: usize) -> Result<String> {
    let text = chapter.get(offset..).ok_or("Invalid text offset")?;
    let snippet: String = text.chars().take(512).collect();
    let line = clean(snippet.trim_start().lines().next().unwrap_or(""))
        .chars()
        .take(96)
        .collect::<String>()
        .trim_end()
        .to_owned();
    if offset_of(chapter, &line).is_ok() {
        return Ok(line);
    }
    let quote = {
        clean(&snippet)
            .chars()
            .take(96)
            .collect::<String>()
            .trim_end()
            .to_owned()
    };
    offset_of(chapter, &quote)?;
    Ok(quote)
}

impl Edition {
    pub fn validate(&self) -> Result<()> {
        if self.file.is_empty()
            || self.file.starts_with('0')
            || self.file.len() > 19
            || !self.file.bytes().all(|c| c.is_ascii_digit())
            || !(1..=2147483648).contains(&self.bytes)
            || ![&self.revision, &self.binding, &self.sha256]
                .iter()
                .all(|v| digest(v))
        {
            return Err("Invalid Library edition.".into());
        }
        Ok(())
    }
}
pub fn conflict(local: &Point, baseline: Option<&Point>, incoming: &Point) -> bool {
    local != incoming && Some(local) != baseline
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn portable_points_compare_by_value_and_require_canonical_excerpts() {
        let local: Point = serde_json::from_str(r#"{"kind":"page","page":2}"#).unwrap();
        let same: Point = serde_json::from_str(r#"{"page":2,"kind":"page"}"#).unwrap();
        assert!(!conflict(&local, None, &same));
        assert!(conflict(
            &local,
            Some(&Point::Page { page: 1 }),
            &Point::Page { page: 3 }
        ));
        assert_eq!(offset_of("🌱 A  B", "A B").unwrap(), 5);
        assert!(offset_of("A  B", "A  B").is_err());
        assert!(offset_of("aaa", "aa").is_err());
    }
}

#[cfg(test)]
mod edition_tests {
    use super::*;
    #[test]
    fn edition_ids_use_canonical_positive_decimals() {
        let mut edition = Edition {
            file: "1".into(),
            bytes: 1,
            sha256: "a".repeat(64),
            binding: "b".repeat(64),
            revision: "c".repeat(64),
        };
        for id in ["0", "01", "+1", "", "10000000000000000000", "α"] {
            edition.file = id.into();
            assert!(edition.validate().is_err(), "{id}");
        }
        edition.file = "9999999999999999999".into();
        edition.validate().unwrap();
    }
}
