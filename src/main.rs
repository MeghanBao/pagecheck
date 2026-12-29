//! pagecheck — a completeness gate for scanned documents.
//!
//! Before an old paper file is archived, pagecheck inspects the raw scan and
//! answers one question per document: can I trust this capture is whole?
//! It returns a conservative three-state verdict (COMPLETE / INCOMPLETE /
//! UNKNOWN) and a human review queue — it never claims COMPLETE without proof.

mod checks;
mod document;
mod model;
mod pagenum;
mod pdf;
mod split;

use std::path::{Path, PathBuf};

use anyhow::Result;
use clap::Parser;
use serde::Serialize;

use checks::Thresholds;
use model::{DocumentReport, Issue, PageReport, Verdict};
use pagenum::{ParsedPage, SequenceResult};

#[derive(Parser)]
#[command(
    name = "pagecheck",
    version,
    about = "Completeness gate for scanned documents — prove the scan is whole before you archive."
)]
struct Cli {
    /// Directory of scans. Each sub-directory is treated as a separate document;
    /// a directory of loose images is treated as one document.
    path: PathBuf,
    /// Emit machine-readable JSON instead of the text report.
    #[arg(long)]
    json: bool,
    /// List every page, not only the flagged ones.
    #[arg(long)]
    verbose: bool,
    /// Minimum acceptable pixel count on the short side of a page.
    #[arg(long, value_name = "PX")]
    min_side_px: Option<u32>,
    /// OCR language for page-number detection (tesseract code, e.g. deu, eng).
    #[arg(long, default_value = "deu")]
    lang: String,
    /// Skip page-number OCR entirely (no COMPLETE verdict is then possible).
    #[arg(long)]
    no_ocr: bool,
    /// Treat each input folder as a batch and split it into separate documents
    /// at blank separator pages and page-number resets (heuristic).
    #[arg(long)]
    split: bool,
}

#[derive(Serialize)]
struct Summary {
    complete: usize,
    incomplete: usize,
    unknown: usize,
}

#[derive(Serialize)]
struct Report {
    tool: &'static str,
    version: &'static str,
    summary: Summary,
    documents: Vec<DocumentReport>,
}

fn main() -> Result<()> {
    let cli = Cli::parse();

    let mut thresholds = Thresholds::default();
    if let Some(px) = cli.min_side_px {
        thresholds.min_side_px = px;
    }

    let ocr_enabled = !cli.no_ocr && pagenum::tesseract_available();
    if !cli.no_ocr && !ocr_enabled {
        eprintln!(
            "note: tesseract not found — page numbers unchecked, so no COMPLETE \
             verdicts. Install tesseract + the '{}' language data to enable.",
            cli.lang
        );
    }
    let ocr = ocr_enabled.then_some(cli.lang.as_str());

    // PDF rasterisation is optional (poppler's pdftoppm); temp pages live under
    // a per-run directory that we remove at the end.
    let tmp_root = std::env::temp_dir().join(format!("pagecheck-{}", std::process::id()));
    let pdf_ctx = if pdf::pdftoppm_available() {
        std::fs::create_dir_all(&tmp_root).ok();
        Some(document::PdfCtx {
            tmp_root: &tmp_root,
            dpi: 200,
        })
    } else {
        None
    };

    let docs = document::discover(&cli.path, pdf_ctx.as_ref())?;
    let reports: Vec<DocumentReport> = docs
        .iter()
        .flat_map(|d| check_document(d, &thresholds, ocr, cli.split))
        .collect();

    let _ = std::fs::remove_dir_all(&tmp_root);

    let summary = Summary {
        complete: count(&reports, Verdict::Complete),
        incomplete: count(&reports, Verdict::Incomplete),
        unknown: count(&reports, Verdict::Unknown),
    };

    if cli.json {
        let report = Report {
            tool: "pagecheck",
            version: env!("CARGO_PKG_VERSION"),
            summary,
            documents: reports,
        };
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        print_text(&reports, &summary, cli.verbose);
    }
    Ok(())
}

fn count(reports: &[DocumentReport], v: Verdict) -> usize {
    reports.iter().filter(|r| r.verdict == v).count()
}

/// Sequence verdict for a set of page labels, respecting whether OCR ran.
fn sequence_for(ocr: Option<&str>, labels: &[Option<ParsedPage>]) -> SequenceResult {
    match ocr {
        Some(_) => pagenum::analyze_sequence(labels),
        None => SequenceResult::Unverified {
            reason: "page-number OCR disabled (--no-ocr or tesseract missing)".into(),
        },
    }
}

/// Inspect every page of a document, run the cross-page duplicate pass, then
/// either emit one report or — in `--split` mode — split the batch into the
/// documents it contains and report on each.
fn check_document(
    doc: &document::Document,
    t: &Thresholds,
    ocr: Option<&str>,
    split: bool,
) -> Vec<DocumentReport> {
    let mut pages = Vec::with_capacity(doc.pages.len());
    let mut hashes = Vec::with_capacity(doc.pages.len());
    let mut labels = Vec::with_capacity(doc.pages.len());
    for page_path in &doc.pages {
        let (report, hash, label) = check_page(page_path, t, ocr);
        pages.push(report);
        hashes.push(hash);
        labels.push(label);
    }
    mark_duplicates(&mut pages, &hashes, t);

    if !split {
        let sequence = sequence_for(ocr, &labels);
        return vec![DocumentReport::new(doc.name.clone(), pages, sequence)];
    }

    let blanks: Vec<bool> = pages
        .iter()
        .map(|p| p.issues.iter().any(|i| matches!(i, Issue::Blank { .. })))
        .collect();
    let segments = split::segment_boundaries(&labels, &blanks);
    segments
        .iter()
        .enumerate()
        .map(|(k, idxs)| {
            let seg_pages: Vec<PageReport> = idxs.iter().map(|&i| pages[i].clone()).collect();
            let seg_labels: Vec<Option<ParsedPage>> =
                idxs.iter().map(|&i| labels[i].clone()).collect();
            let sequence = sequence_for(ocr, &seg_labels);
            DocumentReport::new(format!("{} [{}]", doc.name, k + 1), seg_pages, sequence)
        })
        .collect()
}

fn check_page(
    path: &Path,
    t: &Thresholds,
    ocr: Option<&str>,
) -> (PageReport, Option<[u64; 4]>, Option<ParsedPage>) {
    let file = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("?")
        .to_string();

    let img = match image::open(path) {
        Ok(i) => i,
        Err(e) => {
            return (
                PageReport {
                    file,
                    issues: vec![Issue::Unreadable {
                        reason: e.to_string(),
                    }],
                },
                None,
                None,
            );
        }
    };

    let gray = img.to_luma8();
    let mut issues = Vec::new();

    // A blank page is reported, and we skip hashing it so blanks don't get
    // cross-flagged as duplicates of one another.
    let blank = checks::is_blank(&gray, t);
    if let Some(ratio) = blank {
        issues.push(Issue::Blank { ink_ratio: ratio });
    }
    if let Some((w, h)) = checks::low_resolution(&img, t) {
        issues.push(Issue::LowResolution {
            width: w,
            height: h,
        });
    }
    let edges = checks::crop_edges(&gray, t);
    if !edges.is_empty() {
        issues.push(Issue::PossibleCrop { edges });
    }
    if blank.is_none() {
        let skew = checks::skew_angle(&gray, t.ink_level);
        if skew.abs() > t.max_skew_deg {
            issues.push(Issue::Skewed { degrees: skew });
        }
    }

    let hash = if blank.is_some() {
        None
    } else {
        Some(checks::average_hash(&img))
    };

    // Read the page number from the header/footer bands, when OCR is enabled.
    // A blank page carries no number — don't bother.
    let label = if blank.is_some() {
        None
    } else {
        ocr.and_then(|lang| pagenum::ocr_page(&img, lang))
            .and_then(|text| pagenum::parse_page_label(&text))
    };

    (PageReport { file, issues }, hash, label)
}

/// Flag each page that is near-identical to an earlier page in the document.
fn mark_duplicates(pages: &mut [PageReport], hashes: &[Option<[u64; 4]>], t: &Thresholds) {
    for i in 0..pages.len() {
        let Some(hi) = hashes[i] else { continue };
        for j in 0..i {
            if let Some(hj) = hashes[j]
                && checks::hash_distance(&hi, &hj) <= t.dup_max_distance
            {
                let of = pages[j].file.clone();
                pages[i].issues.push(Issue::Duplicate { of });
                break;
            }
        }
    }
}

fn print_text(reports: &[DocumentReport], summary: &Summary, verbose: bool) {
    println!("pagecheck — {} document(s)\n", reports.len());

    for r in reports {
        let note = match r.verdict {
            Verdict::Unknown => "  — no defects found; completeness not verified",
            _ => "",
        };
        println!(
            "[{}] {}  ({} page(s)){}",
            r.verdict.tag(),
            r.name,
            r.page_count,
            note
        );
        println!("    · pages: {}", r.sequence.reason());
        let shown: Vec<&PageReport> = if verbose {
            r.pages.iter().collect()
        } else {
            r.flagged_pages().collect()
        };
        for p in shown {
            if p.issues.is_empty() {
                println!("    {} — ok", p.file);
            } else {
                for issue in &p.issues {
                    println!("    {} — {}", p.file, issue.describe());
                }
            }
        }
    }

    println!(
        "\nSummary: {} complete, {} incomplete, {} unknown",
        summary.complete, summary.incomplete, summary.unknown
    );

    let queue: Vec<&str> = reports
        .iter()
        .filter(|r| r.verdict != Verdict::Complete)
        .map(|r| r.name.as_str())
        .collect();
    if queue.is_empty() {
        println!("Review queue: empty — every document is verified complete.");
    } else {
        println!("Review queue (needs a human): {}", queue.join(", "));
    }
}
