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
        self.cells
            .iter()
            .map(|c| c.text.as_str())
            .collect::<Vec<_>>()
            .join("  ")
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
    /// Mot entier (OCR) : toujours séparé du précédent par une espace.
    word: bool,
}

#[derive(Default)]
struct Collector {
    page: u32,
    height: f64,
    glyphs: Vec<Glyph>,
}

impl OutputDev for Collector {
    fn begin_page(
        &mut self,
        page_num: u32,
        media_box: &MediaBox,
        _: Option<(f64, f64, f64, f64)>,
    ) -> Result<(), OutputError> {
        self.page = page_num;
        self.height = media_box.ury - media_box.lly;
        Ok(())
    }
    fn end_page(&mut self) -> Result<(), OutputError> {
        Ok(())
    }
    fn output_character(
        &mut self,
        trm: &Transform,
        width: f64,
        _spacing: f64,
        font_size: f64,
        ch: &str,
    ) -> Result<(), OutputError> {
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
            word: false,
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
        doc.decrypt("")
            .map_err(|_| "PDF protégé par un mot de passe".to_string())?;
    }
    add_fallback_encodings(&mut doc);
    let mut c = Collector::default();
    pdf_extract::output_doc(&doc, &mut c).map_err(|e| e.to_string())?;
    Ok(lines_from(c.glyphs))
}

/// Police simple sans `/Encoding` mais avec une table de caractères (police
/// CFF embarquée ou `/ToUnicode`) : pdf-extract s'arrête net (panique) dès
/// qu'un caractère manque dans cette table, faute d'encodage de secours.
/// C'est le cas de certains relevés La Banque Postale (polices
/// « EX_CFF_… »). On leur donne WinAnsi comme secours : la table de la
/// police reste prioritaire, rien ne change pour les PDF qui passaient déjà.
fn add_fallback_encodings(doc: &mut pdf_extract::Document) {
    use pdf_extract::Object;
    let simple = |d: &pdf_extract::Dictionary| {
        matches!(d.get(b"Type"), Ok(Object::Name(n)) if n == b"Font")
            && matches!(d.get(b"Subtype"), Ok(Object::Name(n))
                if n == b"Type1" || n == b"MMType1" || n == b"TrueType")
            && d.get(b"Encoding").is_err()
    };
    let has_font_file3 = |doc: &pdf_extract::Document, d: &pdf_extract::Dictionary| {
        let desc = match d.get(b"FontDescriptor") {
            Ok(Object::Reference(id)) => doc.get_dictionary(*id).ok(),
            Ok(Object::Dictionary(desc)) => Some(desc),
            _ => None,
        };
        desc.is_some_and(|desc| desc.get(b"FontFile3").is_ok())
    };
    let ids: Vec<_> = doc
        .objects
        .iter()
        .filter_map(|(id, o)| match o {
            Object::Dictionary(d)
                if simple(d) && (d.has(b"ToUnicode") || has_font_file3(doc, d)) =>
            {
                Some(*id)
            }
            _ => None,
        })
        .collect();
    for id in ids {
        if let Ok(Object::Dictionary(d)) = doc.get_object_mut(id) {
            d.set("Encoding", Object::Name(b"WinAnsiEncoding".to_vec()));
        }
    }
}

/// Mot reconnu par l'OCR, avec son cadre (en points, comme un PDF).
#[derive(Debug, Clone)]
pub struct Word {
    pub x0: f64,
    pub x1: f64,
    /// Bas du mot, depuis le haut de la page.
    pub y: f64,
    pub size: f64,
    pub text: String,
}

/// Lignes et cellules d'une page lue par OCR : même regroupement que le texte d'un PDF.
pub fn lines_from_words(page: u32, words: Vec<Word>) -> Vec<Line> {
    let glyphs = words
        .into_iter()
        .map(|w| Glyph {
            page,
            x: w.x0,
            y: w.y,
            w: (w.x1 - w.x0).max(0.0),
            size: w.size,
            ch: w.text,
            word: true,
        })
        .collect();
    lines_from(glyphs)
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
    // Faux gras : certains logiciels écrivent chaque texte deux fois, presque
    // au même endroit, juste l'un après l'autre. On ne garde que le premier.
    let mut recent: std::collections::VecDeque<(u32, String, f64, f64)> =
        std::collections::VecDeque::with_capacity(64);
    let glyphs = glyphs.into_iter().filter(move |g| {
        if g.word || g.ch.trim().is_empty() || !g.x.is_finite() || !g.y.is_finite() {
            return true;
        }
        let near = (g.size * 0.15).min(1.2);
        let duplicate = recent.iter().any(|(p, ch, x, y)| {
            *p == g.page && *ch == g.ch && (x - g.x).abs() < near && (y - g.y).abs() < near
        });
        if recent.len() == 64 {
            recent.pop_front();
        }
        recent.push_back((g.page, g.ch.clone(), g.x, g.y));
        !duplicate
    });
    for g in glyphs.filter(|g| g.x.is_finite() && g.y.is_finite()) {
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
            if pending_space || g.x - r.x1 > r.size * 0.12 || g.word {
                r.text.push(' ');
            }
            r.text.push_str(&g.ch);
            r.x1 = g.x + g.w;
        } else {
            runs.push(Run {
                page: g.page,
                y: g.y,
                size: g.size,
                x0: g.x,
                x1: g.x + g.w,
                text: g.ch.clone(),
            });
        }
        pending_space = false;
    }
    // 2. Lignes : morceaux de même page à des ordonnées proches.
    runs.sort_by(|a, b| {
        a.page
            .cmp(&b.page)
            .then(a.y.total_cmp(&b.y))
            .then(a.x0.total_cmp(&b.x0))
    });
    let mut rows: Vec<Vec<Run>> = Vec::new();
    for r in runs {
        match rows.last_mut() {
            Some(row)
                if row[0].page == r.page
                    && (r.y - row[0].y).abs() <= row[0].size.max(r.size) * 0.55 =>
            {
                row.push(r)
            }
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
                    _ => cells.push(Cell {
                        text: r.text.clone(),
                        x0: r.x0,
                        x1: r.x1,
                    }),
                }
            }
            for c in &mut cells {
                c.text = c.text.split_whitespace().collect::<Vec<_>>().join(" ");
            }
            cells.retain(|c| !c.text.is_empty());
            Line {
                page: row[0].page,
                y: row[0].y,
                size,
                cells,
            }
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
            .map(|(i, ch)| Glyph {
                page,
                x: x + i as f64 * 5.0,
                y,
                w: 5.0,
                size: 10.0,
                ch: ch.to_string(),
                word: false,
            })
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
        assert_eq!(
            lines[0]
                .cells
                .iter()
                .map(|c| c.text.as_str())
                .collect::<Vec<_>>(),
            ["01/10", "CB CARREFOUR", "12,50"]
        );
        assert_eq!(lines[0].cells[2].x1, 425.0);
        assert_eq!(lines[1].text(), "PARIS");
        assert_eq!(lines[2].page, 2);
    }

    #[test]
    fn faux_gras_lu_une_fois() {
        // Chaque texte écrit deux fois, décalé de 0,3 point ; « ll » garde ses deux l.
        let mut g = glyphs(1, 100.0, 50.0, "NET A PAYER");
        g.extend(glyphs(1, 100.0, 50.3, "NET A PAYER"));
        g.extend(glyphs(1, 100.0, 300.0, "3235.69"));
        g.extend(glyphs(1, 100.0, 300.3, "3235.69"));
        g.extend(glyphs(1, 120.0, 50.0, "bulletin"));
        let lines = lines_from(g);
        assert_eq!(lines[0].text(), "NET A PAYER  3235.69");
        assert_eq!(lines[1].text(), "bulletin");
    }
}
