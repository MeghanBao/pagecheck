//! Document-boundary detection for batch scans — splitting one flat pile of
//! pages into the separate documents it actually contains.
//!
//! This is **heuristic** and opt-in (`--split`). It uses only two reliable
//! signals; anything subtler (letterhead changes, barcodes, separator sheets
//! with marks) is out of scope for now:
//!
//!   1. **Blank separator page** — a blank sheet ends the current document and
//!      is itself dropped (it is a divider, not content).
//!   2. **Page-number reset** — an arabic `1` after a higher number starts a
//!      new document (requires OCR; with `--no-ocr` only blanks split).

use crate::pagenum::{Numbering, ParsedPage};

/// Partition page indices into documents. Blank pages are consumed as
/// separators and appear in no group. Always returns at least one group.
pub fn segment_boundaries(labels: &[Option<ParsedPage>], blanks: &[bool]) -> Vec<Vec<usize>> {
    let mut segments: Vec<Vec<usize>> = Vec::new();
    let mut current: Vec<usize> = Vec::new();

    for i in 0..labels.len() {
        if blanks.get(i).copied().unwrap_or(false) {
            if !current.is_empty() {
                segments.push(std::mem::take(&mut current));
            }
            continue;
        }

        let is_reset = labels
            .get(i)
            .and_then(|l| l.as_ref())
            .map(|p| p.kind == Numbering::Arabic && p.number == 1)
            .unwrap_or(false);
        if is_reset && !current.is_empty() {
            segments.push(std::mem::take(&mut current));
        }
        current.push(i);
    }
    if !current.is_empty() {
        segments.push(current);
    }
    if segments.is_empty() {
        segments.push(Vec::new());
    }
    segments
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ar(n: u32) -> Option<ParsedPage> {
        Some(ParsedPage { number: n, total: None, kind: Numbering::Arabic })
    }

    #[test]
    fn splits_on_blank_separator() {
        let labels = vec![None, None, None, None, None];
        let blanks = vec![false, false, true, false, false];
        assert_eq!(segment_boundaries(&labels, &blanks), vec![vec![0, 1], vec![3, 4]]);
    }

    #[test]
    fn splits_on_page_number_reset() {
        let labels = vec![ar(1), ar(2), ar(1), ar(2)];
        let blanks = vec![false; 4];
        assert_eq!(segment_boundaries(&labels, &blanks), vec![vec![0, 1], vec![2, 3]]);
    }

    #[test]
    fn no_signal_keeps_one_document() {
        let labels = vec![None, None];
        let blanks = vec![false, false];
        assert_eq!(segment_boundaries(&labels, &blanks), vec![vec![0, 1]]);
    }

    #[test]
    fn blank_and_reset_combined() {
        let labels = vec![ar(1), ar(2), None, ar(1)];
        let blanks = vec![false, false, true, false];
        assert_eq!(segment_boundaries(&labels, &blanks), vec![vec![0, 1], vec![3]]);
    }
}
