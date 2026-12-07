// Copyright (c) 2026 Outthinkx by Luca De Simoni. All rights reserved.
// Proprietary software, not open source. See LICENSE.

//! User accounts for the web view: a users file, salted PBKDF2-HMAC-SHA256
//! password hashes, two roles, HTTP Basic authentication (behind TLS).
//!
//! Users file, one account per line (`#` comments allowed):
//!
//! ```text
//! name:role:iterations:salt_hex:hash_hex
//! ```
//!
//! Roles: `viewer` (fleet, map, events, file list) and `admin` (also file
//! downloads). Lines are made with `cfb-ground --add-user NAME ROLE`
//! (password from stdin), so no plain password is ever stored.

use sha2::{Digest, Sha256};

pub const ITERATIONS: u32 = 210_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Role {
    Viewer,
    Admin,
}

impl Role {
    pub fn parse(s: &str) -> Option<Role> {
        match s {
            "viewer" => Some(Role::Viewer),
            "admin" => Some(Role::Admin),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct User {
    pub name: String,
    pub role: Role,
    iterations: u32,
    salt: Vec<u8>,
    hash: [u8; 32],
}

fn hmac_sha256(key: &[u8], msg: &[u8]) -> [u8; 32] {
    let mut k = [0u8; 64];
    if key.len() > 64 {
        k[..32].copy_from_slice(&Sha256::digest(key));
    } else {
        k[..key.len()].copy_from_slice(key);
    }
    let pad = |b: u8| k.iter().map(|x| x ^ b).collect::<Vec<u8>>();
    let inner = Sha256::new().chain_update(pad(0x36)).chain_update(msg).finalize();
    Sha256::new().chain_update(pad(0x5c)).chain_update(inner).finalize().into()
}

/// PBKDF2-HMAC-SHA256, one 32-byte block (RFC 8018).
pub fn pbkdf2(password: &[u8], salt: &[u8], iterations: u32) -> [u8; 32] {
    let mut u = hmac_sha256(password, &[salt, &1u32.to_be_bytes()].concat());
    let mut t = u;
    for _ in 1..iterations {
        u = hmac_sha256(password, &u);
        t.iter_mut().zip(u.iter()).for_each(|(a, b)| *a ^= b);
    }
    t
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) || !s.is_ascii() {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect()
}

/// Constant-time comparison.
fn eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

/// A users-file line for a new account.
pub fn make_line(name: &str, role: Role, password: &str, salt: &[u8]) -> Result<String, String> {
    make_line_with(name, role, password, salt, ITERATIONS)
}

fn make_line_with(name: &str, role: Role, password: &str, salt: &[u8], iterations: u32) -> Result<String, String> {
    if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-@".contains(&b)) {
        return Err("user name: letters, digits and . _ - @ only".into());
    }
    if password.chars().count() < 12 {
        return Err("password: at least 12 characters".into());
    }
    let r = if role == Role::Admin { "admin" } else { "viewer" };
    Ok(format!("{name}:{r}:{iterations}:{}:{}", hex(salt), hex(&pbkdf2(password.as_bytes(), salt, iterations))))
}

/// Parse a users file. Bad lines are errors (a typo must not silently lock
/// someone out or in).
pub fn parse_users(text: &str) -> Result<Vec<User>, String> {
    let mut out = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let f: Vec<&str> = line.split(':').collect();
        let bad = || format!("users file line {}: expected name:role:iterations:salt:hash", n + 1);
        if f.len() != 5 {
            return Err(bad());
        }
        let role = Role::parse(f[1]).ok_or_else(bad)?;
        let iterations: u32 = f[2].parse().ok().filter(|i| *i >= 10_000).ok_or_else(bad)?;
        let salt = unhex(f[3]).filter(|s| s.len() >= 16).ok_or_else(bad)?;
        let hash: [u8; 32] = unhex(f[4]).and_then(|h| h.try_into().ok()).ok_or_else(bad)?;
        out.push(User { name: f[0].to_string(), role, iterations, salt, hash });
    }
    Ok(out)
}

/// Decode standard base64 (padding optional). None on invalid input.
pub fn base64_decode(s: &str) -> Option<Vec<u8>> {
    let val = |c: u8| match c {
        b'A'..=b'Z' => Some(c - b'A'),
        b'a'..=b'z' => Some(c - b'a' + 26),
        b'0'..=b'9' => Some(c - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    };
    let s = s.trim_end_matches('=');
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0);
    for c in s.bytes() {
        acc = (acc << 6) | u32::from(val(c)?);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    Some(out)
}

/// Check an `Authorization: Basic …` value. Returns the user on success.
pub fn check_basic<'a>(users: &'a [User], header: &str) -> Option<&'a User> {
    let raw = base64_decode(header.strip_prefix("Basic ")?.trim())?;
    let text = String::from_utf8(raw).ok()?;
    let (name, pw) = text.split_once(':')?;
    let u = users.iter().find(|u| u.name == name)?;
    eq(&pbkdf2(pw.as_bytes(), &u.salt, u.iterations), &u.hash).then_some(u)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pbkdf2_hmac_sha256_known_vectors() {
        // RFC 7914 section 11 (PBKDF2-HMAC-SHA256, first 32 bytes).
        let v = pbkdf2(b"passwd", b"salt", 1);
        assert_eq!(hex(&v), "55ac046e56e3089fec1691c22544b605f94185216dde0465e68b9d57c20dacbc");
        let v = pbkdf2(b"Password", b"NaCl", 80_000);
        assert_eq!(hex(&v), "4ddcd8f60b98be21830cee5ef22701f9641a4418d04c0414aeff08876b34ab56");
    }

    #[test]
    fn users_login_roles_and_bad_input() {
        let salt = [7u8; 16];
        // Fewer iterations than production keep the debug test fast.
        let a = make_line_with("ops@fleet", Role::Admin, "correct horse battery", &salt, 10_000).unwrap();
        let v = make_line_with("viewer1", Role::Viewer, "another long password", &salt, 10_000).unwrap();
        assert!(make_line("ops", Role::Admin, "correct horse battery", &salt).unwrap().contains(":210000:"));
        let users = parse_users(&format!("# fleet users\n{a}\n\n{v}\n")).unwrap();
        let basic = |u: &str, p: &str| {
            let raw = format!("{u}:{p}");
            const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
            let b = raw.as_bytes();
            let mut s = String::new();
            for c in b.chunks(3) {
                let n = (u32::from(c[0]) << 16) | (u32::from(*c.get(1).unwrap_or(&0)) << 8) | u32::from(*c.get(2).unwrap_or(&0));
                for i in 0..4 {
                    s.push(if i <= c.len() { T[(n >> (18 - 6 * i)) as usize & 63] as char } else { '=' });
                }
            }
            format!("Basic {s}")
        };
        assert_eq!(check_basic(&users, &basic("ops@fleet", "correct horse battery")).map(|u| u.role), Some(Role::Admin));
        assert_eq!(check_basic(&users, &basic("viewer1", "another long password")).map(|u| u.role), Some(Role::Viewer));
        assert!(check_basic(&users, &basic("viewer1", "wrong password!!")).is_none());
        assert!(check_basic(&users, &basic("nobody", "correct horse battery")).is_none());
        assert!(check_basic(&users, "Basic !!!").is_none());
        assert!(check_basic(&users, "Bearer abc").is_none());
        assert!(make_line("x", Role::Viewer, "short", &salt).is_err());
        assert!(make_line("a:b", Role::Viewer, "long enough password", &salt).is_err());
        assert!(parse_users("x:root:1:00:00").is_err());
        assert!(parse_users("x:viewer:20000:00:00").is_err(), "short salt / hash");
    }
}
