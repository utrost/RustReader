//! Conservative catalog claims from explicitly labelled front matter.
use crate::record::{isbn, CatalogValue, Evidence, Record, Shape, Source};
use regex::Regex;
use std::sync::LazyLock;

static EDITION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(first edition published in|first edition|1st edition|1\.\s*auflage|digital edition)\s+([\p{L}]+\s+)?([12][0-9]{3})\b").unwrap()
});
static ISBN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:(print|hardcover|ebook|digital)\s+)?ISBN(?:-1[03])?\s*:?\s*([0-9][0-9\-–— ]{7,22}[0-9X])(?:\s*\((hardcover|paperback)\b)?").unwrap()
});
static TRANSLATOR: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^translated(?: from [\p{L} -]+)? by\s+(.+)$").unwrap());

fn month(name: &str) -> Option<usize> {
    let months = [
        "january januar",
        "february februar",
        "march märz",
        "april",
        "may mai",
        "june juni",
        "july juli",
        "august",
        "september",
        "october oktober",
        "november",
        "december dezember",
    ];
    months
        .iter()
        .position(|m| {
            m.split_whitespace()
                .any(|v| v == name.trim().to_lowercase())
        })
        .map(|i| i + 1)
}
fn names(s: &str) -> impl Iterator<Item = &str> {
    s.split(" AND ")
        .flat_map(|s| s.split(" and "))
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

pub(crate) fn normalize(record: &mut Record) {
    let catalog_names: Vec<_> = record
        .catalog
        .iter()
        .filter(|v| v.field == "creator")
        .map(|v| v.value.to_lowercase())
        .collect();
    let titles: Vec<_> = record
        .catalog
        .iter()
        .filter(|v| v.field == "title")
        .map(|v| v.value.to_lowercase())
        .collect();
    for (index, o) in record.occurrences.iter().enumerate() {
        if !matches!(
            o.source,
            Source::EpubFrontMatter { .. } | Source::PdfFrontMatter { .. }
        ) {
            continue;
        }
        let Shape::Text(text) = &o.value else {
            continue;
        };
        if o.error.is_some() {
            continue;
        }
        let mut add = |field: &str, value: String| {
            let evidence = Evidence {
                occurrence: index,
                item: None,
            };
            if let Some(v) = record
                .catalog
                .iter_mut()
                .find(|v| v.field == field && v.value == value)
            {
                if !v.evidence.iter().any(|e| e.occurrence == index) {
                    v.evidence.push(evidence)
                }
            } else {
                record.catalog.push(CatalogValue {
                    field: field.into(),
                    value,
                    evidence: vec![evidence],
                })
            }
        };
        if o.key.as_deref() == Some("subtitle") {
            add("subtitle", text.clone());
            continue;
        }
        if !matches!(o.field.local.as_str(), "body" | "page_text" | "ocr_text") {
            continue;
        }
        // An image title page can identify a subtitle when the surrounding
        // text blocks match the embedded title and creator independently.
        if o.field.local == "ocr_text" && matches!(o.source, Source::EpubFrontMatter { .. }) {
            let blocks: Vec<_> = text
                .split("\n\n")
                .map(|s| s.split_whitespace().collect::<Vec<_>>().join(" "))
                .filter(|s| !s.is_empty())
                .take(3)
                .collect();
            if let [title, subtitle, author] = blocks.as_slice() {
                if titles.contains(&title.to_lowercase())
                    && catalog_names.contains(&author.to_lowercase())
                    && subtitle.len() <= 250
                {
                    add("subtitle", subtitle.to_owned());
                }
            }
        }
        let mut previous = "";
        let mut lines = text
            .lines()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .peekable();
        while let Some(line) = lines.next() {
            let compact = line
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .replace(" ,", ",");
            let lower = compact.to_lowercase();
            if lower == "first edition" {
                add("edition", compact.clone())
            }
            if lower == "aus dem englischen" {
                if let Some(by) = lines.peek().and_then(|next| next.strip_prefix("von ")) {
                    add("translated_from", "English".into());
                    add("translator", by.into());
                }
            }
            if let Some((_, notice)) = compact.split_once('©') {
                let notice = notice.trim();
                if !notice.is_empty() {
                    add(
                        "copyright",
                        notice
                            .split(". All rights")
                            .next()
                            .unwrap_or(notice)
                            .trim_end_matches('.')
                            .into(),
                    )
                }
            }
            for (prefix, field) in [
                ("illustrations by ", "illustrator"),
                ("cover design by ", "cover_design"),
                (
                    "cover illustration and cover design: ",
                    "cover_design_and_illustration",
                ),
                (
                    "umschlaggestaltung und -abbildung: ",
                    "cover_design_and_illustration",
                ),
                ("e-book: ", "ebook_production"),
                ("version ", "version"),
            ] {
                if lower.starts_with(prefix) {
                    let value = compact
                        .chars()
                        .skip(prefix.chars().count())
                        .collect::<String>();
                    if !value.is_empty()
                        && (field != "version"
                            || value.chars().all(|c| c.is_ascii_digit() || c == '.'))
                    {
                        add(field, value)
                    }
                }
            }
            if let Some(c) = EDITION.captures(line) {
                let field = if c[1].eq_ignore_ascii_case("digital edition") {
                    "digital_edition_date"
                } else {
                    "first_edition_date"
                };
                match c.get(2) {
                    Some(m) => {
                        if let Some(month) = month(m.as_str()) {
                            add(field, format!("{}-{month:02}", &c[3]))
                        }
                    }
                    None => add(field, c[3].into()),
                }
            }
            for c in ISBN.captures_iter(line) {
                if let Some(v) = isbn(&c[2].replace(['–', '—'], "-")) {
                    let kind = c
                        .get(3)
                        .or_else(|| c.get(1))
                        .map(|m| m.as_str().to_lowercase());
                    let field = match kind.as_deref() {
                        Some("print") => "print_isbn",
                        Some("hardcover") => "hardcover_isbn",
                        Some("paperback") => "paperback_isbn",
                        _ => "isbn",
                    };
                    add(field, v);
                }
            }
            if line.eq_ignore_ascii_case("edited by") {
                if let Some(by) = lines.peek().filter(|s| s.len() < 160) {
                    for name in names(by) {
                        add("editor", name.to_owned())
                    }
                }
            }
            if let Some(c) = TRANSLATOR.captures(line) {
                if catalog_names.contains(&previous.to_lowercase()) {
                    add("author", previous.into());
                }
                for name in names(c[1].trim_end_matches('.')) {
                    add("translator", name.to_owned())
                }
            }
            if let Some(name) = line.strip_suffix(", general editor") {
                add("general_editor", name.trim().into())
            }
            previous = line;
        }
    }
}
