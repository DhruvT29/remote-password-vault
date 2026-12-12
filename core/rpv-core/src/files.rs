//! Images and PDFs: encrypted in 1 MiB chunks, bound to their file, position and end, so swaps and cuts are caught.

use std::io::Cursor;

use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::crypto::{self, hex};
use crate::vault::{check_name, now_secs, IMAGE};
use crate::{Error, Result, Vault};

/// 10 MB. Bigger images are shrunk to fit; bigger PDFs are refused.
pub const MAX_FILE_BYTES: usize = 10 * 1024 * 1024;
const CHUNK: usize = 1024 * 1024;
const PDF: &str = "application/pdf";

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Image {
    pub name: String,
    /// Image-category id; one that no longer exists reads as uncategorised.
    pub category: Option<String>,
    /// image/jpeg, image/png, image/webp or application/pdf.
    pub mime: String,
    pub size: u64,
    /// 0 for PDFs.
    pub width: u32,
    pub height: u32,
    pub created: i64,
    pub modified: i64,
    pub trashed: Option<i64>,
    pub file_id: String,
    pub chunks: u32,
}

impl Vault {
    /// Adds an image or PDF. Returns its id.
    pub fn add_file(&self, name: &str, bytes: &[u8], category: Option<String>) -> Result<String> {
        check_name(name, "an image")?;
        let mime = sniff(bytes).ok_or_else(|| Error::Invalid("only JPEG, PNG, WebP and PDF files can be added".into()))?;
        let (data, mime) = if bytes.len() <= MAX_FILE_BYTES {
            (Zeroizing::new(bytes.to_vec()), mime)
        } else if mime == PDF {
            return Err(Error::Invalid("PDFs over 10 MB can't be added".into()));
        } else {
            (Zeroizing::new(shrink(bytes)?), "image/jpeg")
        };
        let (width, height) = if mime == PDF {
            (0, 0)
        } else {
            image::ImageReader::new(Cursor::new(&data[..]))
                .with_guessed_format()?
                .into_dimensions()
                .map_err(|e| Error::Invalid(format!("can't read this image: {e}")))?
        };

        let file_id = hex(&crypto::random::<16>());
        let key = self.subkey("rpv files v1");
        let parts: Vec<&[u8]> = data.chunks(CHUNK).collect();
        for (i, part) in parts.iter().enumerate() {
            let blob = crypto::seal(&key, part, self.chunk_aad(&file_id, i, i + 1 == parts.len()).as_bytes());
            self.db.execute("INSERT INTO chunks(file_id, idx, blob) VALUES(?1, ?2, ?3)", params![file_id, i as i64, blob])?;
        }
        let now = now_secs();
        let m = Image {
            name: name.trim().into(),
            category,
            mime: mime.into(),
            size: data.len() as u64,
            width,
            height,
            created: now,
            modified: now,
            trashed: None,
            file_id,
            chunks: parts.len() as u32,
        };
        let id = hex(&crypto::random::<16>());
        self.put(&id, IMAGE, Some(&m))?;
        Ok(id)
    }

    pub fn image(&self, id: &str) -> Result<Image> {
        self.get(id, IMAGE)
    }

    /// Every image, trashed ones included, sorted by name.
    pub fn images(&self) -> Result<Vec<(String, Image)>> {
        let mut v = self.all::<Image>(IMAGE)?;
        v.sort_by_key(|(_, m)| m.name.to_lowercase());
        Ok(v)
    }

    /// Renames an image or moves it to another image category.
    pub fn update_image(&self, id: &str, name: &str, category: Option<String>) -> Result<()> {
        check_name(name, "an image")?;
        let mut m = self.image(id)?;
        (m.name, m.category, m.modified) = (name.trim().into(), category, now_secs());
        self.put(id, IMAGE, Some(&m))
    }

    /// The decrypted file, for viewing inside the app. Every chunk is checked.
    pub fn file_bytes(&self, id: &str) -> Result<Zeroizing<Vec<u8>>> {
        let m = self.image(id)?;
        let key = self.subkey("rpv files v1");
        let mut st = self.db.prepare("SELECT idx, blob FROM chunks WHERE file_id=?1 ORDER BY idx")?;
        let rows: Vec<(i64, Vec<u8>)> = st.query_map([&m.file_id], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
        if rows.len() != m.chunks as usize || rows.iter().enumerate().any(|(i, (idx, _))| *idx != i as i64) {
            return Err(Error::Corrupt("parts of this file are missing".into()));
        }
        let mut out = Zeroizing::new(Vec::with_capacity(m.size as usize));
        for (i, (_, blob)) in rows.iter().enumerate() {
            out.extend_from_slice(&crypto::open(&key, blob, self.chunk_aad(&m.file_id, i, i + 1 == rows.len()).as_bytes())?);
        }
        Ok(out)
    }

    fn chunk_aad(&self, file_id: &str, idx: usize, last: bool) -> String {
        format!("{}|{file_id}|{idx}|{}", self.vault_id, last as u8)
    }
}

fn sniff(b: &[u8]) -> Option<&'static str> {
    if b.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if b.len() >= 12 && &b[..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        Some("image/webp")
    } else if b.starts_with(b"%PDF") {
        Some(PDF)
    } else {
        None
    }
}

/// Re-encodes as JPEG, scaling down until it fits in 10 MB.
fn shrink(bytes: &[u8]) -> Result<Vec<u8>> {
    let img = image::load_from_memory(bytes).map_err(|e| Error::Invalid(format!("can't read this image: {e}")))?;
    let mut scale = 1.0f64;
    loop {
        let w = ((img.width() as f64 * scale) as u32).max(1);
        let h = ((img.height() as f64 * scale) as u32).max(1);
        let resized = if scale < 1.0 { img.resize(w, h, FilterType::Triangle) } else { img.clone() };
        let mut out = Vec::new();
        JpegEncoder::new_with_quality(&mut out, 85)
            .encode_image(&resized.to_rgb8())
            .map_err(|e| Error::Invalid(format!("couldn't shrink this image: {e}")))?;
        if out.len() <= MAX_FILE_BYTES {
            return Ok(out);
        }
        scale *= (MAX_FILE_BYTES as f64 / out.len() as f64).sqrt() * 0.95;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{temp, FAST, PW};
    use image::{ImageFormat, Rgb, RgbImage};

    fn png(w: u32, h: u32, noisy: bool) -> Vec<u8> {
        let noise = crypto::random::<4096>();
        let img = RgbImage::from_fn(w, h, |x, y| {
            let i = ((x * 7 + y * 13) % 4093) as usize;
            if noisy { Rgb([noise[i], noise[i + 1], noise[i + 2]]) } else { Rgb([(x % 255) as u8, (y % 255) as u8, 90]) }
        });
        let mut out = Vec::new();
        img.write_to(&mut Cursor::new(&mut out), ImageFormat::Png).unwrap();
        out
    }

    #[test]
    fn add_read_back_and_tamper() {
        let t = temp();
        let v = Vault::create_with(&t.0, PW, "PC", FAST).unwrap();
        let bytes = png(1200, 900, false);
        let id = v.add_file("Passport", &bytes, None).unwrap();
        let m = v.image(&id).unwrap();
        assert_eq!((m.mime.as_str(), m.width, m.height), ("image/png", 1200, 900));
        assert_eq!(&v.file_bytes(&id).unwrap()[..], &bytes[..]);

        let mut blob: Vec<u8> = v.db.query_row("SELECT blob FROM chunks WHERE file_id=?1 AND idx=0", [&m.file_id], |r| r.get(0)).unwrap();
        blob[40] ^= 1;
        v.db.execute("UPDATE chunks SET blob=?1 WHERE file_id=?2 AND idx=0", params![blob, m.file_id]).unwrap();
        assert!(matches!(v.file_bytes(&id), Err(Error::Tampered)));

        // Dropping the last chunk is caught too.
        let id2 = v.add_file("Big", &png(800, 600, true), None).unwrap();
        let m2 = v.image(&id2).unwrap();
        assert!(m2.chunks > 1);
        v.db.execute("DELETE FROM chunks WHERE file_id=?1 AND idx=?2", params![m2.file_id, m2.chunks - 1]).unwrap();
        assert!(matches!(v.file_bytes(&id2), Err(Error::Corrupt(_))));
    }

    #[test]
    fn limits_formats_and_shrinking() {
        let t = temp();
        let v = Vault::create_with(&t.0, PW, "PC", FAST).unwrap();
        assert!(matches!(v.add_file("Notes", b"plain text", None), Err(Error::Invalid(_))));
        let mut pdf = b"%PDF-1.7\n".to_vec();
        pdf.resize(MAX_FILE_BYTES + 1, b' ');
        assert!(matches!(v.add_file("Big PDF", &pdf, None), Err(Error::Invalid(_))));
        pdf.truncate(5000);
        let id = v.add_file("Small PDF", &pdf, None).unwrap();
        assert_eq!(v.image(&id).unwrap().mime, PDF);

        let big = png(2500, 2500, true); // noise doesn't compress: well over 10 MB as PNG
        assert!(big.len() > MAX_FILE_BYTES);
        let id = v.add_file("Huge photo", &big, None).unwrap();
        let m = v.image(&id).unwrap();
        assert_eq!(m.mime, "image/jpeg");
        assert!(m.size as usize <= MAX_FILE_BYTES && m.chunks as usize == (m.size as usize).div_ceil(CHUNK));

        v.trash(&id).unwrap();
        v.purge(&id).unwrap();
        let left: i64 = v.db.query_row("SELECT count(*) FROM chunks WHERE file_id=?1", [&m.file_id], |r| r.get(0)).unwrap();
        assert_eq!(left, 0);
    }
}
