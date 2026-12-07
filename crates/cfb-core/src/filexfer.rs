// Copyright (c) 2026 Outthinkx by Luca De Simoni. All rights reserved.
// Proprietary software, not open source. See LICENSE.

//! File transfer over the frame protocol: a file (flight data, avionics
//! data log, QAR copy) is split into `FileChunk` frames, each acked on its
//! own by the ground (CFB-HLR-033), and reassembled there. Ground links
//! only (bulk priority).
//!
//! Chunk payload, version 1:
//!
//! ```text
//! 0      1   version (1)
//! 1      4   file id (u32 BE, unique per box and file)
//! 5      2   chunk index (u16 BE, 0-based)
//! 7      2   chunk count (u16 BE, ≥ 1)
//! 9     32   SHA-256 of the whole file
//! 41     1   name length n (1..=64)
//! 42     n   file name: [A-Za-z0-9._-], not starting with '.'
//! 42+n   …   data
//! ```
//!
//! Every chunk carries the whole header, so chunks can arrive in any order,
//! over different bearers, and a lost chunk is just resent. The receiver
//! accepts the file only when all chunks are present and the SHA-256
//! matches (CFB-HLR-093).

use sha2::{Digest, Sha256};

pub const VERSION: u8 = 1;
pub const MAX_NAME: usize = 64;
/// Data bytes per chunk used by the box. One chunk frame (data + header
/// ≤ 106 + frame header) stays below `MAX_FRAME`, so it fits one packet
/// inside a WireGuard tunnel (inner MTU 1420) without IP fragmentation,
/// which would lose the whole frame whenever one fragment is lost.
/// Largest file: 65 535 × 1200 bytes ≈ 78 MB.
pub const CHUNK_DATA: usize = 1200;
/// Largest encoded frame the box sends over IP bearers (bytes); the
/// tunnel MTU 1420 minus IPv4 + UDP headers (28) and margin.
pub const MAX_FRAME: usize = 1380;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChunkHeader {
    pub file_id: u32,
    pub index: u16,
    pub count: u16,
    pub sha256: [u8; 32],
    pub name: String,
}

/// A safe file name: no path separators, no hidden files, bounded.
pub fn valid_name(n: &str) -> bool {
    !n.is_empty() && n.len() <= MAX_NAME && !n.starts_with('.') && n.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

pub fn sha256(data: &[u8]) -> [u8; 32] {
    Sha256::digest(data).into()
}

/// Split a file into chunk payloads of at most `chunk_data` data bytes.
pub fn split(file_id: u32, name: &str, data: &[u8], chunk_data: usize) -> Result<Vec<Vec<u8>>, String> {
    if !valid_name(name) {
        return Err(format!("file name '{name}' not allowed"));
    }
    let chunk_data = chunk_data.max(1);
    let count = data.len().div_ceil(chunk_data).max(1);
    if count > u16::MAX as usize {
        return Err(format!("file too large: {count} chunks"));
    }
    let digest = sha256(data);
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let part = &data[(i * chunk_data).min(data.len())..((i + 1) * chunk_data).min(data.len())];
        let mut p = Vec::with_capacity(42 + name.len() + part.len());
        p.push(VERSION);
        p.extend_from_slice(&file_id.to_be_bytes());
        p.extend_from_slice(&(i as u16).to_be_bytes());
        p.extend_from_slice(&(count as u16).to_be_bytes());
        p.extend_from_slice(&digest);
        p.push(name.len() as u8);
        p.extend_from_slice(name.as_bytes());
        p.extend_from_slice(part);
        out.push(p);
    }
    Ok(out)
}

/// Parse a chunk payload into its header and data. Never panics.
pub fn parse(payload: &[u8]) -> Result<(ChunkHeader, &[u8]), String> {
    if payload.len() < 42 {
        return Err("file chunk shorter than its header".into());
    }
    if payload[0] != VERSION {
        return Err(format!("file chunk version {} not supported", payload[0]));
    }
    let file_id = u32::from_be_bytes([payload[1], payload[2], payload[3], payload[4]]);
    let index = u16::from_be_bytes([payload[5], payload[6]]);
    let count = u16::from_be_bytes([payload[7], payload[8]]);
    let mut sha = [0u8; 32];
    sha.copy_from_slice(&payload[9..41]);
    let n = payload[41] as usize;
    if payload.len() < 42 + n {
        return Err("file chunk name truncated".into());
    }
    let name = std::str::from_utf8(&payload[42..42 + n]).map_err(|_| "file name not ASCII".to_string())?;
    if !valid_name(name) {
        return Err("file name not allowed".into());
    }
    if count == 0 || index >= count {
        return Err(format!("chunk index {index} of {count}"));
    }
    Ok((ChunkHeader { file_id, index, count, sha256: sha, name: name.to_string() }, &payload[42 + n..]))
}

/// Join chunks (in index order) and check the SHA-256.
pub fn assemble(header: &ChunkHeader, parts: &[&[u8]]) -> Result<Vec<u8>, String> {
    if parts.len() != header.count as usize {
        return Err(format!("{} of {} chunks", parts.len(), header.count));
    }
    let data = parts.concat();
    if sha256(&data) != header.sha256 {
        return Err("SHA-256 mismatch: file discarded".into());
    }
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_split_parse_assemble_roundtrip() {
        let data: Vec<u8> = (0..100_000u32).map(|i| (i * 7) as u8).collect();
        let chunks = split(42, "flight-0001.bin", &data, 32 * 1024).unwrap();
        assert_eq!(chunks.len(), 4);
        // Box chunk size: every frame fits the tunnel MTU, longest name.
        let name = "n".repeat(MAX_NAME);
        for c in split(1, &name, &data, CHUNK_DATA).unwrap() {
            let f = crate::frame::Frame { msg_type: crate::frame::MsgType::FileChunk, seq: 1, time: u32::MAX, payload: c }.encode();
            assert!(f.len() <= MAX_FRAME, "{} bytes", f.len());
        }
        // Any order: reverse, then sort by index like the ground does.
        let mut parsed: Vec<(ChunkHeader, &[u8])> = chunks.iter().rev().map(|c| parse(c).unwrap()).collect();
        parsed.sort_by_key(|(h, _)| h.index);
        let h = &parsed[0].0;
        assert_eq!((h.file_id, h.count, h.name.as_str()), (42, 4, "flight-0001.bin"));
        let parts: Vec<&[u8]> = parsed.iter().map(|(_, d)| *d).collect();
        assert_eq!(assemble(h, &parts).unwrap(), data);
        // Empty file: one chunk with no data.
        let e = split(1, "empty.log", &[], CHUNK_DATA).unwrap();
        assert_eq!(e.len(), 1);
        let (h, d) = parse(&e[0]).unwrap();
        assert_eq!(assemble(&h, &[d]).unwrap(), Vec::<u8>::new());
    }

    #[test]
    fn file_corruption_and_bad_names_rejected() {
        let chunks = split(7, "a.bin", &[1, 2, 3, 4, 5], 2).unwrap();
        let (h, _) = parse(&chunks[0]).unwrap();
        let parts: Vec<&[u8]> = vec![&[1, 2], &[3, 9], &[5]];
        assert!(assemble(&h, &parts).unwrap_err().contains("SHA-256"));
        assert!(assemble(&h, &parts[..2]).unwrap_err().contains("2 of 3"));
        for bad in ["../etc/passwd", ".hidden", "a/b", "", &"x".repeat(65)] {
            assert!(split(1, bad, b"x", 10).is_err(), "{bad}");
        }
        let mut evil = chunks[0].clone();
        evil[42] = b'/';
        assert!(parse(&evil).is_err());
        let mut idx = chunks[0].clone();
        idx[6] = 9; // index 9 of 3
        assert!(parse(&idx).is_err());
        for n in 0..chunks[0].len() {
            let _ = parse(&chunks[0][..n]); // truncated: error, never panic
        }
    }
}
