use crate::state::{MSG_PAIRING_SHOW, SharedState};

const CODE_LEN: usize = 6;
const UNBIASED_LIMIT: u8 = 250;

/// Draws a fresh six-digit pairing code from the operating system's random source.
pub fn generate_code() -> Result<String, getrandom::Error> {
    let mut code = String::with_capacity(CODE_LEN);
    let mut bytes = [0u8; 32];
    while code.len() < CODE_LEN {
        getrandom::getrandom(&mut bytes)?;
        for byte in bytes {
            if byte < UNBIASED_LIMIT && code.len() < CODE_LEN {
                code.push(char::from(b'0' + byte % 10));
            }
        }
    }
    Ok(code)
}

/// Replaces the active pairing code and raises the prompt that shows it.
pub fn rotate_code(shared: &SharedState) -> Option<String> {
    match generate_code() {
        Ok(code) => {
            shared.set_code(code.clone());
            shared.post(MSG_PAIRING_SHOW, 0);
            Some(code)
        }
        Err(error) => {
            log::error!("cannot generate pairing code: {error}");
            None
        }
    }
}

/// Reuses the active pairing code and raises the prompt that shows it.
pub fn refresh_code(shared: &SharedState) -> Option<String> {
    shared.post(MSG_PAIRING_SHOW, 0);
    Some(shared.code())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_six_digits() {
        let mut seen = std::collections::HashSet::new();
        for _ in 0..200 {
            let code = generate_code().unwrap();
            assert_eq!(code.len(), CODE_LEN);
            assert!(code.bytes().all(|b| b.is_ascii_digit()));
            seen.insert(code);
        }
        assert!(seen.len() > 150, "codes should not repeat constantly");
    }

    #[test]
    fn rotation_updates_the_shared_code() {
        let shared = SharedState::new("Test".to_string(), "000000".to_string());
        let mut seen = std::collections::HashSet::new();
        for _ in 0..20 {
            let code = rotate_code(&shared).expect("code generated");
            assert_eq!(shared.code(), code);
            seen.insert(code);
        }
        assert!(seen.len() > 10, "rotation should change the code");
    }
}
