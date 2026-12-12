//! Finding the 2D-Doc DataMatrix in a document, offline.
//!
//! Three ways, from the cheapest:
//! 1. In the text of a PDF: the DGFiP draws the code with a barcode font
//!    where each letter A to P is a block of 2 × 2 modules (4 bits, read
//!    left to right then top to bottom, lowest bit first). Its lines of
//!    letters are rebuilt into the module grid, without rendering anything.
//! 2. In an image (photo, scan): the regions that look like a DataMatrix
//!    (dense, as many black as white modules, roughly square) are cut out and
//!    decoded one by one, since the decoder gets lost when the code sits
//!    among text (« 2D-DOC » written below it, for instance).
//! 3. In a PDF without such text: its first pages are rendered as images
//!    (Poppler, the program that already reads scans) and searched as in 2.

use image::GrayImage;
use rxing::{
    BinaryBitmap, DecodeHints, Luma8LuminanceSource, Reader, common::HybridBinarizer,
    datamatrix::DataMatrixReader,
};

use crate::import::pdf_layout::Line;

/// Text of the first DataMatrix that holds a 2D-Doc, in an image.
pub fn in_image(img: &GrayImage) -> Option<String> {
    // A photo from a phone is large: the code stays readable at ~2,000 px.
    let scaled;
    let img = if img.width().max(img.height()) > 2600 {
        let f = 2000.0 / img.width().max(img.height()) as f32;
        scaled = image::imageops::resize(
            img,
            (img.width() as f32 * f) as u32,
            (img.height() as f32 * f) as u32,
            image::imageops::FilterType::Triangle,
        );
        &scaled
    } else {
        img
    };
    if let Some(t) = decode(img) {
        return Some(t);
    }
    for (x, y, w, h) in candidates(img) {
        let crop = image::imageops::crop_imm(img, x, y, w, h).to_image();
        if let Some(t) = decode(&crop) {
            return Some(t);
        }
    }
    None
}

/// Decodes the DataMatrix of an image, if it holds a 2D-Doc.
fn decode(img: &GrayImage) -> Option<String> {
    let (w, h) = img.dimensions();
    if w < 20 || h < 20 {
        return None;
    }
    let src = Luma8LuminanceSource::new(img.as_raw().clone(), w, h).ok()?;
    let mut bitmap = BinaryBitmap::new(HybridBinarizer::new(src));
    let hints = DecodeHints {
        TryHarder: Some(true),
        ..Default::default()
    };
    let text = DataMatrixReader::default()
        .decode_with_hints(&mut bitmap, &hints)
        .ok()?
        .getText()
        .to_owned();
    text.contains("DC0").then_some(text)
}

/// Regions of the image that may hold a DataMatrix, the likeliest first:
/// (x, y, width, height).
fn candidates(img: &GrayImage) -> Vec<(u32, u32, u32, u32)> {
    let (w, h) = img.dimensions();
    // Blocks of a few pixels: about 250 across the long side.
    let b = (w.max(h) / 250).max(3);
    let (bw, bh) = (w / b, h / b);
    let threshold = otsu(img);
    // A block is "busy" if it mixes black and white with many transitions:
    // a DataMatrix module grid, but also dense text.
    let mut busy = vec![false; (bw * bh) as usize];
    for by in 0..bh {
        for bx in 0..bw {
            let (mut black, mut changes) = (0u32, 0u32);
            for y in by * b..(by + 1) * b {
                let mut prev = None;
                for x in bx * b..(bx + 1) * b {
                    let dark = img.get_pixel(x, y)[0] < threshold;
                    black += dark as u32;
                    if prev.is_some_and(|p| p != dark) {
                        changes += 1;
                    }
                    prev = Some(dark);
                }
            }
            let p = black as f32 / (b * b) as f32;
            busy[(by * bw + bx) as usize] = (0.2..=0.85).contains(&p) && changes >= b / 2;
        }
    }
    // Groups of busy blocks (8 neighbours, gaps of one block bridged).
    let mut seen = vec![false; busy.len()];
    let mut regions = vec![];
    for start in 0..busy.len() {
        if !busy[start] || seen[start] {
            continue;
        }
        let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
        let (mut count, mut stack) = (0u32, vec![start]);
        seen[start] = true;
        while let Some(i) = stack.pop() {
            let (x, y) = (i as u32 % bw, i as u32 / bw);
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
            count += 1;
            for dy in -2i32..=2 {
                for dx in -2i32..=2 {
                    let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                    if nx < 0 || ny < 0 || nx >= bw as i32 || ny >= bh as i32 {
                        continue;
                    }
                    let j = (ny as u32 * bw + nx as u32) as usize;
                    if busy[j] && !seen[j] {
                        seen[j] = true;
                        stack.push(j);
                    }
                }
            }
        }
        let (rw, rh) = (x1 - x0 + 1, y1 - y0 + 1);
        let fill = count as f32 / (rw * rh) as f32;
        let ratio = rw.max(rh) as f32 / rw.min(rh) as f32;
        // A code is a square (or a 1:2 rectangle) of a few dozen modules, full.
        if rw >= 4 && rh >= 4 && ratio <= 2.2 && fill >= 0.5 {
            let score = (ratio - 1.0).abs() + (1.0 - fill);
            regions.push((score, x0, y0, rw, rh));
        }
    }
    regions.sort_by(|a, b| a.0.total_cmp(&b.0));
    regions
        .into_iter()
        .take(12)
        .map(|(_, x0, y0, rw, rh)| {
            // Margin of two blocks: the quiet zone around the code.
            let m = 2 * b;
            let x = (x0 * b).saturating_sub(m);
            let y = (y0 * b).saturating_sub(m);
            let cw = (rw * b + 2 * m).min(w - x);
            let ch = (rh * b + 2 * m).min(h - y);
            (x, y, cw, ch)
        })
        .collect()
}

/// Black/white threshold of an image (Otsu's method).
fn otsu(img: &GrayImage) -> u8 {
    let mut hist = [0u64; 256];
    for p in img.pixels() {
        hist[p[0] as usize] += 1;
    }
    let total: u64 = hist.iter().sum();
    let sum: f64 = hist
        .iter()
        .enumerate()
        .map(|(i, &n)| i as f64 * n as f64)
        .sum();
    let (mut sum_b, mut w_b, mut best, mut threshold) = (0.0, 0u64, 0.0, 128u8);
    for (t, &n) in hist.iter().enumerate() {
        w_b += n;
        if w_b == 0 {
            continue;
        }
        let w_f = total - w_b;
        if w_f == 0 {
            break;
        }
        sum_b += t as f64 * n as f64;
        let (m_b, m_f) = (sum_b / w_b as f64, (sum - sum_b) / w_f as f64);
        let between = w_b as f64 * w_f as f64 * (m_b - m_f).powi(2);
        if between > best {
            best = between;
            threshold = t as u8;
        }
    }
    threshold.max(1)
}

/// Code drawn with the DataMatrix font, in the text lines of a PDF.
pub fn in_text(lines: &[Line]) -> Option<String> {
    // Groups of lines whose cells are runs of A-P of the same length.
    let is_row =
        |t: &str| t.len() >= 6 && t.len() % 2 == 0 && t.bytes().all(|c| (b'A'..=b'P').contains(&c));
    let mut runs: Vec<Vec<&str>> = vec![];
    let mut current: Vec<&str> = vec![];
    let mut last_page = 0;
    for line in lines {
        let cells: Vec<&str> = line
            .cells
            .iter()
            .flat_map(|c| c.text.split_whitespace())
            .filter(|t| is_row(t))
            .collect();
        let same = current
            .first()
            .is_none_or(|f| cells.iter().all(|t| t.len() == f.len()));
        if cells.is_empty() || line.page != last_page || !same {
            if current.len() >= 4 {
                runs.push(std::mem::take(&mut current));
            }
            current.clear();
        }
        current.extend(cells);
        last_page = line.page;
    }
    if current.len() >= 4 {
        runs.push(current);
    }
    runs.into_iter().find_map(|rows| font_grid(&rows))
}

/// Rebuilds the modules from the font letters and decodes them.
fn font_grid(rows: &[&str]) -> Option<String> {
    let width = rows[0].len() * 2;
    let height = rows.len() * 2;
    // Four pixels per module, quiet zone of four modules.
    let (s, q) = (4u32, 4u32);
    let mut img = GrayImage::from_pixel(
        (width as u32 + 2 * q) * s,
        (height as u32 + 2 * q) * s,
        image::Luma([255]),
    );
    for (r, row) in rows.iter().enumerate() {
        for (c, ch) in row.bytes().enumerate() {
            let v = ch - b'A';
            for bit in 0..4 {
                if v >> bit & 1 == 0 {
                    continue;
                }
                let (mx, my) = (c as u32 * 2 + bit as u32 % 2, r as u32 * 2 + bit as u32 / 2);
                for dy in 0..s {
                    for dx in 0..s {
                        img.put_pixel((mx + q) * s + dx, (my + q) * s + dy, image::Luma([0]));
                    }
                }
            }
        }
    }
    decode(&img)
}

/// Code of a PDF: in its text first, otherwise in its first pages rendered
/// as images (needs Poppler).
pub fn in_pdf(bytes: &[u8], lines: &[Line]) -> Option<String> {
    in_text(lines).or_else(|| {
        crate::import::ocr::render_pages(bytes, 1, 300.0)
            .ok()?
            .iter()
            .find_map(in_image)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import::pdf_layout::Cell;

    /// Draws a code as the DGFiP font would: one letter per 2 × 2 block.
    fn font_rows(grid: &[Vec<bool>]) -> Vec<String> {
        grid.chunks(2)
            .map(|pair| {
                (0..grid[0].len() / 2)
                    .map(|c| {
                        let mut v = 0u8;
                        for bit in 0..4 {
                            let row = &pair[bit / 2];
                            if row[c * 2 + bit % 2] {
                                v |= 1 << bit;
                            }
                        }
                        (b'A' + v) as char
                    })
                    .collect()
            })
            .collect()
    }

    fn encode(text: &str) -> Vec<Vec<bool>> {
        use rxing::Writer;
        let m = rxing::datamatrix::DataMatrixWriter
            .encode(text, &rxing::BarcodeFormat::DATA_MATRIX, 0, 0)
            .unwrap();
        // The writer adds no quiet zone: one pixel per module.
        (0..m.getHeight())
            .map(|y| (0..m.getWidth()).map(|x| m.get(x, y)).collect())
            .collect()
    }

    const SAMPLE: &str = "DC04FR000001FFFF1FB60401FR432,75\u{1d}44227801234567845202146RETI PATRICK\u{1d}4A310720224163198\u{1d}47300112345678948RETI SOPHIE\u{1d}490701987765432\u{1f}QHA4A6QOV6AZJEBTIUNR7QOBXINNTMZTD5COQH6VN24NCZTXA7MYXB6SNSNTWAQRYK3ZFP4ZWBGLTJ6SDSPMURF7YFILKQFIAJY7NTI";

    #[test]
    fn reads_the_code_drawn_with_the_barcode_font() {
        let grid = encode(SAMPLE);
        assert_eq!(grid.len() % 2, 0);
        let rows = font_rows(&grid);
        // Two font lines per text line, as the PDF text extraction groups them.
        let mut lines = vec![Line {
            page: 1,
            y: 10.0,
            size: 4.0,
            cells: vec![Cell {
                text: "2D-DOC".into(),
                x0: 0.0,
                x1: 20.0,
            }],
        }];
        for (i, pair) in rows.chunks(2).enumerate() {
            lines.push(Line {
                page: 1,
                y: 20.0 + i as f64 * 5.0,
                size: 4.0,
                cells: pair
                    .iter()
                    .enumerate()
                    .map(|(k, t)| Cell {
                        text: t.clone(),
                        x0: k as f64 * 60.0,
                        x1: k as f64 * 60.0 + 50.0,
                    })
                    .collect(),
            });
        }
        lines.push(Line {
            page: 1,
            y: 200.0,
            size: 9.0,
            cells: vec![Cell {
                text: "CENTRE DES FINANCES PUBLIQUES".into(),
                x0: 0.0,
                x1: 90.0,
            }],
        });
        assert_eq!(in_text(&lines).as_deref(), Some(SAMPLE));
    }

    #[test]
    fn finds_the_code_among_text_in_an_image() {
        let grid = encode(SAMPLE);
        let n = grid.len() as u32;
        let s = 5;
        // A white page with the code, the « 2D-DOC » label right under it
        // and a block of fake text lines next to it.
        let mut img = GrayImage::from_pixel(1200, 900, image::Luma([255]));
        let (ox, oy) = (300u32, 200u32);
        for (y, row) in grid.iter().enumerate() {
            for (x, &on) in row.iter().enumerate() {
                if on {
                    for dy in 0..s {
                        for dx in 0..s {
                            img.put_pixel(
                                ox + x as u32 * s + dx,
                                oy + y as u32 * s + dy,
                                image::Luma([0]),
                            );
                        }
                    }
                }
            }
        }
        for y in oy + n * s + 6..oy + n * s + 22 {
            for x in (ox + 40..ox + 200).step_by(3) {
                img.put_pixel(x, y, image::Luma([0]));
            }
        }
        for line in 0..12 {
            let y0 = 150 + line * 22;
            for y in y0..y0 + 10 {
                for x in (700..1100).filter(|x| x % 7 < 4) {
                    img.put_pixel(x, y, image::Luma([0]));
                }
            }
        }
        assert_eq!(in_image(&img).as_deref(), Some(SAMPLE));
    }
}
