use super::{Metadata, TermChanges, AUTHOR, LABELS};
use crate::Result;

#[derive(Debug, PartialEq, Eq, serde::Serialize)]
pub struct Change {
    pub field: String,
    pub before: Option<String>,
    pub after: Option<String>,
}

impl Metadata {
    /// Compare the same checked values that will be written, including synchronized PDF authors.
    pub fn changes(&self, old: &Self, pdf: bool) -> Result<Vec<Change>> {
        let new = self.checked(old, pdf)?;
        let mut changes = Vec::new();
        let mut record = |field: String, before: Option<&str>, after: Option<&str>| {
            if before != after {
                changes.push(Change {
                    field,
                    before: before.map(str::to_owned),
                    after: after.map(str::to_owned),
                });
            }
        };
        for (i, label) in LABELS.iter().enumerate() {
            let field = if pdf && i == AUTHOR {
                "PDF author"
            } else {
                label
            };
            let before = old.values[i].as_str();
            let after = new.values[i].as_str();
            record(
                field.to_string(),
                (!before.is_empty()).then_some(before),
                (!after.is_empty()).then_some(after),
            );
        }
        for (label, original, edited) in [
            (
                if pdf {
                    "XMP creator"
                } else {
                    "Additional creator"
                },
                &old.creators,
                &new.creators,
            ),
            (
                if pdf {
                    "XMP contributor"
                } else {
                    "Contributor"
                },
                &old.contributors,
                &new.contributors,
            ),
        ] {
            for (i, person) in edited.iter().enumerate() {
                let mut field = format!("{label} {}", i + 1);
                if !person.role.is_empty() {
                    let role = match person.role.as_str() {
                        "aut" => "author",
                        "edt" => "editor",
                        "trl" => "translator",
                        role => role,
                    };
                    field.push_str(&format!(" · {role}"));
                }
                record(
                    field,
                    original.get(i).map(|p| p.name.as_str()),
                    Some(&person.name),
                );
            }
        }
        for (label, original, edited) in [
            ("Language", &old.languages, &new.languages),
            ("Subject", &old.subjects, &new.subjects),
        ] {
            let terms = TermChanges::new(original, edited, label)?;
            for (i, (prior, after)) in original.iter().zip(terms.retained).enumerate() {
                record(format!("{label} {}", i + 1), Some(&prior.value), after);
            }
            for value in terms.added {
                record(label.to_string(), None, Some(value));
            }
        }
        Ok(changes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editing::{Credit, Term};
    #[test]
    fn reviews_source_occurrences_and_automatic_pdf_author_changes() {
        let mut old = Metadata::default();
        old.values[AUTHOR] = "June, May".into();
        old.creators.push(Credit {
            name: "June, May".into(),
            role: String::new(),
        });
        old.subjects = Term::from_values(["Rain", "Cloud, mist", "Rain"].map(String::from));
        let mut edit = old.clone();
        edit.values[AUTHOR] = "Mai, Juni".into();
        edit.subjects.remove(2);
        edit.subjects[1].value = "Wolken".into();
        edit.subjects.push(Term {
            source: None,
            value: "Fog".into(),
        });
        let changes = edit.changes(&old, true).unwrap();
        let rows: Vec<_> = changes
            .iter()
            .map(|c| (c.field.as_str(), c.before.as_deref(), c.after.as_deref()))
            .collect();
        assert_eq!(
            rows,
            [
                ("PDF author", Some("June, May"), Some("Mai, Juni")),
                ("XMP creator 1", Some("June, May"), Some("Mai, Juni")),
                ("Subject 2", Some("Cloud, mist"), Some("Wolken")),
                ("Subject 3", Some("Rain"), None),
                ("Subject", None, Some("Fog"))
            ]
        );
        assert!(old.changes(&old, true).unwrap().is_empty());
    }
}
