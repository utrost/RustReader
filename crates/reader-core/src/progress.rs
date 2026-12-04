use crate::{illustration::is_image, Epub};

impl Epub {
    /// Resolve archive member sizes off the reading thread. Only local headers are read.
    pub fn progress_indexer(&self) -> impl FnOnce() -> Vec<i64> + Send + use<> {
        let resources = self.resources.clone();
        let paths: Vec<_> = self.chapters.iter().map(|(path, _)| path.clone()).collect();
        move || {
            let mut offsets = vec![0i64];
            for path in paths {
                // A standalone illustration is one reading stop regardless of bitmap resolution.
                let weight = if is_image(&path) {
                    1024
                } else {
                    resources
                        .0
                        .lock()
                        .ok()
                        .and_then(|mut archive| {
                            let i = archive.index_for_name(&path)?;
                            archive
                                .by_index_raw(i)
                                .ok()
                                .map(|entry| entry.size().clamp(1, 64 << 20))
                        })
                        .unwrap_or(1024)
                };
                offsets.push(offsets.last().copied().unwrap() + weight as i64);
            }
            offsets
        }
    }
}

/// Estimate the position of a logical text anchor, independently of screen pagination.
pub fn book_percent(index: &[i64], chapter: usize, anchor: usize, length: usize) -> Option<u32> {
    let (&start, &end) = index.get(chapter).zip(index.get(chapter.checked_add(1)?))?;
    let total = *index.last()? as f64;
    let fraction = anchor.min(length) as f64 / length.max(1) as f64;
    Some(
        ((start as f64 + (end - start) as f64 * fraction) * 100. / total)
            .floor()
            .clamp(0., 100.) as u32,
    )
}

#[test]
fn chapter_weight_and_logical_anchor_determine_progress() {
    let index = [0, 100, 900, 1000];
    for (chapter, offset, expected) in [(0, 0, 0), (1, 0, 10), (1, 40, 42), (2, 100, 100)] {
        assert_eq!(book_percent(&index, chapter, offset, 100), Some(expected));
    }
    assert_eq!(book_percent(&index, 1, 0, 0), Some(10));
    assert_eq!(book_percent(&index, 3, 0, 5), None);
}
