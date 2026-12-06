//! Petit moteur de mise en page PDF : pages A4, texte en Helvetica (police
//! standard des lecteurs PDF, rien à embarquer), titres, paragraphes, cartes de
//! chiffres, tableaux qui se poursuivent sur la page suivante, barre de
//! répartition et courbe. Le texte est codé en WinAnsi (français complet, €).

use chrono::NaiveDate;
use pdf_writer::{Content, Date, Finish, Name, Pdf, Rect, Ref, Str, TextStr};

use super::metrics::{HELVETICA, HELVETICA_BOLD};

pub const PAGE_W: f32 = 595.28;
pub const PAGE_H: f32 = 841.89;
pub const MARGIN: f32 = 46.0;
const TOP: f32 = PAGE_H - 50.0;
const BOTTOM: f32 = 58.0;
pub const CONTENT_W: f32 = PAGE_W - 2.0 * MARGIN;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Font {
    Regular,
    Bold,
}

impl Font {
    fn name(self) -> Name<'static> {
        match self {
            Font::Regular => Name(b"F1"),
            Font::Bold => Name(b"F2"),
        }
    }
}

/// Couleur RVB (0..1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rgb(pub f32, pub f32, pub f32);

impl Rgb {
    pub const fn hex(v: u32) -> Self {
        Rgb(
            ((v >> 16) & 0xff) as f32 / 255.0,
            ((v >> 8) & 0xff) as f32 / 255.0,
            (v & 0xff) as f32 / 255.0,
        )
    }
}

pub const INK: Rgb = Rgb::hex(0x191b1f);
pub const MUTED: Rgb = Rgb::hex(0x5d6470);
pub const LINE: Rgb = Rgb::hex(0xd9dde3);
pub const SOFT: Rgb = Rgb::hex(0xf2f4f7);
pub const ACCENT: Rgb = Rgb::hex(0x257de0);
pub const GOOD: Rgb = Rgb::hex(0x16834a);
pub const BAD: Rgb = Rgb::hex(0xc73d3e);

/// Caractère Unicode -> octet WinAnsi (`?` s'il n'existe pas dans ce codage).
pub fn win_ansi(c: char) -> u8 {
    let u = c as u32;
    match u {
        0x20..=0x7e => u as u8,
        0xa0..=0xff => u as u8,
        0x202f | 0x2009 | 0x2007 => 0xa0,
        0x20ac => 0x80,
        0x201a => 0x82,
        0x201e => 0x84,
        0x2026 => 0x85,
        0x2030 => 0x89,
        0x0160 => 0x8a,
        0x2039 => 0x8b,
        0x0152 => 0x8c,
        0x017d => 0x8e,
        0x2018 => 0x91,
        0x2019 => 0x92,
        0x201c => 0x93,
        0x201d => 0x94,
        0x2022 => 0x95,
        0x2013 | 0x2212 => 0x96,
        0x2014 => 0x97,
        0x2122 => 0x99,
        0x0161 => 0x9a,
        0x203a => 0x9b,
        0x0153 => 0x9c,
        0x017e => 0x9e,
        0x0178 => 0x9f,
        0x09 | 0x0a | 0x0d => b' ',
        _ => b'?',
    }
}

pub fn encode(s: &str) -> Vec<u8> {
    s.chars().map(win_ansi).collect()
}

/// Largeur d'un texte en points.
pub fn width(s: &str, font: Font, size: f32) -> f32 {
    let table = match font {
        Font::Regular => &HELVETICA,
        Font::Bold => &HELVETICA_BOLD,
    };
    s.chars()
        .map(|c| table[win_ansi(c) as usize] as f32)
        .sum::<f32>()
        * size
        / 1000.0
}

/// Coupe un texte en lignes d'au plus `max` points (un mot trop long est coupé).
pub fn wrap(s: &str, font: Font, size: f32, max: f32) -> Vec<String> {
    let mut lines = Vec::new();
    for para in s.split('\n') {
        let mut line = String::new();
        for word in para.split(' ').filter(|w| !w.is_empty()) {
            let candidate = if line.is_empty() {
                word.to_string()
            } else {
                format!("{line} {word}")
            };
            if width(&candidate, font, size) <= max {
                line = candidate;
                continue;
            }
            if !line.is_empty() {
                lines.push(std::mem::take(&mut line));
            }
            // Mot plus long que la ligne : coupé au caractère.
            let mut chunk = String::new();
            for ch in word.chars() {
                chunk.push(ch);
                if width(&chunk, font, size) > max && chunk.chars().count() > 1 {
                    chunk.pop();
                    lines.push(std::mem::take(&mut chunk));
                    chunk.push(ch);
                }
            }
            line = chunk;
        }
        lines.push(line);
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

/// Raccourcit un texte avec « … » pour qu'il tienne dans `max` points.
pub fn ellipsize(s: &str, font: Font, size: f32, max: f32) -> String {
    if width(s, font, size) <= max {
        return s.to_string();
    }
    let mut out: String = s.to_string();
    while !out.is_empty() && width(&format!("{out}…"), font, size) > max {
        out.pop();
    }
    format!("{}…", out.trim_end())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Right,
}

/// Colonne de tableau : largeur relative et alignement.
#[derive(Debug, Clone)]
pub struct Col {
    pub title: String,
    pub weight: f32,
    pub align: Align,
}

impl Col {
    pub fn left(title: &str, weight: f32) -> Self {
        Self {
            title: title.into(),
            weight,
            align: Align::Left,
        }
    }
    pub fn right(title: &str, weight: f32) -> Self {
        Self {
            title: title.into(),
            weight,
            align: Align::Right,
        }
    }
}

/// Ligne de tableau. Une cellule peut contenir plusieurs lignes (`\n`), la
/// seconde et les suivantes en gris (précisions).
#[derive(Debug, Clone, Default)]
pub struct Row {
    pub cells: Vec<String>,
    pub bold: bool,
    /// Ligne de total : fond gris clair.
    pub total: bool,
    /// Colonnes dont toutes les lignes ont le même style (pas de précisions en gris).
    pub plain: Vec<usize>,
}

impl Row {
    pub fn new(cells: Vec<String>) -> Self {
        Self {
            cells,
            ..Default::default()
        }
    }
    pub fn total(cells: Vec<String>) -> Self {
        Self {
            cells,
            bold: true,
            total: true,
            plain: vec![],
        }
    }
}

/// Document en cours de mise en page.
pub struct Doc {
    pages: Vec<Content>,
    cur: Content,
    y: f32,
    /// Titre de la section en cours, rappelé en haut d'une page de suite.
    section: Option<String>,
}

impl Default for Doc {
    fn default() -> Self {
        Self::new()
    }
}

impl Doc {
    pub fn new() -> Self {
        Self {
            pages: Vec::new(),
            cur: Content::new(),
            y: TOP,
            section: None,
        }
    }

    pub fn y(&self) -> f32 {
        self.y
    }

    pub fn page_count(&self) -> usize {
        self.pages.len() + 1
    }

    // ------------------------------------------------------------ primitives

    pub fn text(&mut self, x: f32, y: f32, s: &str, font: Font, size: f32, color: Rgb) {
        let bytes = encode(s);
        self.cur
            .set_fill_rgb(color.0, color.1, color.2)
            .begin_text()
            .set_font(font.name(), size)
            .next_line(x, y)
            .show(Str(&bytes))
            .end_text();
    }

    pub fn text_right(&mut self, right: f32, y: f32, s: &str, font: Font, size: f32, color: Rgb) {
        let w = width(s, font, size);
        self.text(right - w, y, s, font, size, color);
    }

    pub fn fill_rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: Rgb) {
        self.cur
            .set_fill_rgb(color.0, color.1, color.2)
            .rect(x, y, w, h)
            .fill_nonzero();
    }

    pub fn hline(&mut self, x1: f32, x2: f32, y: f32, color: Rgb, w: f32) {
        self.cur
            .set_stroke_rgb(color.0, color.1, color.2)
            .set_line_width(w)
            .move_to(x1, y)
            .line_to(x2, y)
            .stroke();
    }

    pub fn new_page(&mut self) {
        let done = std::mem::replace(&mut self.cur, Content::new());
        self.pages.push(done);
        self.y = TOP;
        if let Some(s) = self.section.clone() {
            self.text(
                MARGIN,
                self.y - 9.0,
                &format!("{s} (suite)"),
                Font::Bold,
                9.0,
                MUTED,
            );
            self.y -= 22.0;
        }
    }

    /// Passe à la page suivante s'il reste moins de `h` points.
    pub fn ensure(&mut self, h: f32) {
        if self.y - h < BOTTOM {
            self.new_page();
        }
    }

    pub fn gap(&mut self, h: f32) {
        self.y -= h;
    }

    // ------------------------------------------------------------ blocs

    /// Grand titre de section avec un filet bleu ; gardé avec au moins `keep`
    /// points de contenu sur la même page.
    pub fn section(&mut self, title: &str, keep: f32) {
        self.section = None;
        self.ensure(34.0 + keep);
        if self.y < TOP - 1.0 {
            self.y -= 10.0;
        }
        self.text(MARGIN, self.y - 14.0, title, Font::Bold, 14.0, INK);
        self.y -= 20.0;
        self.fill_rect(MARGIN, self.y, 28.0, 2.0, ACCENT);
        self.y -= 12.0;
        self.section = Some(title.to_string());
    }

    /// Sous-titre (gras), avec un total à droite si donné.
    pub fn subtitle(&mut self, title: &str, right: Option<&str>, keep: f32) {
        self.ensure(22.0 + keep);
        self.y -= 4.0;
        self.text(MARGIN, self.y - 10.5, title, Font::Bold, 10.5, INK);
        if let Some(r) = right {
            self.text_right(MARGIN + CONTENT_W, self.y - 10.5, r, Font::Bold, 10.5, INK);
        }
        self.y -= 18.0;
    }

    pub fn paragraph(&mut self, s: &str, size: f32, color: Rgb) {
        self.paragraph_at(MARGIN, CONTENT_W, s, size, color);
    }

    pub fn paragraph_at(&mut self, x: f32, w: f32, s: &str, size: f32, color: Rgb) {
        let lead = size * 1.38;
        for line in wrap(s, Font::Regular, size, w) {
            self.ensure(lead);
            self.text(x, self.y - size, &line, Font::Regular, size, color);
            self.y -= lead;
        }
    }

    /// Puce suivie d'un texte.
    pub fn bullet(&mut self, s: &str, size: f32, color: Rgb) {
        let lead = size * 1.38;
        let lines = wrap(s, Font::Regular, size, CONTENT_W - 12.0);
        self.ensure(lead * lines.len().min(2) as f32);
        for (i, line) in lines.iter().enumerate() {
            self.ensure(lead);
            if i == 0 {
                self.text(MARGIN + 2.0, self.y - size, "•", Font::Regular, size, MUTED);
            }
            self.text(
                MARGIN + 12.0,
                self.y - size,
                line,
                Font::Regular,
                size,
                color,
            );
            self.y -= lead;
        }
    }

    /// « néant » : rubrique sans contenu.
    pub fn none(&mut self, s: &str) {
        self.ensure(16.0);
        self.text(MARGIN, self.y - 9.5, s, Font::Regular, 9.5, MUTED);
        self.y -= 18.0;
    }

    /// Rangée de cartes : libellé, chiffre, précision.
    pub fn cards(&mut self, items: &[(String, String, String, Rgb)]) {
        if items.is_empty() {
            return;
        }
        let h = 58.0;
        self.ensure(h + 8.0);
        let gap = 8.0;
        let w = (CONTENT_W - gap * (items.len() as f32 - 1.0)) / items.len() as f32;
        for (i, (label, value, sub, color)) in items.iter().enumerate() {
            let x = MARGIN + i as f32 * (w + gap);
            let top = self.y;
            self.fill_rect(x, top - h, w, h, SOFT);
            self.text(
                x + 9.0,
                top - 15.0,
                &ellipsize(label, Font::Regular, 8.5, w - 18.0),
                Font::Regular,
                8.5,
                MUTED,
            );
            let mut size = 17.0;
            while width(value, Font::Bold, size) > w - 18.0 && size > 9.0 {
                size -= 0.5;
            }
            self.text(x + 9.0, top - 36.0, value, Font::Bold, size, *color);
            self.text(
                x + 9.0,
                top - 50.0,
                &ellipsize(sub, Font::Regular, 7.5, w - 18.0),
                Font::Regular,
                7.5,
                MUTED,
            );
        }
        self.y -= h + 10.0;
    }

    /// Paires libellé / valeur sur deux colonnes.
    pub fn facts(&mut self, items: &[(String, String)]) {
        let col_w = CONTENT_W / 2.0;
        let label_w = 128.0;
        for pair in items.chunks(2) {
            let mut h: f32 = 0.0;
            let wrapped: Vec<Vec<String>> = pair
                .iter()
                .map(|(_, v)| wrap(v, Font::Regular, 9.0, col_w - label_w - 10.0))
                .collect();
            for w in &wrapped {
                h = h.max(w.len() as f32 * 12.0);
            }
            self.ensure(h + 4.0);
            for (i, ((label, _), lines)) in pair.iter().zip(&wrapped).enumerate() {
                let x = MARGIN + i as f32 * col_w;
                self.text(
                    x,
                    self.y - 9.0,
                    &ellipsize(label, Font::Regular, 8.5, label_w - 6.0),
                    Font::Regular,
                    8.5,
                    MUTED,
                );
                for (j, l) in lines.iter().enumerate() {
                    self.text(
                        x + label_w,
                        self.y - 9.0 - j as f32 * 12.0,
                        l,
                        Font::Regular,
                        9.0,
                        INK,
                    );
                }
            }
            self.y -= h + 4.0;
        }
        self.y -= 4.0;
    }

    /// Tableau : en-tête répété sur chaque page, cellules sur plusieurs lignes.
    pub fn table(&mut self, cols: &[Col], rows: &[Row]) {
        let total_w: f32 = cols.iter().map(|c| c.weight).sum();
        let widths: Vec<f32> = cols
            .iter()
            .map(|c| c.weight / total_w * CONTENT_W)
            .collect();
        let pad = 4.0;
        let size = 8.5;
        let lead = 11.0;
        let header = |doc: &mut Doc| {
            doc.ensure(18.0 + lead + 6.0);
            let mut x = MARGIN;
            for (c, w) in cols.iter().zip(&widths) {
                let title = ellipsize(&c.title, Font::Bold, 7.5, w - 2.0 * pad);
                match c.align {
                    Align::Left => doc.text(x + pad, doc.y - 10.0, &title, Font::Bold, 7.5, MUTED),
                    Align::Right => {
                        doc.text_right(x + w - pad, doc.y - 10.0, &title, Font::Bold, 7.5, MUTED)
                    }
                }
                x += w;
            }
            doc.y -= 14.0;
            doc.hline(MARGIN, MARGIN + CONTENT_W, doc.y, LINE, 0.8);
        };
        header(self);
        for row in rows {
            let font = if row.bold { Font::Bold } else { Font::Regular };
            let cells: Vec<Vec<(String, bool)>> = row
                .cells
                .iter()
                .zip(&widths)
                .enumerate()
                .map(|(k, (cell, w))| {
                    let mut out = Vec::new();
                    let plain = row.plain.contains(&k);
                    for (i, part) in cell.split('\n').enumerate() {
                        let secondary = i > 0 && !plain;
                        let f = if secondary { Font::Regular } else { font };
                        let s = if secondary { 7.5 } else { size };
                        for l in wrap(part, f, s, w - 2.0 * pad) {
                            out.push((l, secondary));
                        }
                    }
                    out
                })
                .collect();
            let n = cells.iter().map(|c| c.len()).max().unwrap_or(1).max(1);
            let h = n as f32 * lead + 6.0;
            if self.y - h < BOTTOM {
                self.new_page();
                header(self);
            }
            if row.total {
                self.fill_rect(MARGIN, self.y - h, CONTENT_W, h, SOFT);
            }
            let mut x = MARGIN;
            for ((lines, w), c) in cells.iter().zip(&widths).zip(cols) {
                for (j, (l, secondary)) in lines.iter().enumerate() {
                    let (f, s, color) = if *secondary {
                        (Font::Regular, 7.5, MUTED)
                    } else {
                        (font, size, INK)
                    };
                    let ty = self.y - 3.0 - size - j as f32 * lead;
                    match c.align {
                        Align::Left => self.text(x + pad, ty, l, f, s, color),
                        Align::Right => self.text_right(x + w - pad, ty, l, f, s, color),
                    }
                }
                x += w;
            }
            self.y -= h;
            self.hline(MARGIN, MARGIN + CONTENT_W, self.y, LINE, 0.4);
        }
        self.y -= 10.0;
    }

    /// Barre empilée de répartition et sa légende (libellé, montant, part).
    pub fn split_bar(&mut self, parts: &[(String, String, f64, Rgb)]) {
        let parts: Vec<_> = parts.iter().filter(|p| p.2 > 0.0).collect();
        if parts.is_empty() {
            return;
        }
        let rows = parts.len().div_ceil(2);
        self.ensure(20.0 + rows as f32 * 14.0 + 8.0);
        let h = 12.0;
        let mut x = MARGIN;
        for p in &parts {
            let w = (p.2 as f32 * CONTENT_W).max(0.0);
            self.fill_rect(x, self.y - h, w, h, p.3);
            x += w;
        }
        self.y -= h + 10.0;
        let col_w = CONTENT_W / 2.0;
        for chunk in parts.chunks(2) {
            for (i, p) in chunk.iter().enumerate() {
                let x = MARGIN + i as f32 * col_w;
                self.fill_rect(x, self.y - 8.0, 8.0, 8.0, p.3);
                self.text(
                    x + 13.0,
                    self.y - 8.0,
                    &ellipsize(&p.0, Font::Regular, 9.0, col_w - 140.0),
                    Font::Regular,
                    9.0,
                    INK,
                );
                let pct = format!("{} %", fmt_pct1(p.2 * 100.0));
                self.text_right(
                    x + col_w - 12.0,
                    self.y - 8.0,
                    &pct,
                    Font::Regular,
                    9.0,
                    MUTED,
                );
                self.text_right(x + col_w - 58.0, self.y - 8.0, &p.1, Font::Bold, 9.0, INK);
            }
            self.y -= 14.0;
        }
        self.y -= 6.0;
    }

    /// Courbe de l'évolution, avec 4 graduations et les années en abscisse.
    pub fn line_chart(&mut self, points: &[(NaiveDate, f64)], label: impl Fn(f64) -> String) {
        if points.len() < 2 {
            return;
        }
        let h = 150.0;
        self.ensure(h + 24.0);
        let left = MARGIN + 52.0;
        let right = MARGIN + CONTENT_W;
        let top = self.y - 6.0;
        let bottom = top - h + 18.0;
        let (mut lo, mut hi) = points
            .iter()
            .fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p.1), b.max(p.1)));
        if lo > 0.0 {
            lo = 0.0;
        }
        if (hi - lo).abs() < 1.0 {
            hi = lo + 1.0;
        }
        let step = nice_step((hi - lo) / 4.0);
        let lo = (lo / step).floor() * step;
        let hi = (hi / step).ceil() * step;
        let x0 = points[0].0;
        let span = (points[points.len() - 1].0 - x0).num_days().max(1) as f32;
        let px = |d: NaiveDate| left + (d - x0).num_days() as f32 / span * (right - left);
        let py = |v: f64| bottom + ((v - lo) / (hi - lo)) as f32 * (top - bottom);
        let mut v = lo;
        while v <= hi + step / 2.0 {
            let y = py(v);
            self.hline(left, right, y, LINE, 0.4);
            self.text_right(left - 6.0, y - 3.0, &label(v), Font::Regular, 7.5, MUTED);
            v += step;
        }
        // Aire sous la courbe puis la courbe.
        let soft = Rgb(0.145 * 0.25 + 0.75, 0.49 * 0.25 + 0.75, 0.878 * 0.25 + 0.75);
        self.cur
            .set_fill_rgb(soft.0, soft.1, soft.2)
            .move_to(px(points[0].0), py(lo.max(0.0).min(hi)));
        for p in points {
            self.cur.line_to(px(p.0), py(p.1));
        }
        self.cur
            .line_to(px(points[points.len() - 1].0), py(lo.max(0.0).min(hi)))
            .close_path()
            .fill_nonzero();
        self.cur
            .set_stroke_rgb(ACCENT.0, ACCENT.1, ACCENT.2)
            .set_line_width(1.6)
            .move_to(px(points[0].0), py(points[0].1));
        for p in &points[1..] {
            self.cur.line_to(px(p.0), py(p.1));
        }
        self.cur.stroke();
        // Années (au plus 8 libellés).
        use chrono::Datelike;
        let (y0, y1) = (x0.year(), points[points.len() - 1].0.year());
        let every = ((y1 - y0 + 1) as f32 / 8.0).ceil().max(1.0) as i32;
        for year in (y0..=y1).filter(|y| (y - y0) % every == 0) {
            let d = NaiveDate::from_ymd_opt(year, 1, 1).unwrap_or(x0).max(x0);
            let x = px(d);
            if x > right - 10.0 {
                continue;
            }
            self.text(
                x,
                bottom - 12.0,
                &year.to_string(),
                Font::Regular,
                7.5,
                MUTED,
            );
        }
        self.y = top - h - 4.0;
    }

    // ------------------------------------------------------------ fin

    /// Assemble le fichier : pied de page sur chaque page (`footer`, « page n/N »).
    pub fn finish(
        mut self,
        title: &str,
        author: &str,
        footer: &str,
        created: NaiveDate,
    ) -> Vec<u8> {
        let last = std::mem::replace(&mut self.cur, Content::new());
        self.pages.push(last);
        let n = self.pages.len();
        let catalog = Ref::new(1);
        let tree = Ref::new(2);
        let regular = Ref::new(3);
        let bold = Ref::new(4);
        let info = Ref::new(5);
        let mut next = 6;
        let mut pdf = Pdf::new();
        let mut ids = Vec::new();
        for _ in 0..n {
            ids.push((Ref::new(next), Ref::new(next + 1)));
            next += 2;
        }
        pdf.catalog(catalog).pages(tree);
        pdf.pages(tree)
            .kids(ids.iter().map(|i| i.0))
            .count(n as i32);
        pdf.type1_font(regular)
            .base_font(Name(b"Helvetica"))
            .encoding_predefined(Name(b"WinAnsiEncoding"));
        pdf.type1_font(bold)
            .base_font(Name(b"Helvetica-Bold"))
            .encoding_predefined(Name(b"WinAnsiEncoding"));
        {
            use chrono::Datelike;
            let mut i = pdf.document_info(info);
            i.title(TextStr(title))
                .creator(TextStr("Thunes"))
                .producer(TextStr(concat!("Thunes ", env!("CARGO_PKG_VERSION"))));
            if !author.is_empty() {
                i.author(TextStr(author));
            }
            i.creation_date(
                Date::new(created.year() as u16)
                    .month(created.month() as u8)
                    .day(created.day() as u8),
            );
            i.finish();
        }
        for (k, mut content) in self.pages.into_iter().enumerate() {
            // Pied de page.
            let fy = 30.0;
            content
                .set_stroke_rgb(LINE.0, LINE.1, LINE.2)
                .set_line_width(0.5)
                .move_to(MARGIN, fy + 12.0)
                .line_to(MARGIN + CONTENT_W, fy + 12.0)
                .stroke();
            let foot = encode(&ellipsize(footer, Font::Regular, 7.5, CONTENT_W - 70.0));
            content
                .set_fill_rgb(MUTED.0, MUTED.1, MUTED.2)
                .begin_text()
                .set_font(Font::Regular.name(), 7.5)
                .next_line(MARGIN, fy)
                .show(Str(&foot))
                .end_text();
            let num = format!("page {} / {}", k + 1, n);
            let w = width(&num, Font::Regular, 7.5);
            let num = encode(&num);
            content
                .begin_text()
                .set_font(Font::Regular.name(), 7.5)
                .next_line(MARGIN + CONTENT_W - w, fy)
                .show(Str(&num))
                .end_text();
            let (page_id, content_id) = ids[k];
            let mut page = pdf.page(page_id);
            page.parent(tree)
                .media_box(Rect::new(0.0, 0.0, PAGE_W, PAGE_H))
                .contents(content_id);
            let mut res = page.resources();
            let mut fonts = res.fonts();
            fonts
                .pair(Font::Regular.name(), regular)
                .pair(Font::Bold.name(), bold);
            fonts.finish();
            res.finish();
            page.finish();
            let data = content.finish();
            pdf.stream(content_id, data.as_slice());
        }
        pdf.finish()
    }
}

/// Pas « rond » (1, 2, 2,5 ou 5 × 10^n) proche de `raw`.
fn nice_step(raw: f64) -> f64 {
    if raw <= 0.0 {
        return 1.0;
    }
    let mag = 10f64.powf(raw.log10().floor());
    let r = raw / mag;
    let n = if r <= 1.0 {
        1.0
    } else if r <= 2.0 {
        2.0
    } else if r <= 2.5 {
        2.5
    } else if r <= 5.0 {
        5.0
    } else {
        10.0
    };
    n * mag
}

/// « 12,3 » (une décimale, virgule).
pub fn fmt_pct1(v: f64) -> String {
    format!("{v:.1}").replace('.', ",")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_french_text_in_win_ansi() {
        assert_eq!(
            encode("Été à 12\u{202f}345\u{a0}€ – œuvre"),
            vec![
                0xc9, b't', 0xe9, b' ', 0xe0, b' ', b'1', b'2', 0xa0, b'3', b'4', b'5', 0xa0, 0x80,
                b' ', 0x96, b' ', 0x9c, b'u', b'v', b'r', b'e'
            ]
        );
        assert_eq!(encode("−1"), vec![0x96, b'1']);
        assert_eq!(encode("日"), vec![b'?']);
    }

    #[test]
    fn measures_with_adobe_metrics() {
        // Helvetica : « a » = 556, espace = 278 ; Helvetica-Bold : « a » = 556, « b » = 611.
        assert!((width("a a", Font::Regular, 10.0) - 13.9).abs() < 1e-3);
        assert!((width("ab", Font::Bold, 10.0) - 11.67).abs() < 1e-3);
        assert!((width("€", Font::Regular, 1000.0) - 556.0).abs() < 1e-3);
    }

    #[test]
    fn wraps_and_ellipsizes() {
        let lines = wrap("un deux trois quatre cinq six", Font::Regular, 10.0, 60.0);
        assert!(lines.len() > 1);
        assert!(lines.iter().all(|l| width(l, Font::Regular, 10.0) <= 60.0));
        let long = wrap("Anticonstitutionnellement", Font::Regular, 10.0, 40.0);
        assert!(long.len() > 1 && long.iter().all(|l| width(l, Font::Regular, 10.0) <= 40.0));
        let e = ellipsize("Assurance vie Linxea Spirit 2", Font::Regular, 9.0, 60.0);
        assert!(e.ends_with('…') && width(&e, Font::Regular, 9.0) <= 60.0);
    }

    #[test]
    fn nice_steps() {
        assert_eq!(nice_step(23_000.0), 25_000.0);
        assert_eq!(nice_step(160_000.0), 200_000.0);
        assert_eq!(nice_step(0.7), 1.0);
    }

    #[test]
    fn breaks_long_tables_across_pages() {
        let mut d = Doc::new();
        d.section("Actif", 40.0);
        let rows: Vec<Row> = (0..120)
            .map(|i| Row::new(vec![format!("Compte {i}"), "1 000 €".into()]))
            .collect();
        d.table(
            &[Col::left("Compte", 3.0), Col::right("Valeur", 1.0)],
            &rows,
        );
        assert!(d.page_count() >= 3);
        let bytes = d.finish(
            "Bilan",
            "",
            "pied",
            NaiveDate::from_ymd_opt(2026, 12, 6).unwrap(),
        );
        assert!(bytes.starts_with(b"%PDF-"));
        let s = String::from_utf8_lossy(&bytes);
        assert!(s.contains("/Helvetica-Bold") && s.contains("/WinAnsiEncoding"));
        assert!(
            s.contains("(Actif \\(suite\\))")
                || s.contains("(Actif (suite))")
                || s.contains("Actif \\(suite\\)")
        );
    }
}
