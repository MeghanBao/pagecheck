//! Page-number verification — the check that can finally earn a `COMPLETE`
//! verdict.
//!
//! Two independent concerns live here:
//!   1. **Parsing** German page labels out of (noisy) text — pure, fully
//!      tested, and the real moat. Handles `Seite 3 von 12`, `Blatt 3`,
//!      `S. 3`, dash-wrapped `- 3 -`, and roman numerals.
//!   2. **OCR** — an *optional* capability that shells out to the `tesseract`
//!      CLI if present. If tesseract is missing we read no numbers and the
//!      document stays `UNKNOWN`; we never fabricate a `COMPLETE`.

use std::process::Command;
use std::sync::OnceLock;

use image::{DynamicImage, GenericImageView};
use regex::Regex;
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Numbering {
    Arabic,
    Roman,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedPage {
    pub number: u32,
    /// The `Y` in `Seite X von Y`, when stated.
    pub total: Option<u32>,
    pub kind: Numbering,
}

/// Outcome of analysing a document's page numbers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "sequence", rename_all = "snake_case")]
pub enum SequenceResult {
    /// Every page carries a number forming one contiguous run (and any stated
    /// total agrees). This is positive proof of completeness.
    Verified {
        from: u32,
        to: u32,
        total: Option<u32>,
    },
    /// A page is provably missing (a numbering gap, or fewer pages than the
    /// stated total).
    Gap { reason: String },
    /// Numbers could not establish completeness either way.
    Unverified { reason: String },
}

impl SequenceResult {
    pub fn reason(&self) -> String {
        match self {
            SequenceResult::Verified { from, to, total } => match total {
                Some(t) => format!("pages {from}–{to} present, matches stated total {t}"),
                None => format!("pages {from}–{to} present, contiguous"),
            },
            SequenceResult::Gap { reason } | SequenceResult::Unverified { reason } => reason.clone(),
        }
    }
}

struct Patterns {
    seite_von: Regex,
    seite_blatt_num: Regex,
    seite_blatt_roman: Regex,
    dash_num: Regex,
    dash_roman: Regex,
    bare_num: Regex,
}

fn patterns() -> &'static Patterns {
    static P: OnceLock<Patterns> = OnceLock::new();
    P.get_or_init(|| Patterns {
        seite_von: Regex::new(r"(?i)seite\s*(\d{1,4})\s*(?:von|/)\s*(\d{1,4})").unwrap(),
        seite_blatt_num: Regex::new(r"(?i)(?:seite|blatt|s\.)\s*(\d{1,4})\b").unwrap(),
        seite_blatt_roman: Regex::new(r"(?i)(?:seite|blatt)\s+([ivxlcdm]{1,15})\b").unwrap(),
        dash_num: Regex::new(r"(?m)^\s*[-–—]\s*(\d{1,4})\s*[-–—]\s*$").unwrap(),
        dash_roman: Regex::new(r"(?mi)^\s*[-–—]\s*([ivxlcdm]{1,15})\s*[-–—]\s*$").unwrap(),
        bare_num: Regex::new(r"(?m)^\s*(\d{1,4})\s*$").unwrap(),
    })
}

/// Parse a page label from a (possibly noisy) block of OCR text. Tries the most
/// specific, highest-confidence patterns first.
pub fn parse_page_label(text: &str) -> Option<ParsedPage> {
    let p = patterns();

    if let Some(c) = p.seite_von.captures(text) {
        let number = c[1].parse().ok()?;
        let total = c[2].parse().ok();
        return Some(ParsedPage {
            number,
            total,
            kind: Numbering::Arabic,
        });
    }
    if let Some(c) = p.seite_blatt_num.captures(text) {
        return Some(ParsedPage {
            number: c[1].parse().ok()?,
            total: None,
            kind: Numbering::Arabic,
        });
    }
    if let Some(c) = p.seite_blatt_roman.captures(text)
        && let Some(n) = roman_value(&c[1])
    {
        return Some(ParsedPage {
            number: n,
            total: None,
            kind: Numbering::Roman,
        });
    }
    if let Some(c) = p.dash_num.captures(text) {
        return Some(ParsedPage {
            number: c[1].parse().ok()?,
            total: None,
            kind: Numbering::Arabic,
        });
    }
    if let Some(c) = p.dash_roman.captures(text)
        && let Some(n) = roman_value(&c[1])
    {
        return Some(ParsedPage {
            number: n,
            total: None,
            kind: Numbering::Roman,
        });
    }
    if let Some(c) = p.bare_num.captures(text) {
        return Some(ParsedPage {
            number: c[1].parse().ok()?,
            total: None,
            kind: Numbering::Arabic,
        });
    }
    None
}

/// Convert a roman numeral (any case) to its value, rejecting non-canonical or
/// implausible input so stray words like `mix` don't parse.
pub fn roman_value(s: &str) -> Option<u32> {
    let mut total = 0i64;
    let mut prev = 0i64;
    for ch in s.chars().rev() {
        let v = match ch.to_ascii_lowercase() {
            'i' => 1,
            'v' => 5,
            'x' => 10,
            'l' => 50,
            'c' => 100,
            'd' => 500,
            'm' => 1000,
            _ => return None,
        };
        if v < prev {
            total -= v;
        } else {
            total += v;
            prev = v;
        }
    }
    let n = u32::try_from(total).ok()?;
    if n == 0 || n > 3999 {
        return None;
    }
    // Reject non-canonical spellings (e.g. `iiii`, `vv`) by round-tripping.
    (to_roman(n) == s.to_ascii_lowercase()).then_some(n)
}

fn to_roman(mut n: u32) -> String {
    const TABLE: &[(u32, &str)] = &[
        (1000, "m"),
        (900, "cm"),
        (500, "d"),
        (400, "cd"),
        (100, "c"),
        (90, "xc"),
        (50, "l"),
        (40, "xl"),
        (10, "x"),
        (9, "ix"),
        (5, "v"),
        (4, "iv"),
        (1, "i"),
    ];
    let mut out = String::new();
    for &(v, sym) in TABLE {
        while n >= v {
            out.push_str(sym);
            n -= v;
        }
    }
    out
}

/// Decide whether a document's pages form a provably complete sequence.
/// Conservative: a `Verified` result (→ COMPLETE) requires *every* page to
/// carry an arabic number forming a contiguous run that agrees with any stated
/// total.
pub fn analyze_sequence(labels: &[Option<ParsedPage>]) -> SequenceResult {
    let n = labels.len();
    if n == 0 {
        return SequenceResult::Unverified {
            reason: "document has no pages".into(),
        };
    }

    let mut arabic: Vec<(usize, u32)> = Vec::new();
    let mut romans = 0usize;
    let mut total: Option<u32> = None;
    for (i, label) in labels.iter().enumerate() {
        if let Some(p) = label {
            if let Some(t) = p.total {
                total = Some(total.map_or(t, |cur| cur.max(t)));
            }
            match p.kind {
                Numbering::Arabic => arabic.push((i, p.number)),
                Numbering::Roman => romans += 1,
            }
        }
    }

    // A stated total is the strongest signal: trust it against the page count.
    if let Some(t) = total {
        let t = t as usize;
        if t > n {
            return SequenceResult::Gap {
                reason: format!(
                    "document states {t} pages ('von {t}') but {n} were scanned — {} missing",
                    t - n
                ),
            };
        }
        if t < n {
            return SequenceResult::Unverified {
                reason: format!("more pages scanned ({n}) than the stated total ({t}); needs review"),
            };
        }
    }

    if arabic.is_empty() {
        let reason = if romans > 0 {
            "only roman-numeral pages detected; sequence not verified".into()
        } else {
            "no page numbers detected".into()
        };
        return SequenceResult::Unverified { reason };
    }

    arabic.sort_by_key(|x| x.0);
    for w in arabic.windows(2) {
        let (i1, n1) = w[0];
        let (i2, n2) = w[1];
        if i2 == i1 + 1 {
            if n2 > n1 + 1 {
                return SequenceResult::Gap {
                    reason: format!(
                        "page number jumps {n1}→{n2} between scan #{} and #{} — {} missing",
                        i1 + 1,
                        i2 + 1,
                        n2 - n1 - 1
                    ),
                };
            }
            if n2 <= n1 {
                return SequenceResult::Unverified {
                    reason: format!("page numbers not increasing ({n1} then {n2}); possible misorder"),
                };
            }
        }
    }

    if arabic.len() == n {
        let first = arabic[0].1;
        let contiguous = arabic
            .iter()
            .enumerate()
            .all(|(k, (_, num))| *num == first + k as u32);
        if contiguous {
            return SequenceResult::Verified {
                from: first,
                to: first + n as u32 - 1,
                total,
            };
        }
        return SequenceResult::Unverified {
            reason: "every page numbered, but not a contiguous run".into(),
        };
    }

    SequenceResult::Unverified {
        reason: format!(
            "{}/{} pages had a readable number; no gap found but completeness unproven",
            arabic.len(),
            n
        ),
    }
}

/// Is the `tesseract` CLI callable?
pub fn tesseract_available() -> bool {
    Command::new("tesseract")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// OCR the header and footer bands of a page (where page numbers live) and
/// return the combined text. Returns `None` if OCR could not run.
pub fn ocr_page(img: &DynamicImage, lang: &str) -> Option<String> {
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return None;
    }
    let band = ((h as f32 * 0.15) as u32).max(1);
    let regions = [
        img.crop_imm(0, 0, w, band),
        img.crop_imm(0, h - band, w, band),
    ];

    let mut text = String::new();
    let mut any = false;
    for region in regions {
        if let Some(t) = run_tesseract(&region, lang) {
            any = true;
            text.push_str(&t);
            text.push('\n');
        }
    }
    any.then_some(text)
}

fn run_tesseract(img: &DynamicImage, lang: &str) -> Option<String> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);

    let id = COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp = std::env::temp_dir().join(format!("pagecheck-ocr-{}-{}.png", std::process::id(), id));
    img.save(&tmp).ok()?;

    let out = Command::new("tesseract")
        .arg(&tmp)
        .arg("stdout")
        .args(["-l", lang, "--psm", "6"])
        .output();
    let _ = std::fs::remove_file(&tmp);

    let out = out.ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8(out.stdout).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ar(n: u32) -> Option<ParsedPage> {
        Some(ParsedPage { number: n, total: None, kind: Numbering::Arabic })
    }
    fn ar_tot(n: u32, t: u32) -> Option<ParsedPage> {
        Some(ParsedPage { number: n, total: Some(t), kind: Numbering::Arabic })
    }
    fn ro(n: u32) -> Option<ParsedPage> {
        Some(ParsedPage { number: n, total: None, kind: Numbering::Roman })
    }

    #[test]
    fn parses_seite_von() {
        let p = parse_page_label("Kopfzeile\nSeite 3 von 12\n").unwrap();
        assert_eq!(p.number, 3);
        assert_eq!(p.total, Some(12));
        assert_eq!(p.kind, Numbering::Arabic);
    }

    #[test]
    fn parses_blatt_and_s_dot_and_dash() {
        assert_eq!(parse_page_label("Blatt 7").unwrap().number, 7);
        assert_eq!(parse_page_label("S. 5").unwrap().number, 5);
        assert_eq!(parse_page_label("  - 4 -  ").unwrap().number, 4);
    }

    #[test]
    fn parses_roman_only_with_context() {
        assert_eq!(parse_page_label("Seite iv").unwrap().number, 4);
        assert_eq!(parse_page_label("- iii -").unwrap().number, 3);
        // A stray word must not be read as a roman numeral.
        assert!(parse_page_label("mixture of things").is_none());
    }

    #[test]
    fn roman_rejects_non_canonical() {
        assert_eq!(roman_value("iv"), Some(4));
        assert_eq!(roman_value("ix"), Some(9));
        assert_eq!(roman_value("iiii"), None);
        assert_eq!(roman_value("vv"), None);
    }

    #[test]
    fn verified_when_every_page_numbered_contiguously() {
        let labels = vec![ar(1), ar(2), ar(3), ar(4), ar(5)];
        assert!(matches!(
            analyze_sequence(&labels),
            SequenceResult::Verified { from: 1, to: 5, total: None }
        ));
    }

    #[test]
    fn verified_matches_stated_total() {
        let labels = vec![ar(1), ar(2), ar_tot(3, 3)];
        assert!(matches!(
            analyze_sequence(&labels),
            SequenceResult::Verified { total: Some(3), .. }
        ));
    }

    #[test]
    fn gap_on_internal_jump() {
        let labels = vec![ar(1), ar(2), ar(4)];
        assert!(matches!(analyze_sequence(&labels), SequenceResult::Gap { .. }));
    }

    #[test]
    fn gap_when_fewer_than_stated_total() {
        let labels = vec![ar(1), ar(2), ar_tot(3, 10)];
        assert!(matches!(analyze_sequence(&labels), SequenceResult::Gap { .. }));
    }

    #[test]
    fn unverified_without_numbers_or_partial() {
        assert!(matches!(
            analyze_sequence(&[None, None]),
            SequenceResult::Unverified { .. }
        ));
        // partial coverage: page 2 unread
        assert!(matches!(
            analyze_sequence(&[ar(1), None, ar(3)]),
            SequenceResult::Unverified { .. }
        ));
        // roman-only front matter
        assert!(matches!(
            analyze_sequence(&[ro(1), ro(2)]),
            SequenceResult::Unverified { .. }
        ));
    }

    #[test]
    fn unverified_on_misorder() {
        let labels = vec![ar(3), ar(2)];
        assert!(matches!(
            analyze_sequence(&labels),
            SequenceResult::Unverified { .. }
        ));
    }
}
