//! Core data model: the three-state verdict and the issues that drive it.
//!
//! `pagecheck` is deliberately conservative. It only ever claims `COMPLETE`
//! when it has *positive evidence* that nothing is missing — a verified page
//! number sequence (see `pagenum`). A clean document with no readable numbers
//! is `UNKNOWN`, not `COMPLETE`: absence of detected defects is not proof of
//! completeness.

use serde::Serialize;

use crate::pagenum::SequenceResult;

/// The verdict for a single document (a group of scanned pages).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Verdict {
    /// Positive evidence the scan is faithful AND the page sequence is intact
    /// (every page numbered, contiguous, agreeing with any stated total).
    Complete,
    /// A concrete defect was found: the scan is not a faithful capture.
    Incomplete,
    /// No defect found, but completeness cannot be proven — page numbers were
    /// unreadable, OCR was off, or only some pages were numbered. Needs a human.
    Unknown,
}

impl Verdict {
    pub fn tag(self) -> &'static str {
        match self {
            Verdict::Complete => "COMPLETE",
            Verdict::Incomplete => "INCOMPLETE",
            Verdict::Unknown => "UNKNOWN",
        }
    }
}

/// A single problem found on a page. Every variant here is a *defect* that
/// forces the document to `INCOMPLETE`, except `Unreadable`, which only means
/// "I could not judge this page" and keeps the document at `UNKNOWN`.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "issue", rename_all = "snake_case")]
pub enum Issue {
    /// The page is (near-)empty. Likely an accidental blank or a failed capture.
    Blank { ink_ratio: f32 },
    /// Resolution is below what is usable for an archival scan.
    LowResolution { width: u32, height: u32 },
    /// Content bleeds to one or more image edges — the original may be cropped.
    PossibleCrop { edges: Vec<String> },
    /// This page is visually (near-)identical to another — likely a double feed.
    Duplicate { of: String },
    /// The page is rotated/skewed beyond the acceptable angle.
    Skewed { degrees: f32 },
    /// The file could not be decoded as an image.
    Unreadable { reason: String },
}

impl Issue {
    /// Does this issue make the scan *provably* unfaithful (→ INCOMPLETE),
    /// or does it merely block judgement (→ keeps UNKNOWN)?
    pub fn is_defect(&self) -> bool {
        !matches!(self, Issue::Unreadable { .. })
    }

    pub fn describe(&self) -> String {
        match self {
            Issue::Blank { ink_ratio } => {
                format!("blank page (ink {:.2}%)", ink_ratio * 100.0)
            }
            Issue::LowResolution { width, height } => {
                format!("low resolution ({width}x{height})")
            }
            Issue::PossibleCrop { edges } => {
                format!("possible crop at {} edge(s)", edges.join("+"))
            }
            Issue::Duplicate { of } => format!("duplicate of {of}"),
            Issue::Skewed { degrees } => format!("skewed {degrees:+.1}°"),
            Issue::Unreadable { reason } => format!("unreadable: {reason}"),
        }
    }
}

/// Findings for one page.
#[derive(Debug, Clone, Serialize)]
pub struct PageReport {
    pub file: String,
    pub issues: Vec<Issue>,
}

/// Findings for one document (a group of pages).
#[derive(Debug, Clone, Serialize)]
pub struct DocumentReport {
    pub name: String,
    pub page_count: usize,
    pub verdict: Verdict,
    pub sequence: SequenceResult,
    pub pages: Vec<PageReport>,
}

impl DocumentReport {
    /// Derive the verdict from the page issues and the page-number sequence.
    ///
    /// Precedence: any concrete defect (or a provable numbering gap) →
    /// `INCOMPLETE`; otherwise a verified contiguous sequence → `COMPLETE`;
    /// otherwise `UNKNOWN`. `COMPLETE` is reachable *only* through positive
    /// sequence proof.
    pub fn new(name: String, pages: Vec<PageReport>, sequence: SequenceResult) -> Self {
        let page_count = pages.len();
        let has_defect = pages
            .iter()
            .any(|p| p.issues.iter().any(Issue::is_defect));
        let verdict = if has_defect || matches!(sequence, SequenceResult::Gap { .. }) {
            Verdict::Incomplete
        } else if matches!(sequence, SequenceResult::Verified { .. }) {
            Verdict::Complete
        } else {
            Verdict::Unknown
        };
        DocumentReport {
            name,
            page_count,
            verdict,
            sequence,
            pages,
        }
    }

    /// Pages that carry at least one issue — the human review queue.
    pub fn flagged_pages(&self) -> impl Iterator<Item = &PageReport> {
        self.pages.iter().filter(|p| !p.issues.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pagenum::SequenceResult;

    fn clean(file: &str) -> PageReport {
        PageReport { file: file.into(), issues: vec![] }
    }
    fn defective(file: &str) -> PageReport {
        PageReport { file: file.into(), issues: vec![Issue::Blank { ink_ratio: 0.0 }] }
    }

    #[test]
    fn complete_needs_verified_sequence_and_no_defects() {
        let r = DocumentReport::new(
            "d".into(),
            vec![clean("1"), clean("2")],
            SequenceResult::Verified { from: 1, to: 2, total: None },
        );
        assert_eq!(r.verdict, Verdict::Complete);
    }

    #[test]
    fn gap_is_incomplete_even_with_clean_pages() {
        let r = DocumentReport::new(
            "d".into(),
            vec![clean("1"), clean("2")],
            SequenceResult::Gap { reason: "x".into() },
        );
        assert_eq!(r.verdict, Verdict::Incomplete);
    }

    #[test]
    fn a_defect_overrides_a_verified_sequence() {
        let r = DocumentReport::new(
            "d".into(),
            vec![defective("1"), clean("2")],
            SequenceResult::Verified { from: 1, to: 2, total: None },
        );
        assert_eq!(r.verdict, Verdict::Incomplete);
    }

    #[test]
    fn clean_but_unverified_stays_unknown() {
        let r = DocumentReport::new(
            "d".into(),
            vec![clean("1")],
            SequenceResult::Unverified { reason: "x".into() },
        );
        assert_eq!(r.verdict, Verdict::Unknown);
    }
}
