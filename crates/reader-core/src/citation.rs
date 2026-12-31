//! Plain-text source references for passages copied from the reader.
use regex::Regex;
use std::sync::LazyLock;

pub fn bibliography(fields: &[(String, String)], filename: &str, pdf: bool) -> String {
    static ISBN: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\b(?:97[89][\s-]?(?:[0-9][\s-]?){9}[0-9]|(?:[0-9][\s-]?){9}[0-9X])\b")
            .unwrap()
    });
    let mut authors = Vec::new();
    let mut isbns = Vec::new();
    let mut title = None;
    // EPUB 2 puts roles on the creator element. EPUB 3 can refine its ID later.
    let mut roles = std::collections::HashMap::<&str, Vec<&str>>::new();
    if !pdf {
        let mut person = None;
        for (key, value) in fields {
            if let Some((field, subject)) = key.split_once(" · ") {
                if field == "role" {
                    roles.entry(subject).or_default().push(value);
                } else if subject == "role" && matches!(field, "creator" | "contributor") {
                    if let Some(name) = person {
                        roles.entry(name).or_default().push(value);
                    }
                }
            } else {
                person =
                    matches!(key.as_str(), "creator" | "contributor").then_some(value.as_str());
            }
        }
    }
    for (key, raw) in fields {
        let name = key.rsplit(':').next().unwrap_or(key).to_ascii_lowercase();
        let value = raw.trim();
        if value.is_empty() {
            continue;
        }
        if name == "title" && title.is_none() {
            title = Some(value.split_whitespace().collect::<Vec<_>>().join(" "));
        }
        // PDF /Creator usually names software. XMP dc:creator names people.
        let author = match name.as_str() {
            "author" => true,
            "creator" | "contributor" if !pdf => {
                roles.get(raw.as_str()).map_or(name == "creator", |roles| {
                    roles
                        .iter()
                        .any(|r| r.eq_ignore_ascii_case("aut") || r.eq_ignore_ascii_case("author"))
                })
            }
            "creator" => key != "Creator",
            _ => false,
        };
        if author {
            let author = value.split_whitespace().collect::<Vec<_>>().join(" ");
            if !authors.contains(&author) {
                authors.push(author);
            }
        }
        let explicit = matches!(
            name.as_str(),
            "isbn" | "isbn-10" | "isbn-13" | "isbn10" | "isbn13"
        );
        if explicit || matches!(name.as_str(), "identifier" | "primary identifier") {
            for found in ISBN.find_iter(value) {
                let digits: String = found
                    .as_str()
                    .chars()
                    .filter(|c| c.is_ascii_alphanumeric())
                    .map(|c| c.to_ascii_uppercase())
                    .collect();
                if (explicit || valid_isbn(&digits)) && !isbns.contains(&digits) {
                    isbns.push(digits);
                }
            }
        }
    }
    let mut parts = vec![title.unwrap_or_else(|| filename.to_owned())];
    if !authors.is_empty() {
        parts.push(authors.join(", "));
    }
    if !isbns.is_empty() {
        parts.push(format!("ISBN {}", isbns.join(", ")));
    }
    parts.join(" · ")
}

pub(crate) fn valid_isbn(s: &str) -> bool {
    if !matches!(s.len(), 10 | 13)
        || !s
            .bytes()
            .enumerate()
            .all(|(i, b)| b.is_ascii_digit() || (s.len() == 10 && i == 9 && b == b'X'))
    {
        return false;
    }

    let len = s.len();
    let sum: usize = s
        .bytes()
        .enumerate()
        .map(|(i, b)| {
            let digit = if b == b'X' { 10 } else { usize::from(b - b'0') };
            digit
                * if len == 10 {
                    10 - i
                } else if i % 2 == 0 {
                    1
                } else {
                    3
                }
        })
        .sum();
    matches!(len, 10 | 13) && sum.is_multiple_of(if len == 10 { 11 } else { 10 })
}

pub fn pdf_span(
    page: usize,
    label: &str,
    end: Option<(usize, &str)>,
    contents: &[(usize, String)],
) -> String {
    let first = pdf_location(page, label, contents);
    match end {
        Some((last, other)) if last != page => {
            let location = |index: usize, name: &str, printed: String| {
                if !name.trim().is_empty() && name.trim() != (index + 1usize).to_string() {
                    format!("{printed} (physical {})", index + 1)
                } else {
                    printed
                }
            };
            format!(
                "{} – {}",
                location(page, label, first),
                location(last, other, pdf_location(last, other, contents))
            )
        }
        _ => first,
    }
}

pub fn pdf_location(page: usize, label: &str, contents: &[(usize, String)]) -> String {
    let mut parts = Vec::new();
    if let Some((_, chapter)) = contents
        .iter()
        .filter(|(p, t)| *p <= page && !t.trim().is_empty())
        .max_by_key(|(p, _)| p)
    {
        parts.push(chapter.trim().to_owned());
    }
    let number = (page + 1).to_string();
    parts.push(format!(
        "p. {}",
        if label.trim().is_empty() {
            &number
        } else {
            label.trim()
        }
    ));
    parts.join(" · ")
}

#[derive(Default, Clone)]
pub struct ChapterLocations {
    pub pages: Vec<(usize, String)>,
    pub sections: Vec<(usize, String)>,
}

impl ChapterLocations {
    pub fn location(
        &self,
        start: usize,
        end: usize,
        reader_page: Option<usize>,
        paragraph: usize,
    ) -> String {
        fn at(labels: &[(usize, String)], offset: usize) -> Option<&str> {
            labels
                .partition_point(|(pos, _)| *pos <= offset)
                .checked_sub(1)
                .map(|i| labels[i].1.as_str())
        }
        let mut parts = Vec::new();
        if let Some(section) = at(&self.sections, start) {
            parts.push(section.to_owned());
        }
        if let Some(first) = at(&self.pages, start) {
            match at(&self.pages, end.saturating_sub(1)) {
                Some(last) if last != first => parts.push(format!("pp. {first}–{last}")),
                _ => parts.push(format!("p. {first}")),
            }
        } else {
            if let Some(page) = reader_page {
                parts.push(format!("reader p. {page} in chapter"));
            }
            parts.push(format!("para. {paragraph}"));
        }
        parts.join(" · ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn uses_author_roles_and_real_book_identifiers() {
        let fields = [
            ("title", "Bäume"),
            ("creator", "Ada"),
            ("creator · role", "ill"),
            ("contributor", "Eva"),
            ("role · Eva", "aut"),
            ("creator", "Jan"),
            ("identifier", "urn:isbn:0-8044-2957-X"),
            ("Primary identifier", "080442957X"),
            ("identifier", "urn:uuid:1234567890"),
            ("identifier", "978-0-306-40615-7"),
        ]
        .map(|(k, v)| (k.into(), v.into()));
        assert_eq!(
            bibliography(&fields, "fallback", false),
            "Bäume · Eva, Jan · ISBN 080442957X, 9780306406157"
        );
        let fields = [
            ("Creator".into(), "Scanner".into()),
            ("author".into(), "Eva".into()),
        ];
        assert_eq!(bibliography(&fields, "Scan.pdf", true), "Scan.pdf · Eva");
    }
    #[test]
    fn pdf_uses_selected_page_and_its_nearest_preceding_outline_entry() {
        let outline = [
            (4, "Gardens".into()),
            (1, "Foreword".into()),
            (8, "Appendix".into()),
        ];
        assert_eq!(pdf_location(3, "iv", &outline), "Foreword · p. iv");
        assert_eq!(pdf_location(0, "", &outline), "p. 1");
    }
}
