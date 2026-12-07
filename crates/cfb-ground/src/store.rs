// Copyright (c) 2026 Outthinkx by Luca De Simoni. All rights reserved.
// Proprietary software, not open source. See LICENSE.

//! Storage (SQLite). One file, WAL mode, schema version in `user_version`
//! so later releases can migrate (docs/12).
//!
//! Deduplication: a frame is identified by (box, seq, frame time, type).
//! A resend after a lost ack has the same identity and is counted, not
//! stored again.

use cfb_core::frame::{Frame, MsgType, EPOCH_2020};
use cfb_core::PositionReport;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

/// 1: frames, positions, duplicates. 2: + file_chunks, files (additive:
/// a version-1 database is upgraded in place on open).
pub const SCHEMA_VERSION: i64 = 2;
/// Unfinished files older than this are dropped by `purge` (seconds).
pub const PARTIAL_FILE_MAX_AGE_S: i64 = 30 * 86_400;

pub struct Store {
    db: Connection,
    /// Where completed files are written (`<dir>/<box>/<id>-<name>`).
    /// `None`: kept as a blob in the database.
    files_dir: Option<std::path::PathBuf>,
}

/// File-system safe form of a box id.
fn safe(s: &str) -> String {
    s.chars().map(|c| if c.is_ascii_alphanumeric() || "._-".contains(c) { c } else { '_' }).collect()
}

/// What the receiver knows about where a frame came from.
#[derive(Debug, Clone)]
pub struct Origin {
    pub box_id: String,
    pub bearer: String,
    pub rx_unix: i64,
}

pub fn describe(f: &Frame) -> String {
    match f.msg_type {
        MsgType::Position => PositionReport::decode(&f.payload)
            .map(|p| format!("{:.5},{:.5} {}ft {}kt trk {:.0} vs {} air={}", p.lat_deg, p.lon_deg, p.alt_ft, p.gs_kt, p.track_deg, p.vs_fpm, p.airborne))
            .unwrap_or_else(|| "bad position".into()),
        MsgType::FileChunk => match cfb_core::filexfer::parse(&f.payload) {
            Ok((h, d)) => format!("file {} chunk {}/{} ({} bytes)", h.name, h.index + 1, h.count, d.len()),
            Err(e) => format!("bad file chunk: {e}"),
        },
        _ => String::from_utf8_lossy(&f.payload).replace(['\t', '\n', '\r'], " "),
    }
}

impl Store {
    pub fn open(path: &str) -> rusqlite::Result<Self> {
        let db = Connection::open(path)?;
        if path != ":memory:" {
            db.pragma_update(None, "journal_mode", "WAL")?;
        }
        db.pragma_update(None, "synchronous", "NORMAL")?;
        let v: i64 = db.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if v > SCHEMA_VERSION {
            return Err(rusqlite::Error::InvalidParameterName(format!("database schema {v} is newer than this cfb-ground ({SCHEMA_VERSION})")));
        }
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS frames(
                id INTEGER PRIMARY KEY,
                box TEXT NOT NULL, bearer TEXT NOT NULL,
                rx_unix INTEGER NOT NULL, frame_unix INTEGER NOT NULL,
                seq INTEGER NOT NULL, msg_type TEXT NOT NULL, body TEXT NOT NULL,
                UNIQUE(box, seq, frame_unix, msg_type));
             CREATE TABLE IF NOT EXISTS positions(
                frame_id INTEGER PRIMARY KEY REFERENCES frames(id),
                box TEXT NOT NULL, frame_unix INTEGER NOT NULL,
                lat REAL NOT NULL, lon REAL NOT NULL, alt_ft INTEGER, gs_kt INTEGER,
                track REAL, vs_fpm INTEGER, airborne INTEGER);
             CREATE TABLE IF NOT EXISTS duplicates(box TEXT PRIMARY KEY, n INTEGER NOT NULL);
             CREATE INDEX IF NOT EXISTS idx_frames_box_time ON frames(box, frame_unix);
             CREATE INDEX IF NOT EXISTS idx_pos_box_time ON positions(box, frame_unix);
             CREATE TABLE IF NOT EXISTS file_chunks(
                box TEXT NOT NULL, file_id INTEGER NOT NULL, idx INTEGER NOT NULL,
                count INTEGER NOT NULL, name TEXT NOT NULL, sha256 BLOB NOT NULL,
                rx_unix INTEGER NOT NULL, data BLOB NOT NULL,
                UNIQUE(box, file_id, idx));
             CREATE TABLE IF NOT EXISTS files(
                box TEXT NOT NULL, file_id INTEGER NOT NULL, name TEXT NOT NULL,
                size INTEGER NOT NULL, sha256 TEXT NOT NULL, complete_unix INTEGER NOT NULL,
                path TEXT, data BLOB, status TEXT NOT NULL,
                UNIQUE(box, file_id));",
        )?;
        db.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        Ok(Self { db, files_dir: None })
    }

    /// Write completed files below `dir` instead of into the database.
    pub fn set_files_dir(&mut self, dir: &str) -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        self.files_dir = Some(dir.into());
        Ok(())
    }

    /// Store one file chunk; when the last one is in, reassemble, check the
    /// SHA-256 and keep the file (CFB-HLR-093). Duplicate chunks are
    /// ignored. Returns a description when a file completed or failed.
    fn file_chunk(&self, o: &Origin, payload: &[u8]) -> rusqlite::Result<Option<String>> {
        let Ok((h, data)) = cfb_core::filexfer::parse(payload) else { return Ok(None) };
        let done: Option<String> =
            self.db.query_row("SELECT status FROM files WHERE box=?1 AND file_id=?2", params![o.box_id, h.file_id], |r| r.get(0)).optional()?;
        if done.is_some() {
            return Ok(None); // re-sent after completion
        }
        self.db.execute(
            "INSERT OR IGNORE INTO file_chunks(box, file_id, idx, count, name, sha256, rx_unix, data) VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
            params![o.box_id, h.file_id, h.index, h.count, h.name, &h.sha256[..], o.rx_unix, data],
        )?;
        // Chunks that agree with this header (a mismatching header for the
        // same id never completes the file and ages out).
        let n: i64 = self.db.query_row(
            "SELECT COUNT(*) FROM file_chunks WHERE box=?1 AND file_id=?2 AND count=?3 AND name=?4 AND sha256=?5",
            params![o.box_id, h.file_id, h.count, h.name, &h.sha256[..]],
            |r| r.get(0),
        )?;
        if n < i64::from(h.count) {
            return Ok(None);
        }
        let mut st = self.db.prepare("SELECT data FROM file_chunks WHERE box=?1 AND file_id=?2 AND count=?3 AND name=?4 AND sha256=?5 ORDER BY idx")?;
        let parts: Vec<Vec<u8>> = st.query_map(params![o.box_id, h.file_id, h.count, h.name, &h.sha256[..]], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        let refs: Vec<&[u8]> = parts.iter().map(Vec::as_slice).collect();
        let sha_hex: String = h.sha256.iter().map(|b| format!("{b:02x}")).collect();
        let (status, path, blob, msg) = match cfb_core::filexfer::assemble(&h, &refs) {
            Ok(file) => match &self.files_dir {
                Some(dir) => {
                    let d = dir.join(safe(&o.box_id));
                    let p = d.join(format!("{:08x}-{}", h.file_id, h.name));
                    match std::fs::create_dir_all(&d).and_then(|_| std::fs::write(&p, &file)) {
                        Ok(()) => ("complete", Some(p.display().to_string()), None, format!("FILE {} complete, {} bytes", h.name, file.len())),
                        Err(e) => ("complete", None, Some(file), format!("FILE {} complete, kept in database ({e})", h.name)),
                    }
                }
                None => {
                    let len = file.len();
                    ("complete", None, Some(file), format!("FILE {} complete, {len} bytes", h.name))
                }
            },
            Err(e) => ("corrupt", None, None, format!("FILE {} discarded: {e}", h.name)),
        };
        let size: i64 = parts.iter().map(|p| p.len() as i64).sum();
        self.db.execute(
            "INSERT OR REPLACE INTO files(box, file_id, name, size, sha256, complete_unix, path, data, status) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
            params![o.box_id, h.file_id, h.name, size, sha_hex, o.rx_unix, path, blob, status],
        )?;
        self.db.execute("DELETE FROM file_chunks WHERE box=?1 AND file_id=?2", params![o.box_id, h.file_id])?;
        Ok(Some(msg))
    }

    /// Highest frame row id (0 if empty): start point for `frames_after`.
    pub fn max_frame_id(&self) -> rusqlite::Result<i64> {
        self.db.query_row("SELECT COALESCE(MAX(id), 0) FROM frames", [], |r| r.get(0))
    }

    /// Non-position frames stored after row `id`: (id, box, type, body).
    pub fn frames_after(&self, id: i64, limit: i64) -> rusqlite::Result<Vec<(i64, String, String, String)>> {
        let mut st = self.db.prepare("SELECT id, box, msg_type, body FROM frames WHERE id > ?1 AND msg_type != 'Position' ORDER BY id LIMIT ?2")?;
        let rows = st.query_map(params![id, limit], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?;
        rows.collect()
    }

    /// Completed (or discarded) files of a box, newest first.
    pub fn files(&self, box_id: &str) -> rusqlite::Result<Vec<Value>> {
        let mut st = self
            .db
            .prepare("SELECT file_id, name, size, sha256, complete_unix, status, path FROM files WHERE box=?1 ORDER BY complete_unix DESC, file_id DESC")?;
        let rows = st.query_map(params![box_id], |r| {
            Ok(json!({"id": r.get::<_, i64>(0)?, "name": r.get::<_, String>(1)?, "size": r.get::<_, i64>(2)?, "sha256": r.get::<_, String>(3)?,
                      "time": r.get::<_, i64>(4)?, "status": r.get::<_, String>(5)?, "path": r.get::<_, Option<String>>(6)?}))
        })?;
        rows.collect()
    }

    /// File content kept in the database (no files directory).
    pub fn file_data(&self, box_id: &str, file_id: i64) -> rusqlite::Result<Option<(String, Vec<u8>)>> {
        self.db
            .query_row("SELECT name, data FROM files WHERE box=?1 AND file_id=?2 AND data IS NOT NULL", params![box_id, file_id], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .optional()
    }

    /// Retention: delete frames, positions and files received before
    /// `cut_unix`, and unfinished file chunks older than
    /// `PARTIAL_FILE_MAX_AGE_S`. Returns the number of frames deleted.
    pub fn purge(&self, cut_unix: i64, now_unix: i64) -> rusqlite::Result<usize> {
        self.db.execute("DELETE FROM positions WHERE frame_id IN (SELECT id FROM frames WHERE rx_unix < ?1)", params![cut_unix])?;
        let n = self.db.execute("DELETE FROM frames WHERE rx_unix < ?1", params![cut_unix])?;
        let mut st = self.db.prepare("SELECT path FROM files WHERE complete_unix < ?1 AND path IS NOT NULL")?;
        let paths: Vec<String> = st.query_map(params![cut_unix], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        for p in paths {
            let _ = std::fs::remove_file(p);
        }
        self.db.execute("DELETE FROM files WHERE complete_unix < ?1", params![cut_unix])?;
        self.db.execute("DELETE FROM file_chunks WHERE rx_unix < ?1", params![cut_unix.max(now_unix - PARTIAL_FILE_MAX_AGE_S)])?;
        Ok(n)
    }

    /// Store a frame. Returns true if new, false if it was a duplicate.
    pub fn insert(&self, o: &Origin, f: &Frame) -> rusqlite::Result<bool> {
        let frame_unix = f.time as i64 + EPOCH_2020 as i64;
        let n = self.db.execute(
            "INSERT OR IGNORE INTO frames(box, bearer, rx_unix, frame_unix, seq, msg_type, body)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![o.box_id, o.bearer, o.rx_unix, frame_unix, f.seq, format!("{:?}", f.msg_type), describe(f)],
        )?;
        if n == 0 {
            self.db.execute("INSERT INTO duplicates(box, n) VALUES (?1, 1) ON CONFLICT(box) DO UPDATE SET n = n + 1", params![o.box_id])?;
            return Ok(false);
        }
        if f.msg_type == MsgType::FileChunk {
            if let Some(msg) = self.file_chunk(o, &f.payload)? {
                // Completion is an event in the box's log, like a health line.
                self.db.execute(
                    "INSERT OR IGNORE INTO frames(box, bearer, rx_unix, frame_unix, seq, msg_type, body) VALUES (?1, 'ground', ?2, ?3, -1, 'Health', ?4)",
                    params![o.box_id, o.rx_unix, frame_unix, msg],
                )?;
            }
        }
        if f.msg_type == MsgType::Position {
            if let Some(p) = PositionReport::decode(&f.payload) {
                self.db.execute(
                    "INSERT INTO positions(frame_id, box, frame_unix, lat, lon, alt_ft, gs_kt, track, vs_fpm, airborne)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                    params![
                        self.db.last_insert_rowid(),
                        o.box_id,
                        frame_unix,
                        p.lat_deg,
                        p.lon_deg,
                        p.alt_ft,
                        p.gs_kt,
                        p.track_deg as f64,
                        p.vs_fpm,
                        p.airborne
                    ],
                )?;
            }
        }
        Ok(true)
    }

    /// One row per box: last contact, counts, last position and last health.
    pub fn boxes(&self) -> rusqlite::Result<Vec<Value>> {
        let mut st = self.db.prepare("SELECT box, MAX(rx_unix), COUNT(*), GROUP_CONCAT(DISTINCT bearer) FROM frames GROUP BY box ORDER BY box")?;
        let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?, r.get::<_, String>(3)?)))?;
        let mut out = Vec::new();
        for row in rows {
            let (b, last_rx, n, bearers) = row?;
            let pos = self
                .db
                .query_row(
                    "SELECT lat, lon, alt_ft, gs_kt, airborne, frame_unix FROM positions WHERE box=?1 ORDER BY frame_unix DESC, frame_id DESC LIMIT 1",
                    params![b],
                    |r| {
                        Ok(json!({"lat": r.get::<_, f64>(0)?, "lon": r.get::<_, f64>(1)?, "alt_ft": r.get::<_, i64>(2)?,
                                  "gs_kt": r.get::<_, i64>(3)?, "airborne": r.get::<_, bool>(4)?, "time": r.get::<_, i64>(5)?}))
                    },
                )
                .optional()?;
            let health = self
                .db
                .query_row("SELECT body FROM frames WHERE box=?1 AND msg_type='Health' ORDER BY frame_unix DESC, id DESC LIMIT 1", params![b], |r| {
                    r.get::<_, String>(0)
                })
                .optional()?;
            let dups: i64 = self.db.query_row("SELECT n FROM duplicates WHERE box=?1", params![b], |r| r.get(0)).optional()?.unwrap_or(0);
            out.push(json!({"box": b, "last_rx": last_rx, "frames": n, "duplicates": dups, "bearers": bearers,
                            "last_position": pos, "last_health": health}));
        }
        Ok(out)
    }

    /// Positions of a box, oldest first, newest `limit`.
    pub fn track(&self, box_id: &str, limit: i64) -> rusqlite::Result<Vec<Value>> {
        let mut st = self.db.prepare(
            "SELECT lat, lon, alt_ft, gs_kt, airborne, frame_unix FROM
               (SELECT * FROM positions WHERE box=?1 ORDER BY frame_unix DESC, frame_id DESC LIMIT ?2)
             ORDER BY frame_unix, frame_id",
        )?;
        let rows = st.query_map(params![box_id, limit], |r| {
            Ok(json!({"lat": r.get::<_, f64>(0)?, "lon": r.get::<_, f64>(1)?, "alt_ft": r.get::<_, i64>(2)?,
                      "gs_kt": r.get::<_, i64>(3)?, "airborne": r.get::<_, bool>(4)?, "time": r.get::<_, i64>(5)?}))
        })?;
        rows.collect()
    }

    /// Non-position frames of a box, newest first.
    pub fn events(&self, box_id: &str, limit: i64) -> rusqlite::Result<Vec<Value>> {
        let mut st = self.db.prepare(
            "SELECT frame_unix, rx_unix, bearer, seq, msg_type, body FROM frames
             WHERE box=?1 AND msg_type != 'Position' ORDER BY frame_unix DESC, id DESC LIMIT ?2",
        )?;
        let rows = st.query_map(params![box_id, limit], |r| {
            Ok(json!({"time": r.get::<_, i64>(0)?, "rx": r.get::<_, i64>(1)?, "bearer": r.get::<_, String>(2)?,
                      "seq": r.get::<_, i64>(3)?, "type": r.get::<_, String>(4)?, "body": r.get::<_, String>(5)?}))
        })?;
        rows.collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pos_frame(seq: u16, time: u32, lat: f64) -> Frame {
        let p = PositionReport { lat_deg: lat, lon_deg: 8.3, alt_ft: 5000, gs_kt: 120, track_deg: 90.0, vs_fpm: 0, airborne: true, emergency: false };
        Frame { msg_type: MsgType::Position, seq, time, payload: p.encode().to_vec() }
    }

    fn o(b: &str) -> Origin {
        Origin { box_id: b.into(), bearer: "cellular".into(), rx_unix: 1_800_000_000 }
    }

    #[test]
    fn dedup_and_queries() {
        let s = Store::open(":memory:").unwrap();
        assert!(s.insert(&o("box-2"), &pos_frame(1, 100, 47.0)).unwrap());
        assert!(!s.insert(&o("box-2"), &pos_frame(1, 100, 47.0)).unwrap(), "resend = duplicate");
        assert!(s.insert(&o("box-2"), &pos_frame(2, 130, 47.1)).unwrap());
        assert!(s.insert(&o("box-3"), &pos_frame(1, 100, 46.0)).unwrap(), "same seq, other box");
        let h = Frame { msg_type: MsgType::Health, seq: 3, time: 140, payload: b"RF switch OFF".to_vec() };
        assert!(s.insert(&o("box-2"), &h).unwrap());

        let boxes = s.boxes().unwrap();
        assert_eq!(boxes.len(), 2);
        assert_eq!(boxes[0]["box"], "box-2");
        assert_eq!(boxes[0]["frames"], 3);
        assert_eq!(boxes[0]["duplicates"], 1);
        assert!((boxes[0]["last_position"]["lat"].as_f64().unwrap() - 47.1).abs() < 1e-6);
        assert_eq!(boxes[0]["last_health"], "RF switch OFF");

        let t = s.track("box-2", 10).unwrap();
        assert_eq!(t.len(), 2);
        assert!(t[0]["time"].as_i64() < t[1]["time"].as_i64(), "oldest first");
        assert_eq!(s.track("box-2", 1).unwrap().len(), 1);
        let e = s.events("box-2", 10).unwrap();
        assert_eq!(e.len(), 1);
        assert_eq!(e[0]["type"], "Health");
    }

    #[test]
    fn schema_version_set_and_reopen() {
        let dir = std::env::temp_dir().join(format!("cfb-store-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("t.db");
        let ps = p.to_str().unwrap();
        {
            let s = Store::open(ps).unwrap();
            s.insert(&o("box-2"), &pos_frame(1, 1, 47.0)).unwrap();
        }
        let s = Store::open(ps).unwrap();
        assert_eq!(s.track("box-2", 10).unwrap().len(), 1, "data survives reopen");
        let v: i64 = s.db.pragma_query_value(None, "user_version", |r| r.get(0)).unwrap();
        assert_eq!(v, SCHEMA_VERSION);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn chunk_frames(seq0: u16, id: u32, name: &str, data: &[u8]) -> Vec<Frame> {
        cfb_core::filexfer::split(id, name, data, 1000)
            .unwrap()
            .into_iter()
            .enumerate()
            .map(|(i, p)| Frame { msg_type: MsgType::FileChunk, seq: seq0 + i as u16, time: 500, payload: p })
            .collect()
    }

    #[test]
    fn files_reassembled_in_any_order_once_and_verified() {
        let s = Store::open(":memory:").unwrap();
        let data: Vec<u8> = (0..3500u32).map(|i| i as u8).collect();
        let mut fr = chunk_frames(10, 77, "flight-1.bin", &data);
        fr.reverse(); // any order
        for f in &fr[..3] {
            s.insert(&o("box-2"), f).unwrap();
        }
        assert!(s.files("box-2").unwrap().is_empty(), "incomplete: nothing yet");
        s.insert(&o("box-2"), &fr[3]).unwrap();
        let files = s.files("box-2").unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!((files[0]["name"].as_str(), files[0]["size"].as_i64(), files[0]["status"].as_str()), (Some("flight-1.bin"), Some(3500), Some("complete")));
        assert_eq!(s.file_data("box-2", 77).unwrap().unwrap().1, data);
        // Re-queued after a crash: new seq numbers, same file id: ignored.
        for f in chunk_frames(100, 77, "flight-1.bin", &data) {
            s.insert(&o("box-2"), &f).unwrap();
        }
        assert_eq!(s.files("box-2").unwrap().len(), 1);
        assert!(s.events("box-2", 10).unwrap().iter().any(|e| e["body"].as_str().unwrap().contains("FILE flight-1.bin complete")));
        // Corrupted chunk data with a valid header: discarded, reported.
        let mut bad = chunk_frames(200, 78, "flight-2.bin", &data);
        let last = bad[0].payload.len() - 1;
        bad[0].payload[last] ^= 0xFF;
        for f in &bad {
            s.insert(&o("box-2"), f).unwrap();
        }
        let f2 = s.files("box-2").unwrap().into_iter().find(|f| f["id"] == 78).unwrap();
        assert_eq!(f2["status"], "corrupt");
        assert!(s.file_data("box-2", 78).unwrap().is_none());
    }

    #[test]
    fn files_written_to_directory_and_retention_purges() {
        let dir = std::env::temp_dir().join(format!("cfb-files-{}", std::process::id()));
        let mut s = Store::open(":memory:").unwrap();
        s.set_files_dir(dir.to_str().unwrap()).unwrap();
        for f in chunk_frames(1, 5, "log.csv", b"a,b\n1,2\n") {
            s.insert(&o("10.66.2.7"), &f).unwrap();
        }
        let p = s.files("10.66.2.7").unwrap()[0]["path"].as_str().unwrap().to_string();
        assert!(p.ends_with("10.66.2.7/00000005-log.csv"), "{p}");
        assert_eq!(std::fs::read(&p).unwrap(), b"a,b\n1,2\n");
        s.insert(&o("box-2"), &pos_frame(1, 1, 47.0)).unwrap();
        let rx = 1_800_000_000;
        assert_eq!(s.purge(rx, rx).unwrap(), 0, "nothing older than the cut");
        let n = s.purge(rx + 1, rx + 1).unwrap();
        assert!(n >= 2, "frames deleted: {n}");
        assert!(s.track("box-2", 10).unwrap().is_empty() && s.files("10.66.2.7").unwrap().is_empty());
        assert!(!std::path::Path::new(&p).exists(), "file removed from disk");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
