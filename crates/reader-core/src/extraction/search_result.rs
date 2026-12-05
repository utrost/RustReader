use super::quote::Offsets;
use crate::{search::SearchQuery, Epub, Result};
use std::ops::Range;

/// Resolve the exact source occurrence again before copying from a possibly refreshed text layer.
pub fn range(
    text: &str,
    first: Range<usize>,
    units: Offsets,
    number: usize,
    query: &SearchQuery,
    surrounding: bool,
    pdf: bool,
) -> Result<Range<usize>> {
    let first = units.byte(text, first.start)?..units.byte(text, first.end)?;
    let mut occurrences = query.ranges(text, first.start);
    if occurrences.next().as_ref() != Some(&first) {
        return Err("The text at this result changed. Search again.".into());
    }
    let found = if number == 0 {
        first
    } else {
        occurrences
            .nth(number - 1)
            .ok_or("This match is no longer available.")?
    };
    if !surrounding {
        return Ok(found);
    }
    let (left, right) = (&text[..found.start], &text[found.end..]);
    let (start, end) = if pdf {
        (
            left.rfind(['\r', '\n']).map_or(0, |i| i + 1),
            right.find(['\r', '\n']),
        )
    } else {
        (left.rfind("\n\n").map_or(0, |i| i + 2), right.find("\n\n"))
    };
    Ok(start..end.map_or(text.len(), |i| found.end + i))
}

pub fn across(
    left: &str,
    right: &str,
    first: Range<usize>,
    second_end: usize,
    query: &SearchQuery,
    context: bool,
    pdf: bool,
) -> Result<String> {
    if query.across(left, right) != Some((first.clone(), 0..second_end)) {
        return Err("The text at this result changed. Search again.".into());
    }
    let mut start = first.start;
    let mut end = second_end;
    if context {
        if pdf {
            start = left[..start].rfind(['\r', '\n']).map_or(0, |i| i + 1);
            end += right[end..].find(['\r', '\n']).unwrap_or(right.len() - end);
        } else {
            start = left[..start].rfind("\n\n").map_or(0, |i| i + 2);
            end += right[end..].find("\n\n").unwrap_or(right.len() - end);
        }
    }
    Ok(format!(
        "{}\n{}",
        left[start..].trim_end(),
        right[..end].trim_start()
    ))
}
pub fn cite_chapters(book: &Epub, section: usize, filename: &str, quote: &str) -> String {
    let source = crate::citation::bibliography(&book.fields, filename, false);
    format!(
        "{quote}\n\n— {source} · {} – {}",
        book.chapters[section].1,
        book.chapters[section + 1].1
    )
}

pub fn epub(
    book: &Epub,
    section: usize,
    text: &str,
    bytes: Range<usize>,
    filename: Option<&str>,
) -> Result<String> {
    let quote = text
        .get(bytes.clone())
        .ok_or("The search result is outside this chapter.")?;
    let Some(filename) = filename else {
        return Ok(quote.into());
    };
    let chapter = book.read_chapter(section, false)?;
    if chapter.text.get(bytes.clone()) != Some(quote) {
        return Err("The text at this result changed. Search again.".into());
    }
    let paragraph = 1 + text[..bytes.start].matches("\n\n").count();
    let location = chapter
        .locations
        .location(bytes.start, bytes.end, None, paragraph);
    let source = crate::citation::bibliography(&book.fields, filename, false);
    Ok(format!("{quote}\n\n— {source} · {location}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn copies_multiline_and_unicode_matches_from_original_offsets() {
        let q = SearchQuery::new(r"Grün\s+und", true).unwrap();
        let text = "Vorwort\n\n🥝 Grün\r\nund Blau.\n\nGrün und Rot.";
        let first = text.find("Grün").unwrap();
        let last = text.find(" Blau").unwrap();
        let utf = text[..first].encode_utf16().count()..text[..last].encode_utf16().count();
        let selected = |number, context, pdf| {
            range(text, utf.clone(), Offsets::Utf16, number, &q, context, pdf).unwrap()
        };
        assert_eq!(&text[selected(0, false, true)], "Grün\r\nund");
        assert_eq!(&text[selected(0, true, true)], "🥝 Grün\r\nund Blau.");
        assert_eq!(&text[selected(1, true, false)], "Grün und Rot.");
        assert!(range(text, 0..3, Offsets::Bytes, 0, &q, false, false).is_err());
    }
}
