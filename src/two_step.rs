//! Codes from a phone app, for signing in with more than a password.
//!
//! The app and the server share a secret, and each works out the same six digits from it and the
//! time (RFC 6238). Nothing is sent anywhere, so it works with no internet connection.

use argon2::password_hash::rand_core::{OsRng, RngCore};
use chrono::Utc;
use hmac::{Hmac, Mac};
use qrcode::QrCode;
use qrcode::render::svg;
use rusqlite::{Connection, OptionalExtension, params};
use sha1::Sha1;

use crate::auth::hash_token;
use crate::db;
use crate::error::{Result, internal};

/// How long each code lasts, in seconds. Every app uses this unless told otherwise.
pub const STEP: i64 = 30;
const LETTERS: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
const RECOVERY_CODES: usize = 10;
const RECOVERY_LENGTH: usize = 10;

/// Random letters and digits that are hard to mix up. Each is worth 5 bits.
fn random_letters(length: usize) -> String {
    let mut bytes = vec![0u8; length];
    OsRng.fill_bytes(&mut bytes);
    bytes.iter().map(|byte| LETTERS[usize::from(byte % 32)] as char).collect()
}

/// A new secret, written the way that apps expect (base 32).
pub fn new_secret() -> String {
    random_letters(32)
}

fn decode(secret: &str) -> Vec<u8> {
    let mut bytes = Vec::new();
    let (mut held, mut bits) = (0u32, 0);
    for letter in secret.bytes() {
        let Some(value) = LETTERS.iter().position(|other| *other == letter) else { continue };
        held = (held << 5 | value as u32) & 0xfff;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            bytes.push((held >> bits) as u8);
        }
    }
    bytes
}

/// The six digits for one 30-second step.
pub fn code_at(secret: &str, step: i64) -> Result<String> {
    let mut hmac = Hmac::<Sha1>::new_from_slice(&decode(secret)).map_err(internal)?;
    hmac.update(&step.to_be_bytes());
    let hash = hmac.finalize().into_bytes();
    let start = usize::from(hash[19] & 0xf);
    let number = u32::from_be_bytes([hash[start] & 0x7f, hash[start + 1], hash[start + 2], hash[start + 3]]);
    Ok(format!("{:06}", number % 1_000_000))
}

/// The address that the app reads, and a picture of it to point a phone at.
pub fn link_and_picture(secret: &str, email: &str) -> Result<(String, String)> {
    let name: String = email
        .bytes()
        .map(|byte| match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'.' | b'-' | b'_' => (byte as char).to_string(),
            _ => format!("%{byte:02X}"),
        })
        .collect();
    let link = format!("otpauth://totp/Project%20Hub:{name}?secret={secret}&issuer=Project%20Hub");
    let code = QrCode::new(&link).map_err(internal)?;
    Ok((link, code.render::<svg::Color>().min_dimensions(200, 200).build()))
}

/// Whether someone has to give a code when they sign in.
pub fn is_on(db: &Connection, user_id: i64) -> Result<bool> {
    Ok(db::exists(db, "SELECT 1 FROM two_step WHERE user_id = ? AND is_on", [user_id])?)
}

/// Checks a code from the app, and makes sure it can't be used again.
pub fn accept_code(db: &Connection, user_id: i64, given: &str) -> Result<bool> {
    let found: Option<(String, i64)> = db
        .query_row("SELECT secret, last_step FROM two_step WHERE user_id = ?", [user_id], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
        .optional()?;
    let Some((secret, last_step)) = found else { return Ok(false) };
    let given: String = given.chars().filter(|sign| !sign.is_whitespace()).collect();
    let now = Utc::now().timestamp() / STEP;
    // The phone's clock may be a little fast or slow.
    for step in now - 1..=now + 1 {
        if step > last_step && code_at(&secret, step)? == given {
            db.execute("UPDATE two_step SET last_step = ? WHERE user_id = ?", [step, user_id])?;
            return Ok(true);
        }
    }
    Ok(false)
}

/// Checks a recovery code, which then stops working.
pub fn accept_recovery_code(db: &Connection, user_id: i64, given: &str) -> Result<bool> {
    let code: String = given.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_uppercase();
    let used = db.execute(
        "DELETE FROM recovery_codes WHERE user_id = ? AND code_hash = ?",
        params![user_id, hash_token(&code)],
    )?;
    Ok(used > 0)
}

/// Makes new recovery codes, and stops any old ones from working.
pub fn new_recovery_codes(db: &Connection, user_id: i64) -> Result<Vec<String>> {
    db.execute("DELETE FROM recovery_codes WHERE user_id = ?", [user_id])?;
    let mut codes = Vec::new();
    for _ in 0..RECOVERY_CODES {
        let code = random_letters(RECOVERY_LENGTH);
        db.execute(
            "INSERT INTO recovery_codes (user_id, code_hash) VALUES (?, ?)",
            params![user_id, hash_token(&code)],
        )?;
        codes.push(format!("{}-{}", &code[..RECOVERY_LENGTH / 2], &code[RECOVERY_LENGTH / 2..]));
    }
    Ok(codes)
}

pub fn turn_off(db: &Connection, user_id: i64) -> Result<()> {
    db.execute("DELETE FROM two_step WHERE user_id = ?", [user_id])?;
    db.execute("DELETE FROM recovery_codes WHERE user_id = ?", [user_id])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The examples in RFC 6238, which give eight digits. Ours are the last six.
    #[test]
    fn codes_match_the_standard() {
        let secret = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ";
        assert_eq!(decode(secret), b"12345678901234567890");
        for (time, code) in
            [(59, "287082"), (1_111_111_109, "081804"), (1_234_567_890, "005924"), (20_000_000_000, "353130")]
        {
            assert_eq!(code_at(secret, time / STEP).unwrap(), code);
        }
    }

    #[test]
    fn the_link_is_safe_for_any_email_address() {
        let (link, picture) = link_and_picture("ABC", "a+b&secret=x@example.com").unwrap();
        assert_eq!(
            link,
            "otpauth://totp/Project%20Hub:a%2Bb%26secret%3Dx%40example.com?secret=ABC&issuer=Project%20Hub"
        );
        assert!(picture.contains("<svg"));
    }
}
