//! Turn an input directory into a list of documents, each an ordered list of
//! page image files.
//!
//! Layout rules (MVP, raster scans — one image file per page):
//!   * If the input directory has sub-directories, each immediate sub-directory
//!     is one document and the images inside it are its pages.
//!   * Otherwise the input directory itself is a single document.
//!
//! Pages are ordered by a natural sort so `page2` precedes `page10`.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

const IMAGE_EXTS: &[&str] = &["png", "jpg", "jpeg", "tif", "tiff", "bmp", "webp"];

pub struct Document {
    pub name: String,
    pub pages: Vec<PathBuf>,
}

fn is_image(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| IMAGE_EXTS.contains(&e.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

fn image_files_in(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .with_context(|| format!("reading {}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_file() && is_image(p))
        .collect();
    files.sort_by(|a, b| natural_cmp(&file_key(a), &file_key(b)));
    Ok(files)
}

fn sub_dirs(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(dir)
        .with_context(|| format!("reading {}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_dir())
        .collect();
    dirs.sort();
    Ok(dirs)
}

fn file_key(p: &Path) -> String {
    p.file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_string()
}

/// Discover the documents under `root`.
pub fn discover(root: &Path) -> Result<Vec<Document>> {
    anyhow::ensure!(root.is_dir(), "{} is not a directory", root.display());

    let dirs = sub_dirs(root)?;
    if dirs.is_empty() {
        let pages = image_files_in(root)?;
        let name = root
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("(root)")
            .to_string();
        return Ok(vec![Document { name, pages }]);
    }

    let mut docs = Vec::new();
    for d in dirs {
        let pages = image_files_in(&d)?;
        if pages.is_empty() {
            continue;
        }
        let name = d
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("(unnamed)")
            .to_string();
        docs.push(Document { name, pages });
    }
    Ok(docs)
}

/// Compare two strings treating runs of digits as numbers, so that
/// `page2 < page10`.
fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let mut ai = a.chars().peekable();
    let mut bi = b.chars().peekable();
    loop {
        match (ai.peek().copied(), bi.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(ca), Some(cb)) => {
                if ca.is_ascii_digit() && cb.is_ascii_digit() {
                    let na = take_number(&mut ai);
                    let nb = take_number(&mut bi);
                    match na.cmp(&nb) {
                        Ordering::Equal => continue,
                        other => return other,
                    }
                } else {
                    match ca.to_ascii_lowercase().cmp(&cb.to_ascii_lowercase()) {
                        Ordering::Equal => {
                            ai.next();
                            bi.next();
                        }
                        other => return other,
                    }
                }
            }
        }
    }
}

fn take_number(it: &mut std::iter::Peekable<std::str::Chars>) -> u64 {
    let mut n: u64 = 0;
    while let Some(c) = it.peek().copied() {
        if let Some(d) = c.to_digit(10) {
            n = n.saturating_mul(10).saturating_add(d as u64);
            it.next();
        } else {
            break;
        }
    }
    n
}

#[cfg(test)]
mod tests {
    use super::natural_cmp;
    use std::cmp::Ordering;

    #[test]
    fn digits_sort_numerically() {
        assert_eq!(natural_cmp("page2.png", "page10.png"), Ordering::Less);
        assert_eq!(natural_cmp("page10.png", "page2.png"), Ordering::Greater);
        assert_eq!(natural_cmp("scan1", "scan1"), Ordering::Equal);
    }
}
