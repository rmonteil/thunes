//! Texte d'un PDF avec sa position : lignes, et dans chaque ligne des
//! « cellules » (groupes de mots séparés par un grand espace).
//!
//! La position horizontale permet de savoir si un montant est dans la
//! colonne « Débit » ou « Crédit », ce que le texte brut ne dit pas.

use pdf_extract::{MediaBox, OutputDev, OutputError, Transform};

/// Groupe de mots contigus d'une ligne.
#[derive(Debug, Clone, PartialEq)]
pub struct Cell {
    pub text: String,
    /// Bord gauche et bord droit (points PDF).
    pub x0: f64,
    pub x1: f64,
}

impl Cell {
    pub fn center(&self) -> f64 {
        (self.x0 + self.x1) / 2.0
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub page: u32,
    /// Distance depuis le haut de la page.
    pub y: f64,
    /// Taille de police dominante.
    pub size: f64,
    pub cells: Vec<Cell>,
}

impl Line {
    /// Texte de la ligne, cellules séparées par deux espaces.
    pub fn text(&self) -> String {
        self.cells.iter().map(|c| c.text.as_str()).collect::<Vec<_>>().join("  ")
    }

    pub fn x0(&self) -> f64 {
        self.cells.first().map_or(0.0, |c| c.x0)
    }
}

#[derive(Debug, Clone)]
struct Glyph {
    page: u32,
    x: f64,
    y: f64,
    w: f64,
    size: f64,
    ch: String,
}

#[derive(Default)]
struct Collector {
    page: u32,
    height: f64,
    glyphs: Vec<Glyph>,
}

impl OutputDev for Collector {
    fn begin_page(&mut self, page_num: u32, media_box: &MediaBox, _: Option<(f64, f64, f64, f64)>) -> Result<(), OutputError> {
        self.page = page_num;
        self.height = media_box.ury - media_box.lly;
        Ok(())
    }
    fn end_page(&mut self) -> Result<(), OutputError> {
        Ok(())
    }
    fn output_character(&mut self, trm: &Transform, width: f64, _spacing: f64, font_size: f64, ch: &str) -> Result<(), OutputError> {
        let scale = (trm.m11 * trm.m22 - trm.m12 * trm.m21).abs().sqrt();
        let size = (font_size * scale).max(1.0);
        self.glyphs.push(Glyph {
            page: self.page,
            x: trm.m31,
            y: self.height - trm.m32,
            w: width * size,
            size,
            // Certaines polices de relevés codent « € » comme « ¤ ».
            ch: ch.replace('¤', "€"),
        });
        Ok(())
    }
    fn begin_word(&mut self) -> Result<(), OutputError> {
        Ok(())
    }
    fn end_word(&mut self) -> Result<(), OutputError> {
        Ok(())
    }
    fn end_line(&mut self) -> Result<(), OutputError> {
        Ok(())
    }
}

/// Lit le PDF et renvoie ses lignes, dans l'ordre de lecture.
pub fn extract(bytes: &[u8]) -> Result<Vec<Line>, String> {
    let mut doc = pdf_extract::Document::load_mem(bytes).map_err(|e| e.to_string())?;
    if doc.is_encrypted() {
        // Beaucoup de relevés sont « chiffrés » avec un mot de passe vide.
        doc.decrypt("").map_err(|_| "PDF protégé par un mot de passe".to_string())?;
    }
    let mut c = Collector::default();
    pdf_extract::output_doc(&doc, &mut c).map_err(|e| e.to_string())?;
    Ok(lines_from(c.glyphs))
}

/// Morceau de texte écrit d'un seul tenant (dans l'ordre du flux PDF).
#[derive(Debug, Clone)]
struct Run {
    page: u32,
    y: f64,
    size: f64,
    x0: f64,
    x1: f64,
    text: String,
}

fn lines_from(glyphs: Vec<Glyph>) -> Vec<Line> {
    // 1. Morceaux, dans l'ordre d'écriture : on ne mélange jamais les lettres de
    //    deux textes superposés (pied de page, montant décalé…).
    let mut runs: Vec<Run> = Vec::new();
    let mut pending_space = false;
    for g in glyphs.into_iter().filter(|g| g.x.is_finite() && g.y.is_finite()) {
        if g.ch.trim().is_empty() {
            pending_space = true;
            continue;
        }
        let joins = runs.last().is_some_and(|r| {
            r.page == g.page
                && (g.y - r.y).abs() <= r.size.min(g.size) * 0.3
                && g.x >= r.x1 - r.size * 0.6
                && g.x - r.x1 <= r.size.max(g.size) * 1.2
        });
        if joins {
            let r = runs.last_mut().expect("existe");
            if pending_space || g.x - r.x1 > r.size * 0.12 {
                r.text.push(' ');
            }
            r.text.push_str(&g.ch);
            r.x1 = g.x + g.w;
        } else {
            runs.push(Run { page: g.page, y: g.y, size: g.size, x0: g.x, x1: g.x + g.w, text: g.ch.clone() });
        }
        pending_space = false;
    }
    // 2. Lignes : morceaux de même page à des ordonnées proches.
    runs.sort_by(|a, b| a.page.cmp(&b.page).then(a.y.total_cmp(&b.y)).then(a.x0.total_cmp(&b.x0)));
    let mut rows: Vec<Vec<Run>> = Vec::new();
    for r in runs {
        match rows.last_mut() {
            Some(row) if row[0].page == r.page && (r.y - row[0].y).abs() <= row[0].size.max(r.size) * 0.55 => row.push(r),
            _ => rows.push(vec![r]),
        }
    }
    // 3. Cellules : morceaux voisins fusionnés, séparés par un grand blanc.
    rows.into_iter()
        .map(|mut row| {
            row.sort_by(|a, b| a.x0.total_cmp(&b.x0));
            let size = {
                let mut sizes: Vec<f64> = row.iter().map(|r| r.size).collect();
                sizes.sort_by(f64::total_cmp);
                sizes[sizes.len() / 2]
            };
            let mut cells: Vec<Cell> = Vec::new();
            for r in &row {
                match cells.last_mut() {
                    Some(c) if r.x0 - c.x1 < size * 1.2 && r.x0 - c.x1 > -size * 0.5 => {
                        if r.x0 - c.x1 > size * 0.18 {
                            c.text.push(' ');
                        }
                        c.text.push_str(&r.text);
                        c.x1 = c.x1.max(r.x1);
                    }
                    _ => cells.push(Cell { text: r.text.clone(), x0: r.x0, x1: r.x1 }),
                }
            }
            for c in &mut cells {
                c.text = c.text.split_whitespace().collect::<Vec<_>>().join(" ");
            }
            cells.retain(|c| !c.text.is_empty());
            Line { page: row[0].page, y: row[0].y, size, cells }
        })
        .filter(|l| !l.cells.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn glyphs(page: u32, y: f64, x: f64, text: &str) -> Vec<Glyph> {
        text.chars()
            .enumerate()
            .map(|(i, ch)| Glyph { page, x: x + i as f64 * 5.0, y, w: 5.0, size: 10.0, ch: ch.to_string() })
            .collect()
    }

    #[test]
    fn groups_words_and_cells() {
        let mut g = glyphs(1, 100.0, 50.0, "01/10");
        g.extend(glyphs(1, 100.5, 100.0, "CB CARREFOUR"));
        g.extend(glyphs(1, 99.8, 400.0, "12,50"));
        g.extend(glyphs(1, 120.0, 100.0, "PARIS"));
        g.extend(glyphs(2, 10.0, 100.0, "page 2"));
        let lines = lines_from(g);
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].cells.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), ["01/10", "CB CARREFOUR", "12,50"]);
        assert_eq!(lines[0].cells[2].x1, 425.0);
        assert_eq!(lines[1].text(), "PARIS");
        assert_eq!(lines[2].page, 2);
    }
}
