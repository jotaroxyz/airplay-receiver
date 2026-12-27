const CODE_LEN: usize = 6;
const ALPHABET: &[u8; 26] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const UNBIASED_LIMIT: u8 = 234;

/// Draws a fresh six-letter pairing code from the operating system's random source.
pub fn generate_code() -> Result<String, getrandom::Error> {
    let mut code = String::with_capacity(CODE_LEN);
    let mut bytes = [0u8; 32];
    while code.len() < CODE_LEN {
        getrandom::getrandom(&mut bytes)?;
        for byte in bytes {
            if byte < UNBIASED_LIMIT && code.len() < CODE_LEN {
                code.push(char::from(ALPHABET[usize::from(byte % 26)]));
            }
        }
    }
    Ok(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_six_uppercase_letters() {
        let mut seen = std::collections::HashSet::new();
        for _ in 0..200 {
            let code = generate_code().unwrap();
            assert_eq!(code.len(), CODE_LEN);
            assert!(code.bytes().all(|b| b.is_ascii_uppercase()));
            seen.insert(code);
        }
        assert!(seen.len() > 150, "codes should not repeat constantly");
    }
}
