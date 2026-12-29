//! Generate a synthetic scan batch under `sample_scans/` so you can see
//! pagecheck react to each defect class without needing a scanner.
//!
//!   cargo run --example make_fixtures
//!   cargo run -- sample_scans

use image::{GrayImage, Luma};
use std::path::Path;

/// A white A4-ish page at ~200 dpi.
fn blank(w: u32, h: u32) -> GrayImage {
    GrayImage::from_pixel(w, h, Luma([255]))
}

/// A page with a few dark "text" bars, kept well away from the edges.
fn with_lines(w: u32, h: u32, rows: &[u32]) -> GrayImage {
    let mut img = blank(w, h);
    let margin = w / 10;
    for &r in rows {
        for yy in r..(r + 24).min(h) {
            for x in margin..(w - margin) {
                img.put_pixel(x, yy, Luma([30]));
            }
        }
    }
    img
}

/// A page whose content runs into the right and bottom edges (crop signal).
fn cropped(w: u32, h: u32) -> GrayImage {
    let mut img = with_lines(w, h, &[300, 600, 900]);
    let bh = (h as f32 * 0.012) as u32 + 2;
    let bw = (w as f32 * 0.012) as u32 + 2;
    for y in (h - bh)..h {
        for x in 0..w {
            img.put_pixel(x, y, Luma([20]));
        }
    }
    for x in (w - bw)..w {
        for y in 0..h {
            img.put_pixel(x, y, Luma([20]));
        }
    }
    img
}

fn save(img: &GrayImage, path: &str) {
    if let Some(parent) = Path::new(path).parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    img.save(path).unwrap();
    println!("wrote {path}");
}

fn main() {
    const W: u32 = 1700;
    const H: u32 = 2200;

    // Akte-001 — a document with several defects.
    save(&with_lines(W, H, &[200, 500, 800]), "sample_scans/Akte-001/page_01.png");
    save(&with_lines(W, H, &[250, 650, 1050]), "sample_scans/Akte-001/page_02.png");
    save(&blank(W, H), "sample_scans/Akte-001/page_03.png");
    save(&with_lines(600, 800, &[150, 300]), "sample_scans/Akte-001/page_04.png");
    save(&cropped(W, H), "sample_scans/Akte-001/page_05.png");

    // Akte-002 — clean: no defects, but completeness is still unproven.
    save(&with_lines(W, H, &[300, 700, 1100]), "sample_scans/Akte-002/page_01.png");
    save(&with_lines(W, H, &[400, 900, 1400]), "sample_scans/Akte-002/page_02.png");

    // Akte-003 — a double feed: scan2 duplicates scan1.
    let dup = with_lines(W, H, &[350, 750, 1150]);
    save(&dup, "sample_scans/Akte-003/scan1.png");
    save(&dup, "sample_scans/Akte-003/scan2.png");
}
