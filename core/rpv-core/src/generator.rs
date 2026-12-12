//! Password generator and strength score.

use crate::crypto::random;
use crate::{Error, Result};

const LOWER: &[u8] = b"abcdefghijklmnopqrstuvwxyz";
const UPPER: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const DIGITS: &[u8] = b"0123456789";
const SYMBOLS: &[u8] = b"!@#$%^&*()-_=+[]{};:,.<>/?~";

/// Random password of `len` characters (8 to 128) with at least one character from each chosen set.
pub fn generate(len: usize, symbols: bool) -> Result<String> {
    if !(8..=128).contains(&len) {
        return Err(Error::Invalid("length must be between 8 and 128".into()));
    }
    let mut sets = vec![LOWER, UPPER, DIGITS];
    if symbols {
        sets.push(SYMBOLS);
    }
    let all = sets.concat();
    let mut out: Vec<u8> = sets.iter().map(|s| s[pick(s.len())]).collect();
    while out.len() < len {
        out.push(all[pick(all.len())]);
    }
    for i in (1..out.len()).rev() {
        out.swap(i, pick(i + 1)); // Fisher-Yates, so the guaranteed characters aren't always first
    }
    Ok(String::from_utf8(out).expect("ASCII only"))
}

/// Uniform index in 0..n (n <= 256) from OS randomness; rejection sampling avoids modulo bias.
fn pick(n: usize) -> usize {
    let limit = 256 - 256 % n;
    loop {
        let b = random::<1>()[0] as usize;
        if b < limit {
            return b % n;
        }
    }
}

/// zxcvbn score: 0 (very weak) to 4 (very strong).
pub fn strength(password: &str) -> u8 {
    zxcvbn::zxcvbn(password, &[]).score() as u8
}

pub fn is_strong(password: &str) -> bool {
    strength(password) >= 3
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_requested_length_and_sets() {
        for _ in 0..200 {
            let p = generate(12, true).unwrap();
            assert_eq!(p.len(), 12);
            assert!(p.bytes().any(|c| LOWER.contains(&c)));
            assert!(p.bytes().any(|c| UPPER.contains(&c)));
            assert!(p.bytes().any(|c| DIGITS.contains(&c)));
            assert!(p.bytes().any(|c| SYMBOLS.contains(&c)));
            assert!(!generate(20, false).unwrap().bytes().any(|c| SYMBOLS.contains(&c)));
        }
        assert!(generate(7, true).is_err());
        assert!(generate(129, true).is_err());
    }

    #[test]
    fn strength_ranks_obvious_cases() {
        assert!(!is_strong("password123"));
        assert!(is_strong(&generate(20, true).unwrap()));
    }
}
