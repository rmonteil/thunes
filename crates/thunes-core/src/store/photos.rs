//! Person photos (avatars), kept inside the encrypted database like documents.
//!
//! Every photo is decoded, cropped to a centred square, scaled down to
//! [`PHOTO_SIZE`] pixels and re-encoded as JPEG before it is stored: whatever
//! the UI sends, the vault only ever holds a small, metadata-free picture
//! (no EXIF, so no GPS position or camera details).
//!
//! The table is created with `CREATE TABLE IF NOT EXISTS` when the vault is
//! opened, like `documents`: an independent table needs no numbered migration.

use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use image::imageops::FilterType;
use rusqlite::{OptionalExtension, params};
use serde::Serialize;

use super::Store;
use crate::error::{Error, Result};

/// Side of the stored square, in pixels (sharp at 2× for the largest avatar).
pub const PHOTO_SIZE: u32 = 256;
/// Largest picture accepted before processing (a phone photo is 3-8 MB).
pub const PHOTO_MAX_INPUT_BYTES: usize = 25 * 1024 * 1024;
const JPEG_QUALITY: u8 = 85;

pub(super) const SCHEMA: &str = r#"
    CREATE TABLE IF NOT EXISTS person_photos (
        person_id   INTEGER PRIMARY KEY REFERENCES persons(id) ON DELETE CASCADE,
        mime        TEXT NOT NULL DEFAULT 'image/jpeg',
        content     BLOB NOT NULL,
        updated_at  TEXT NOT NULL DEFAULT (datetime('now'))
    );
"#;

/// A person's photo, ready to show (`data:` URL: the only image source the
/// window's content security policy allows besides the app itself).
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct PersonPhoto {
    pub person_id: i64,
    pub data_url: String,
}

/// Decodes any supported picture (JPEG, PNG, WebP, TIFF), applies its EXIF
/// orientation, crops the centred square and returns a small JPEG.
pub fn normalize_photo(bytes: &[u8]) -> Result<Vec<u8>> {
    use image::ImageDecoder;
    if bytes.is_empty() {
        return Err(Error::Invalid("la photo est vide".into()));
    }
    if bytes.len() > PHOTO_MAX_INPUT_BYTES {
        return Err(Error::Invalid(format!(
            "photo trop lourde ({} Mo maximum)",
            PHOTO_MAX_INPUT_BYTES / 1024 / 1024
        )));
    }
    let unreadable =
        || Error::Invalid("image illisible : choisis une photo JPEG, PNG ou WebP".into());
    let reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|_| unreadable())?;
    let mut decoder = reader.into_decoder().map_err(|_| unreadable())?;
    let orientation = decoder
        .orientation()
        .unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut img = image::DynamicImage::from_decoder(decoder).map_err(|_| unreadable())?;
    img.apply_orientation(orientation);

    let side = img.width().min(img.height());
    if side == 0 {
        return Err(unreadable());
    }
    let x = (img.width() - side) / 2;
    let y = (img.height() - side) / 2;
    let square = img.crop_imm(x, y, side, side);
    let target = side.min(PHOTO_SIZE);
    let small = if side > target {
        square.resize_exact(target, target, FilterType::Lanczos3)
    } else {
        square
    };
    // JPEG has no transparency: flatten on white (a transparent PNG logo stays readable).
    let rgba = small.to_rgba8();
    let mut rgb = image::RgbImage::new(rgba.width(), rgba.height());
    for (dst, src) in rgb.pixels_mut().zip(rgba.pixels()) {
        let a = u16::from(src[3]);
        for c in 0..3 {
            dst[c] = ((u16::from(src[c]) * a + 255 * (255 - a)) / 255) as u8;
        }
    }
    let mut out = Vec::new();
    let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, JPEG_QUALITY);
    rgb.write_with_encoder(encoder)
        .map_err(|e| Error::Invalid(format!("photo impossible à enregistrer ({e})")))?;
    Ok(out)
}

fn data_url(mime: &str, content: &[u8]) -> String {
    format!("data:{mime};base64,{}", B64.encode(content))
}

impl Store {
    pub(super) fn ensure_photos(&self) -> Result<()> {
        self.conn.execute_batch(SCHEMA)?;
        Ok(())
    }

    /// Every person's photo (people without one are simply absent).
    pub fn person_photos(&self) -> Result<Vec<PersonPhoto>> {
        let mut stmt = self
            .conn
            .prepare("SELECT person_id, mime, content FROM person_photos ORDER BY person_id")?;
        let rows = stmt.query_map([], |r| {
            let mime: String = r.get(1)?;
            let content: Vec<u8> = r.get(2)?;
            Ok(PersonPhoto {
                person_id: r.get(0)?,
                data_url: data_url(&mime, &content),
            })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Sets (or replaces) a person's photo from any supported picture.
    pub fn set_person_photo(&self, person_id: i64, bytes: &[u8]) -> Result<PersonPhoto> {
        self.get_person(person_id)?;
        let jpeg = normalize_photo(bytes)?;
        self.conn.execute(
            "INSERT INTO person_photos (person_id, mime, content) VALUES (?1, 'image/jpeg', ?2)
             ON CONFLICT(person_id) DO UPDATE SET mime = excluded.mime, content = excluded.content,
                 updated_at = datetime('now')",
            params![person_id, jpeg],
        )?;
        Ok(PersonPhoto {
            person_id,
            data_url: data_url("image/jpeg", &jpeg),
        })
    }

    /// Removes a person's photo: the avatar goes back to initials and color.
    pub fn delete_person_photo(&self, person_id: i64) -> Result<()> {
        self.conn.execute(
            "DELETE FROM person_photos WHERE person_id = ?1",
            [person_id],
        )?;
        Ok(())
    }

    /// Whether this person has a photo (tests, checks).
    pub fn has_person_photo(&self, person_id: i64) -> Result<bool> {
        Ok(self
            .conn
            .query_row(
                "SELECT 1 FROM person_photos WHERE person_id = ?1",
                [person_id],
                |_| Ok(()),
            )
            .optional()?
            .is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::people::{NewPerson, Relation};

    fn png(w: u32, h: u32, rgba: [u8; 4]) -> Vec<u8> {
        let img = image::RgbaImage::from_pixel(w, h, image::Rgba(rgba));
        let mut out = Vec::new();
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
            .unwrap();
        out
    }

    fn decode(jpeg: &[u8]) -> image::DynamicImage {
        image::load_from_memory_with_format(jpeg, image::ImageFormat::Jpeg).unwrap()
    }

    #[test]
    fn large_landscape_is_cropped_to_a_small_square_jpeg() {
        let out = normalize_photo(&png(1200, 800, [200, 30, 30, 255])).unwrap();
        let img = decode(&out);
        assert_eq!((img.width(), img.height()), (PHOTO_SIZE, PHOTO_SIZE));
    }

    #[test]
    fn small_picture_is_not_upscaled() {
        let img = decode(&normalize_photo(&png(40, 90, [0, 0, 0, 255])).unwrap());
        assert_eq!((img.width(), img.height()), (40, 40));
    }

    #[test]
    fn transparency_is_flattened_on_white() {
        let img = decode(&normalize_photo(&png(32, 32, [0, 0, 0, 0])).unwrap()).to_rgb8();
        assert!(img.get_pixel(16, 16)[0] > 240);
    }

    #[test]
    fn junk_and_empty_files_are_refused() {
        assert!(normalize_photo(b"%PDF-1.7 not an image").is_err());
        assert!(normalize_photo(&[]).is_err());
    }

    #[test]
    fn photo_is_stored_replaced_removed_and_follows_the_person() {
        let s = Store::in_memory().unwrap();
        let p = s
            .create_person(&NewPerson {
                name: "Léa".into(),
                relation: Relation::Child,
                birth_date: None,
                color: None,
                in_household: true,
                archived: false,
                death_date: None,
                parentage: Default::default(),
                disabled: false,
                sibling_exempt: false,
                family_side: None,
                parent_id: None,
            })
            .unwrap();
        assert!(s.person_photos().unwrap().is_empty());
        let first = s
            .set_person_photo(p.id, &png(300, 300, [10, 200, 10, 255]))
            .unwrap();
        assert!(first.data_url.starts_with("data:image/jpeg;base64,"));
        let second = s
            .set_person_photo(p.id, &png(300, 300, [10, 10, 200, 255]))
            .unwrap();
        let all = s.person_photos().unwrap();
        assert_eq!(all, vec![second]);
        s.delete_person_photo(p.id).unwrap();
        assert!(!s.has_person_photo(p.id).unwrap());

        s.set_person_photo(p.id, &png(50, 50, [1, 2, 3, 255]))
            .unwrap();
        s.delete_person(p.id).unwrap();
        assert!(s.person_photos().unwrap().is_empty());
        assert!(
            s.set_person_photo(p.id, &png(50, 50, [1, 2, 3, 255]))
                .is_err()
        );
    }
}
