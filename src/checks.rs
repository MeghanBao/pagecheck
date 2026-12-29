//! Deterministic, OCR-free page checks. Everything here is fast, explainable,
//! and runs over a whole archive batch without any model or network call.
//!
//! The OCR-assisted checks (German page-number gaps, document boundaries) live
//! in a later phase; this module is the trustworthy floor they build on.

use image::{DynamicImage, GenericImageView, GrayImage};

/// Tunable thresholds. Defaults aim at typical A4 archival scans.
#[derive(Debug, Clone, Copy)]
pub struct Thresholds {
    /// A pixel darker than this (0=black, 255=white) counts as ink.
    pub ink_level: u8,
    /// Below this ink fraction the page is considered blank.
    pub blank_ratio: f32,
    /// Minimum of (width, height) in pixels for an acceptable scan.
    pub min_side_px: u32,
    /// Border band thickness as a fraction of the image side.
    pub edge_band: f32,
    /// Ink fraction inside a border band above which we suspect a crop.
    pub edge_ink_ratio: f32,
    /// Hamming distance (over the 256-bit aHash) at/below which two pages are
    /// treated as duplicates.
    pub dup_max_distance: u32,
    /// Absolute skew angle (degrees) above which a page is flagged.
    pub max_skew_deg: f32,
}

impl Default for Thresholds {
    fn default() -> Self {
        Thresholds {
            ink_level: 200,
            blank_ratio: 0.004,
            min_side_px: 1000,
            edge_band: 0.012,
            edge_ink_ratio: 0.25,
            dup_max_distance: 10,
            max_skew_deg: 2.0,
        }
    }
}

/// Fraction of pixels darker than `ink_level`.
fn ink_ratio(gray: &GrayImage, ink_level: u8) -> f32 {
    let total = gray.as_raw().len();
    if total == 0 {
        return 0.0;
    }
    let ink = gray.as_raw().iter().filter(|&&p| p < ink_level).count();
    ink as f32 / total as f32
}

/// True when the page carries almost no ink.
pub fn is_blank(gray: &GrayImage, t: &Thresholds) -> Option<f32> {
    let r = ink_ratio(gray, t.ink_level);
    (r < t.blank_ratio).then_some(r)
}

/// Returns the dimensions when the scan is below the usable resolution floor.
pub fn low_resolution(img: &DynamicImage, t: &Thresholds) -> Option<(u32, u32)> {
    let (w, h) = img.dimensions();
    (w.min(h) < t.min_side_px).then_some((w, h))
}

/// Names any edge where content touches the border band — a crop signal.
pub fn crop_edges(gray: &GrayImage, t: &Thresholds) -> Vec<String> {
    let (w, h) = (gray.width(), gray.height());
    if w == 0 || h == 0 {
        return Vec::new();
    }
    let band_v = ((h as f32 * t.edge_band) as u32).max(1);
    let band_h = ((w as f32 * t.edge_band) as u32).max(1);

    let band_ratio = |x0: u32, y0: u32, x1: u32, y1: u32| -> f32 {
        let mut ink = 0u64;
        let mut total = 0u64;
        for y in y0..y1 {
            for x in x0..x1 {
                total += 1;
                if gray.get_pixel(x, y).0[0] < t.ink_level {
                    ink += 1;
                }
            }
        }
        if total == 0 {
            0.0
        } else {
            ink as f32 / total as f32
        }
    };

    let mut edges = Vec::new();
    if band_ratio(0, 0, w, band_v) > t.edge_ink_ratio {
        edges.push("top".to_string());
    }
    if band_ratio(0, h - band_v, w, h) > t.edge_ink_ratio {
        edges.push("bottom".to_string());
    }
    if band_ratio(0, 0, band_h, h) > t.edge_ink_ratio {
        edges.push("left".to_string());
    }
    if band_ratio(w - band_h, 0, w, h) > t.edge_ink_ratio {
        edges.push("right".to_string());
    }
    edges
}

/// Side length of the average-hash grid. 16x16 = 256 bits, fine enough to keep
/// genuinely different (but mostly-white) pages apart while still matching a
/// re-fed identical sheet.
const HASH_SIDE: u32 = 16;

/// A 256-bit average hash (aHash): downscale to 16x16, one bit per cell vs the
/// mean. Dependency-free; built to catch double-fed *identical* pages without
/// colliding sparse text pages.
pub fn average_hash(img: &DynamicImage) -> [u64; 4] {
    let small = img
        .resize_exact(HASH_SIDE, HASH_SIDE, image::imageops::FilterType::Triangle)
        .to_luma8();
    let px = small.as_raw();
    let mean = (px.iter().map(|&p| p as u32).sum::<u32>() / px.len() as u32) as u8;
    let mut hash = [0u64; 4];
    for (i, &p) in px.iter().enumerate() {
        if p >= mean {
            hash[i / 64] |= 1 << (i % 64);
        }
    }
    hash
}

/// Hamming distance between two average hashes.
pub fn hash_distance(a: &[u64; 4], b: &[u64; 4]) -> u32 {
    a.iter().zip(b).map(|(x, y)| (x ^ y).count_ones()).sum()
}

/// Estimate page skew (degrees) via the projection-profile method: the shear
/// angle at which dark pixels pile into the fewest rows (text lines aligning)
/// maximises the sum of squared row counts. Positive = content rotated so the
/// right side sits lower. Dependency-free and resampling-free.
pub fn skew_angle(gray: &GrayImage, ink_level: u8) -> f32 {
    // Downscale for speed; skew is a global property, fine detail is not needed.
    let target_w = 500u32.min(gray.width().max(1));
    let scale = target_w as f32 / gray.width().max(1) as f32;
    let target_h = ((gray.height() as f32 * scale) as u32).max(1);
    let small = image::imageops::resize(
        gray,
        target_w,
        target_h,
        image::imageops::FilterType::Triangle,
    );

    let dark: Vec<(f32, f32)> = small
        .enumerate_pixels()
        .filter(|(_, _, p)| p.0[0] < ink_level)
        .map(|(x, y, _)| (x as f32, y as f32))
        .collect();
    // Too little ink to judge (blank / near-blank).
    if dark.len() < 50 {
        return 0.0;
    }

    let h = target_h as usize;
    let mut best_angle = 0.0f32;
    let mut best_score = f32::MIN;
    let mut deg = -8.0f32;
    while deg <= 8.0 {
        let tan = deg.to_radians().tan();
        let mut hist = vec![0u32; h + 1];
        for &(x, y) in &dark {
            let row = (y - x * tan).round();
            if row >= 0.0 && (row as usize) < hist.len() {
                hist[row as usize] += 1;
            }
        }
        let score: f32 = hist.iter().map(|&c| (c as f32) * (c as f32)).sum();
        if score > best_score {
            best_score = score;
            best_angle = deg;
        }
        deg += 0.25;
    }
    best_angle
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{DynamicImage, GrayImage, Luma};

    fn white(w: u32, h: u32) -> GrayImage {
        GrayImage::from_pixel(w, h, Luma([255]))
    }

    #[test]
    fn blank_white_page_is_blank() {
        assert!(is_blank(&white(100, 100), &Thresholds::default()).is_some());
    }

    #[test]
    fn fully_inked_page_is_not_blank() {
        let g = GrayImage::from_pixel(100, 100, Luma([0]));
        assert!(is_blank(&g, &Thresholds::default()).is_none());
    }

    #[test]
    fn identical_images_have_zero_distance() {
        let mut g = white(200, 200);
        for x in 50..150 {
            g.put_pixel(x, 100, Luma([0]));
        }
        let img = DynamicImage::ImageLuma8(g);
        assert_eq!(hash_distance(&average_hash(&img), &average_hash(&img)), 0);
    }

    #[test]
    fn content_touching_bottom_edge_flags_crop() {
        let mut g = white(500, 500);
        for y in 495..500 {
            for x in 0..500 {
                g.put_pixel(x, y, Luma([0]));
            }
        }
        assert!(crop_edges(&g, &Thresholds::default()).contains(&"bottom".to_string()));
    }

    #[test]
    fn horizontal_lines_have_no_skew() {
        let mut g = white(400, 400);
        for &y0 in &[80u32, 160, 240, 320] {
            for x in 0..400 {
                for dy in 0..3 {
                    g.put_pixel(x, y0 + dy, Luma([20]));
                }
            }
        }
        assert!(skew_angle(&g, 200).abs() <= 1.0);
    }

    #[test]
    fn slanted_lines_are_detected_as_skew() {
        let mut g = white(400, 400);
        for &y0 in &[80u32, 160, 240] {
            for x in 0..400 {
                let y = y0 as i32 + (x as f32 * 0.12).round() as i32;
                for dy in 0..3 {
                    let yy = y + dy;
                    if yy >= 0 && (yy as u32) < 400 {
                        g.put_pixel(x, yy as u32, Luma([20]));
                    }
                }
            }
        }
        let a = skew_angle(&g, 200);
        assert!(a > 3.0, "expected clear positive skew, got {a}");
    }
}
