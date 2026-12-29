//! Optional PDF support. Consistent with the OCR design: pagecheck does **not**
//! link a PDF engine (that would mean a heavy native build dependency and kill
//! the single-binary story). Instead it shells out to `pdftoppm` (poppler) to
//! rasterise pages, and if that tool is absent it simply skips PDFs with a note.
//!
//! A scanned PDF is just images in a wrapper, so once rasterised it flows
//! through exactly the same completeness gate as loose scans.

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result};

/// Is the `pdftoppm` CLI callable?
pub fn pdftoppm_available() -> bool {
    Command::new("pdftoppm")
        .arg("-h")
        .output()
        .map(|_| true)
        .unwrap_or(false)
}

/// Rasterise every page of `pdf` into `out_dir` at `dpi`, returning the page
/// image paths in order. `out_dir` should be unique per PDF.
pub fn rasterize(pdf: &Path, out_dir: &Path, dpi: u32) -> Result<Vec<PathBuf>> {
    std::fs::create_dir_all(out_dir)
        .with_context(|| format!("creating {}", out_dir.display()))?;
    let prefix = out_dir.join("page");

    let status = Command::new("pdftoppm")
        .args(["-png", "-r", &dpi.to_string()])
        .arg(pdf)
        .arg(&prefix)
        .status()
        .with_context(|| format!("running pdftoppm on {}", pdf.display()))?;
    anyhow::ensure!(status.success(), "pdftoppm failed on {}", pdf.display());

    // pdftoppm writes page-01.png, page-02.png, ... zero-padded, so a plain
    // lexical sort already yields page order.
    let mut pages: Vec<PathBuf> = std::fs::read_dir(out_dir)?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("png"))
        .collect();
    pages.sort();
    Ok(pages)
}
