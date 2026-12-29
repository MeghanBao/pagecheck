//! Core data model: the three-state verdict and the issues that drive it.
//!
//! `pagecheck` is deliberately conservative. It only ever claims `COMPLETE`
//! when it has *positive evidence* that nothing is missing (page-sequence
//! verification — a later phase). Until then a clean document is `UNKNOWN`,
//! not `COMPLETE`: absence of detected defects is not proof of completeness.

use serde::Serialize;

/// The verdict for a single document (a group of scanned pages).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Verdict {
    /// Positive evidence the scan is faithful AND the page sequence is intact.
    /// Reserved for phase 2 (page-number verification). The MVP never emits this.
    Complete,
    /// A concrete defect was found: the scan is not a faithful capture.
    Incomplete,
    /// No defect found, but completeness cannot be proven yet. Needs a human
    /// (or phase-2 page-number checks). This is the honest default for a clean
    /// scan in the MVP.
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
    pub pages: Vec<PageReport>,
}

impl DocumentReport {
    /// Derive the verdict from the collected page issues.
    pub fn new(name: String, pages: Vec<PageReport>) -> Self {
        let page_count = pages.len();
        let has_defect = pages
            .iter()
            .any(|p| p.issues.iter().any(Issue::is_defect));
        let verdict = if has_defect {
            Verdict::Incomplete
        } else {
            // Clean, but we have no positive proof of completeness yet.
            Verdict::Unknown
        };
        DocumentReport {
            name,
            page_count,
            verdict,
            pages,
        }
    }

    /// Pages that carry at least one issue — the human review queue.
    pub fn flagged_pages(&self) -> impl Iterator<Item = &PageReport> {
        self.pages.iter().filter(|p| !p.issues.is_empty())
    }
}
