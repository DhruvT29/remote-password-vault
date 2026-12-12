//! Compact binary encoding of record rows, shared by linking, sync files and backups.
//! Rows travel exactly as stored: payloads stay encrypted under the vault's own keys.

use crate::{Error, Result};

const MAGIC: &[u8] = b"RPVB1";

pub(crate) struct Row {
    pub id: String,
    pub kind: i64,
    pub rev: String,
    pub base_rev: Option<String>,
    pub deleted: bool,
    pub blob: Option<Vec<u8>>,
}

pub(crate) struct ChunkRow {
    pub file_id: String,
    pub idx: i64,
    pub blob: Vec<u8>,
}

#[derive(Default)]
pub(crate) struct Bundle {
    /// The key file, sent only when linking a new device.
    pub keyfile: Vec<u8>,
    pub rows: Vec<Row>,
    pub chunks: Vec<ChunkRow>,
}

impl Bundle {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = MAGIC.to_vec();
        put(&mut w, &self.keyfile);
        w.extend_from_slice(&(self.rows.len() as u32).to_be_bytes());
        for r in &self.rows {
            put(&mut w, r.id.as_bytes());
            w.extend_from_slice(&r.kind.to_be_bytes());
            put(&mut w, r.rev.as_bytes());
            put(&mut w, r.base_rev.as_deref().unwrap_or("").as_bytes());
            w.push(r.deleted as u8);
            put(&mut w, r.blob.as_deref().unwrap_or(&[]));
        }
        w.extend_from_slice(&(self.chunks.len() as u32).to_be_bytes());
        for c in &self.chunks {
            put(&mut w, c.file_id.as_bytes());
            w.extend_from_slice(&c.idx.to_be_bytes());
            put(&mut w, &c.blob);
        }
        w
    }

    pub fn decode(b: &[u8]) -> Result<Bundle> {
        let mut r = Reader(b);
        if r.take(MAGIC.len())? != MAGIC {
            return Err(Error::Corrupt("not a vault bundle".into()));
        }
        let keyfile = r.bytes()?.to_vec();
        let mut rows = Vec::new();
        for _ in 0..r.u32()? {
            let id = r.string()?;
            let kind = r.i64()?;
            let rev = r.string()?;
            let base = r.string()?;
            let deleted = r.take(1)?[0] != 0;
            let blob = r.bytes()?.to_vec();
            rows.push(Row { id, kind, rev, base_rev: (!base.is_empty()).then_some(base), deleted, blob: (!deleted).then_some(blob) });
        }
        let mut chunks = Vec::new();
        for _ in 0..r.u32()? {
            chunks.push(ChunkRow { file_id: r.string()?, idx: r.i64()?, blob: r.bytes()?.to_vec() });
        }
        Ok(Bundle { keyfile, rows, chunks })
    }
}

fn put(w: &mut Vec<u8>, b: &[u8]) {
    w.extend_from_slice(&(b.len() as u32).to_be_bytes());
    w.extend_from_slice(b);
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        if self.0.len() < n {
            return Err(Error::Corrupt("bundle is truncated".into()));
        }
        let (head, rest) = self.0.split_at(n);
        self.0 = rest;
        Ok(head)
    }
    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_be_bytes(self.take(4)?.try_into().expect("4 bytes")))
    }
    fn i64(&mut self) -> Result<i64> {
        Ok(i64::from_be_bytes(self.take(8)?.try_into().expect("8 bytes")))
    }
    fn bytes(&mut self) -> Result<&'a [u8]> {
        let n = self.u32()? as usize;
        self.take(n)
    }
    fn string(&mut self) -> Result<String> {
        String::from_utf8(self.bytes()?.to_vec()).map_err(|_| Error::Corrupt("bad text in bundle".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_truncation() {
        let b = Bundle {
            keyfile: b"{}".to_vec(),
            rows: vec![
                Row { id: "a".into(), kind: 1, rev: "r2".into(), base_rev: Some("r1".into()), deleted: false, blob: Some(vec![1, 2, 3]) },
                Row { id: "b".into(), kind: 2, rev: "r9".into(), base_rev: None, deleted: true, blob: None },
            ],
            chunks: vec![ChunkRow { file_id: "f".into(), idx: 3, blob: vec![9; 10] }],
        };
        let enc = b.encode();
        let d = Bundle::decode(&enc).unwrap();
        assert_eq!(d.keyfile, b"{}");
        assert_eq!((d.rows[0].base_rev.as_deref(), d.rows[0].blob.as_deref()), (Some("r1"), Some(&[1u8, 2, 3][..])));
        assert!(d.rows[1].deleted && d.rows[1].blob.is_none() && d.rows[1].base_rev.is_none());
        assert_eq!((d.chunks[0].idx, d.chunks[0].blob.len()), (3, 10));
        assert!(Bundle::decode(&enc[..enc.len() - 1]).is_err());
    }
}
