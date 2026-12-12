//! Optical character recognition (OCR) of scanned documents, entirely on
//! the computer: Tesseract reads the image, Poppler (`pdftoppm`) turns the
//! pages of a PDF into images. Nothing goes out to the Internet.
//!
//! The result has the same shape as the text of a PDF (lines and cells with
//! their position), so that the same readers work for both.

use std::path::{Path, PathBuf};
use std::process::Command;

use super::pdf_layout::{self, Line, Word};

/// Page rendering resolution: 300 dots per inch, the recommended setting
/// for Tesseract (below that, the small digits of payslips get confused).
const DPI: f64 = 300.0;

/// Reading program (Tesseract, Poppler): found in the PATH or in the
/// usual install folders (Homebrew, Mannheim installer, winget),
/// without a console window on Windows.
fn tool(name: &str) -> Command {
    crate::system::command(crate::system::find_program(name).unwrap_or_else(|| PathBuf::from(name)))
}

/// What is missing to read a scan: the steps to install it, or
/// `None` if everything is there.
pub fn missing_tools(pdf: bool) -> Option<String> {
    let tesseract = tool("tesseract")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success());
    let poppler = !pdf || tool("pdftoppm").arg("-v").output().is_ok();
    if tesseract && poppler {
        return None;
    }
    Some(install_hint(crate::system::OS, !tesseract, !poppler))
}

/// How to install scan reading on this system, in plain words.
pub fn install_hint(os: crate::system::Os, tesseract: bool, poppler: bool) -> String {
    use crate::system::Os;
    match os {
        Os::Linux => {
            let mut p = vec![];
            if tesseract {
                p.push("tesseract-ocr tesseract-ocr-fra");
            }
            if poppler {
                p.push("poppler-utils");
            }
            format!("installe-la avec « sudo apt install {} »", p.join(" "))
        }
        Os::MacOs => {
            let mut p = vec![];
            if tesseract {
                p.push("tesseract tesseract-lang");
            }
            if poppler {
                p.push("poppler");
            }
            format!(
                "installe-la avec Homebrew (brew.sh) : « brew install {} » dans le Terminal",
                p.join(" ")
            )
        }
        Os::Windows => {
            let mut p = vec![];
            if tesseract {
                p.push("Tesseract avec l'installeur de l'université de Mannheim (github.com/UB-Mannheim/tesseract/wiki), en cochant « French » dans les langues");
            }
            if poppler {
                p.push("Poppler avec « winget install -e --id oschwartz10612.Poppler » dans le Terminal");
            }
            format!("installe {}", p.join(", puis "))
        }
        Os::Android => {
            let _ = (tesseract, poppler);
            "importe ce document depuis ton ordinateur : avec un coffre synchronisé, le résultat arrive ensuite sur ton téléphone".into()
        }
    }
}

/// How to add French to Tesseract on this system.
pub fn french_hint() -> &'static str {
    match crate::system::OS {
        crate::system::Os::Linux => "installe « tesseract-ocr-fra »",
        crate::system::Os::MacOs => "installe « tesseract-lang » (brew install tesseract-lang)",
        crate::system::Os::Windows => {
            "relance l'installeur de Tesseract et coche « French » dans les langues"
        }
        crate::system::Os::Android => "importe ce document depuis ton ordinateur",
    }
}

/// Reading language: French if installed (accents, "€"), otherwise English.
fn language() -> &'static str {
    static LANG: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();
    LANG.get_or_init(|| {
        let out = tool("tesseract").arg("--list-langs").output();
        let list = out
            .map(|o| {
                format!(
                    "{}{}",
                    String::from_utf8_lossy(&o.stdout),
                    String::from_utf8_lossy(&o.stderr)
                )
            })
            .unwrap_or_default();
        if list.lines().any(|l| l.trim() == "fra") {
            "fra"
        } else {
            "eng"
        }
    })
}

/// Is French installed for Tesseract?
pub fn french_installed() -> bool {
    language() == "fra"
}

/// Working folder deleted at the end, even on error.
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> std::io::Result<Self> {
        let mut seed = [0u8; 8];
        let _ = getrandom::fill(&mut seed);
        let dir = std::env::temp_dir().join(format!("thunes-ocr-{}", hex::encode(seed)));
        std::fs::create_dir_all(&dir)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            // Payslips and statements are personal: folder readable by the owner only.
            let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
        }
        Ok(Self(dir))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn run(cmd: &mut Command) -> Result<Vec<u8>, String> {
    let name = cmd.get_program().to_string_lossy().to_string();
    let out = cmd
        .output()
        .map_err(|e| format!("{name} introuvable ({e})"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(format!(
            "{name} a échoué : {}",
            err.lines().last().unwrap_or("erreur inconnue")
        ));
    }
    Ok(out.stdout)
}

/// Reads an image (photo or scan of a page). The photo is first turned
/// upright (device orientation) and converted to grayscale.
pub fn image(bytes: &[u8]) -> Result<Vec<Line>, String> {
    use image::ImageDecoder;
    let dir = TempDir::new().map_err(|e| e.to_string())?;
    let reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    let mut decoder = reader
        .into_decoder()
        .map_err(|e| format!("image illisible ({e})"))?;
    let orientation = decoder
        .orientation()
        .unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut img =
        image::DynamicImage::from_decoder(decoder).map_err(|e| format!("image illisible ({e})"))?;
    img.apply_orientation(orientation);
    let path = dir.0.join("page.png");
    img.to_luma8()
        .save_with_format(&path, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    page(&path, 1)
}

/// The first `pages` pages of a PDF as grayscale images, at `dpi` dots per
/// inch (to look for a barcode drawn on the page).
pub fn render_pages(bytes: &[u8], pages: u32, dpi: f64) -> Result<Vec<image::GrayImage>, String> {
    let dir = TempDir::new().map_err(|e| e.to_string())?;
    let input = dir.0.join("document.pdf");
    std::fs::write(&input, bytes).map_err(|e| e.to_string())?;
    run(tool("pdftoppm")
        .args([
            "-r",
            &dpi.to_string(),
            "-gray",
            "-png",
            "-f",
            "1",
            "-l",
            &pages.to_string(),
        ])
        .arg(&input)
        .arg(dir.0.join("page")))?;
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir.0)
        .map_err(|e| e.to_string())?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "png"))
        .collect();
    files.sort_by_key(|p| page_number(p));
    files
        .iter()
        .map(|p| {
            image::open(p)
                .map(|i| i.to_luma8())
                .map_err(|e| e.to_string())
        })
        .collect()
}

/// Reads all the pages of a scanned PDF.
pub fn pdf(bytes: &[u8]) -> Result<Vec<Line>, String> {
    let dir = TempDir::new().map_err(|e| e.to_string())?;
    let input = dir.0.join("document.pdf");
    std::fs::write(&input, bytes).map_err(|e| e.to_string())?;
    run(tool("pdftoppm")
        .args(["-r", &DPI.to_string(), "-gray", "-png"])
        .arg(&input)
        .arg(dir.0.join("page")))?;
    let mut pages: Vec<PathBuf> = std::fs::read_dir(&dir.0)
        .map_err(|e| e.to_string())?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "png"))
        .collect();
    // page-01.png, page-02.png… (the number of digits depends on the number of pages)
    pages.sort_by_key(|p| page_number(p));
    if pages.is_empty() {
        return Err("aucune page à lire".into());
    }
    // Pages are read in parallel (Tesseract only uses one core per
    // page), in batches so as not to overload the computer.
    let threads = std::thread::available_parallelism()
        .map_or(2, |n| n.get())
        .clamp(1, 8);
    let mut lines = vec![];
    for (chunk_index, chunk) in pages.chunks(threads).enumerate() {
        let results: Vec<Result<Vec<Line>, String>> = std::thread::scope(|s| {
            let handles: Vec<_> = chunk
                .iter()
                .enumerate()
                .map(|(i, p)| s.spawn(move || page(p, (chunk_index * threads + i) as u32 + 1)))
                .collect();
            handles
                .into_iter()
                .map(|h| {
                    h.join()
                        .unwrap_or_else(|_| Err("lecture interrompue".into()))
                })
                .collect()
        });
        for r in results {
            lines.extend(r?);
        }
    }
    Ok(lines)
}

/// Reads a page; if the reading is poor, checks whether the page is
/// rotated (scan upside down, photo taken sideways) and rereads the straightened page.
fn page(path: &Path, number: u32) -> Result<Vec<Line>, String> {
    let hocr = recognize(path)?;
    if confidence(&hocr) >= 70.0 {
        return Ok(lines_of(&hocr, number));
    }
    let rotate = rotation(path);
    if rotate == 0 {
        return Ok(lines_of(&hocr, number));
    }
    let img = image::open(path).map_err(|e| e.to_string())?;
    let img = match rotate {
        90 => img.rotate90(),
        180 => img.rotate180(),
        _ => img.rotate270(),
    };
    let turned = path.with_extension("droite.png");
    img.save_with_format(&turned, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    let again = recognize(&turned)?;
    Ok(lines_of(
        if confidence(&again) > confidence(&hocr) {
            &again
        } else {
            &hocr
        },
        number,
    ))
}

/// Tesseract's average confidence in the words read (0 to 100).
fn confidence(hocr: &str) -> f64 {
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re = RE.get_or_init(|| regex::Regex::new(r"x_wconf (\d+)").expect("confidence regex"));
    let values: Vec<f64> = re
        .captures_iter(hocr)
        .filter_map(|c| c[1].parse().ok())
        .collect();
    if values.len() < 20 {
        0.0
    } else {
        values.iter().sum::<f64>() / values.len() as f64
    }
}

/// Rotation (clockwise) that puts the page upright, according to Tesseract.
fn rotation(path: &Path) -> u32 {
    let out = tool("tesseract")
        .arg(path)
        .arg("stdout")
        .args(["--psm", "0"])
        .env("OMP_THREAD_LIMIT", "1")
        .output();
    let text = out
        .map(|o| {
            format!(
                "{}{}",
                String::from_utf8_lossy(&o.stdout),
                String::from_utf8_lossy(&o.stderr)
            )
        })
        .unwrap_or_default();
    let value = |key: &str| {
        text.lines()
            .find_map(|l| l.trim().strip_prefix(key))
            .and_then(|v| v.trim().parse::<f64>().ok())
    };
    match (value("Rotate:"), value("Orientation confidence:")) {
        (Some(r), Some(c)) if c >= 1.5 && [90.0, 180.0, 270.0].contains(&r) => r as u32,
        _ => 0,
    }
}

fn page_number(p: &Path) -> u32 {
    p.file_stem()
        .and_then(|s| s.to_str())
        .and_then(|s| s.rsplit('-').next())
        .and_then(|n| n.parse().ok())
        .unwrap_or(0)
}

/// Text recognized in hOCR format (words with their box and line slope).
fn recognize(image: &Path) -> Result<String, String> {
    let out = run(tool("tesseract")
        .arg(image)
        .arg("stdout")
        .args(["-l", language(), "--psm", "3"])
        // A single thread per page: the pages are already read in parallel.
        .env("OMP_THREAD_LIMIT", "1")
        .arg("hocr"))?;
    Ok(String::from_utf8_lossy(&out).into_owned())
}

/// Numeric value of an hOCR property ("bbox 1 2 3 4; baseline 0.01 -5").
fn prop<'a>(title: &'a str, key: &str) -> Option<Vec<f64>> {
    title.split(';').map(str::trim).find_map(|p| {
        let rest = p.strip_prefix(key)?.strip_prefix(' ')?;
        Some(
            rest.split_whitespace()
                .filter_map(|v| v.parse().ok())
                .collect(),
        )
    })
}

fn unescape(s: &str) -> String {
    static NUM: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let num =
        NUM.get_or_init(|| regex::Regex::new(r"&#(x?)([0-9a-fA-F]+);").expect("entity regex"));
    let s = num.replace_all(s, |c: &regex::Captures| {
        let radix = if c[1].is_empty() { 10 } else { 16 };
        u32::from_str_radix(&c[2], radix)
            .ok()
            .and_then(char::from_u32)
            .map(String::from)
            .unwrap_or_default()
    });
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// Words of an hOCR page, deskewed: a scanned page often tilts a little,
/// and across the full width of a payslip that is enough to mix up two lines.
pub(crate) fn words_of(hocr: &str) -> Vec<Word> {
    static LINE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    static WORD: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let line_re = LINE.get_or_init(|| {
        regex::Regex::new(
            r#"class=['"]ocr_(?:line|caption|header|textfloat)['"][^>]*title=['"]([^'"]*)['"]"#,
        )
        .expect("line regex")
    });
    let word_re = WORD.get_or_init(|| {
        regex::Regex::new(r#"class=['"]ocrx_word['"][^>]*title=['"]([^'"]*)['"][^>]*>(.*?)</span>"#)
            .expect("word regex")
    });
    let tag = regex::Regex::new(r"<[^>]+>").expect("tag regex");
    // Lines: position in the text, box, baseline (slope, offset) and size.
    struct OcrLine {
        at: usize,
        x0: f64,
        bottom: f64,
        slope: f64,
        offset: f64,
        size: f64,
    }
    let ocr_lines: Vec<OcrLine> = line_re
        .captures_iter(hocr)
        .filter_map(|c| {
            let b = prop(&c[1], "bbox").filter(|b| b.len() == 4)?;
            let base = prop(&c[1], "baseline").unwrap_or_default();
            let size = prop(&c[1], "x_size")
                .and_then(|v| v.first().copied())
                .unwrap_or(b[3] - b[1]);
            Some(OcrLine {
                at: c.get(0)?.start(),
                x0: b[0],
                bottom: b[3],
                slope: base
                    .first()
                    .copied()
                    .filter(|s| s.abs() < 0.1)
                    .unwrap_or(0.0),
                offset: base.get(1).copied().unwrap_or(0.0),
                size,
            })
        })
        .collect();
    // Median slope of the page.
    let mut slopes: Vec<f64> = ocr_lines.iter().map(|l| l.slope).collect();
    slopes.sort_by(f64::total_cmp);
    let slope = slopes.get(slopes.len() / 2).copied().unwrap_or(0.0);
    let scale = 72.0 / DPI;
    let mut out = vec![];
    for c in word_re.captures_iter(hocr) {
        let Some(b) = prop(&c[1], "bbox").filter(|b| b.len() == 4) else {
            continue;
        };
        let text = unescape(&tag.replace_all(&c[2], ""));
        let text = text.trim();
        if text.is_empty() {
            continue;
        }
        let at = c.get(0).map_or(0, |m| m.start());
        let line = ocr_lines.iter().rev().find(|l| l.at < at);
        // Vertical position of the baseline (not the bottom of the word: the descenders of "p"
        // or "q" push it down), brought back to an upright page.
        let (y, line_size) = match line {
            Some(l) => (
                l.bottom + l.offset + l.slope * (b[0] - l.x0) - slope * b[0],
                l.size,
            ),
            None => (b[3] - slope * b[0], b[3] - b[1]),
        };
        out.push(Word {
            x0: b[0] * scale,
            x1: b[2] * scale,
            y: y * scale,
            size: (line_size * scale * 0.75).max(4.0),
            text: text.to_string(),
        });
    }
    out
}

fn lines_of(hocr: &str, page: u32) -> Vec<Line> {
    pdf_layout::lines_from_words(page, words_of(hocr))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn install_steps_per_system() {
        use crate::system::Os;
        assert_eq!(
            install_hint(Os::Linux, true, true),
            "installe-la avec « sudo apt install tesseract-ocr tesseract-ocr-fra poppler-utils »"
        );
        assert!(
            install_hint(Os::Linux, false, true).ends_with("« sudo apt install poppler-utils »")
        );
        assert!(
            install_hint(Os::MacOs, true, false)
                .contains("brew install tesseract tesseract-lang »")
        );
        let w = install_hint(Os::Windows, true, true);
        assert!(
            w.contains("UB-Mannheim") && w.contains("oschwartz10612.Poppler"),
            "{w}"
        );
    }

    const HOCR: &str = r#"<div class='ocr_page' title='bbox 0 0 2480 3508'>
<span class='ocr_line' id='l1' title="bbox 100 1000 2400 1040; baseline 0.01 -8; x_size 40; x_descenders 8; x_ascenders 10">
<span class='ocrx_word' id='w1' title='bbox 100 1000 180 1040; x_wconf 95'>Net</span>
<span class='ocrx_word' id='w2' title='bbox 195 1001 300 1041; x_wconf 95'>pay&#233;</span>
<span class='ocrx_word' id='w3' title='bbox 2200 1021 2330 1061; x_wconf 91'><strong>2 900,26</strong></span>
</span>
<span class='ocr_line' id='l2' title="bbox 100 1100 600 1140; baseline 0.01 -8; x_size 40">
<span class='ocrx_word' id='w4' title='bbox 100 1100 300 1140; x_wconf 90'>Salaire&amp;co</span>
</span></div>"#;

    #[test]
    fn deskewed_words_and_lines() {
        let words = words_of(HOCR);
        assert_eq!(words.len(), 4);
        assert_eq!(words[1].text, "payé");
        assert_eq!(words[3].text, "Salaire&co");
        let lines = pdf_layout::lines_from_words(1, words);
        // The amount, 21 pixels lower on the right because of the slope, stays on the line.
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].cells.len(), 2);
        assert_eq!(lines[0].cells[1].text, "2 900,26");
    }
}
