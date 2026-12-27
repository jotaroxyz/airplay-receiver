use std::fs;
use std::path::Path;

const SEED_LEN: usize = 32;

/// Reads the receiver's identity seed, or creates and stores a random one.
///
/// The seed keeps the advertised receiver identity stable between runs. A read or write
/// failure is not fatal: the receiver still runs with a valid in-memory seed.
pub fn load_or_create_seed(path: &Path) -> Result<[u8; SEED_LEN], String> {
    if let Ok(text) = fs::read_to_string(path) {
        if let Some(seed) = parse_seed(&text) {
            return Ok(seed);
        }
    }
    let mut seed = [0u8; SEED_LEN];
    getrandom::getrandom(&mut seed)
        .map_err(|error| format!("cannot generate receiver seed: {error}"))?;
    if let Err(error) = fs::write(path, format!("{}\n", hex(&seed))) {
        log::warn!("cannot save receiver seed to {}: {error}", path.display());
    }
    Ok(seed)
}

fn parse_seed(text: &str) -> Option<[u8; SEED_LEN]> {
    let text = text.trim();
    if text.len() != SEED_LEN * 2 || !text.is_ascii() {
        return None;
    }
    let mut seed = [0u8; SEED_LEN];
    for (slot, pair) in seed.iter_mut().zip(text.as_bytes().chunks_exact(2)) {
        let pair = std::str::from_utf8(pair).ok()?;
        *slot = u8::from_str_radix(pair, 16).ok()?;
    }
    Some(seed)
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;

    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seed_round_trips_through_a_file() {
        let path = std::env::temp_dir().join(format!(
            "airplay-receiver-test-{}-seed.state",
            std::process::id()
        ));
        let _ = fs::remove_file(&path);

        let first = load_or_create_seed(&path).unwrap();
        let second = load_or_create_seed(&path).unwrap();
        assert_eq!(first, second);

        fs::write(&path, "not a seed").unwrap();
        let third = load_or_create_seed(&path).unwrap();
        assert_eq!(parse_seed(&fs::read_to_string(&path).unwrap()), Some(third));
        let _ = fs::remove_file(&path);
    }
}
