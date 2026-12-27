use std::fs::File;
use std::io::Read;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

use crate::state::{MSG_PAIRING_SHOW, SharedState};

const CODE_LEN: usize = 6;
const UNBIASED_LIMIT: u8 = 250;
const POLL_INTERVAL: Duration = Duration::from_millis(100);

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

/// Watches the receiver's request trace and raises the pairing prompt when a client connects.
pub fn spawn_prompt_watcher(
    path: PathBuf,
    shared: Arc<SharedState>,
    stop: Arc<AtomicBool>,
) -> std::io::Result<JoinHandle<()>> {
    std::thread::Builder::new()
        .name("airplay-pair-prompt".to_string())
        .spawn(move || watch_trace(path, shared, stop))
}

fn watch_trace(path: PathBuf, shared: Arc<SharedState>, stop: Arc<AtomicBool>) {
    let mut file: Option<File> = None;
    let mut pending: Vec<u8> = Vec::new();
    while !stop.load(Ordering::Acquire) {
        if file.is_none() {
            file = File::open(&path).ok();
        }
        if let Some(open) = file.as_mut() {
            let mut chunk = [0u8; 4096];
            loop {
                match open.read(&mut chunk) {
                    Ok(0) => break,
                    Ok(count) => {
                        pending.extend_from_slice(&chunk[..count]);
                        while let Some(position) = pending.iter().position(|&b| b == b'\n') {
                            let line: Vec<u8> = pending.drain(..=position).collect();
                            let text = String::from_utf8_lossy(&line[..line.len() - 1]);
                            if trace_is_pairing_attempt(&text) {
                                shared.post(MSG_PAIRING_SHOW, 0);
                            }
                        }
                    }
                    Err(_) => break,
                }
            }
        }
        std::thread::sleep(POLL_INTERVAL);
    }
}

fn trace_is_pairing_attempt(line: &str) -> bool {
    let Some((_, rest)) = line.split_once("-> ") else {
        return false;
    };
    let mut fields = rest.split_whitespace();
    let (Some(method), Some(target)) = (fields.next(), fields.next()) else {
        return false;
    };
    let status = line
        .rsplit_once("=> ")
        .and_then(|(_, tail)| tail.split_whitespace().next())
        .and_then(|status| status.parse::<u16>().ok());
    let path = target.split('?').next().unwrap_or(target);
    status == Some(401)
        || method == "OPTIONS"
        || path.starts_with("/pair")
        || (method == "GET" && path == "/info")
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
    fn trace_recognizes_pairing_attempts_only() {
        assert!(trace_is_pairing_attempt(
            "[      5ms] -> OPTIONS        *                                        cseq=0      body=0      -                                       => 200"
        ));
        assert!(trace_is_pairing_attempt(
            "[     12ms] -> GET            /info?txtAirPlay                          cseq=1      body=0      text/plist                              => 200"
        ));
        assert!(trace_is_pairing_attempt(
            "[     20ms] -> SETUP          /setup                                  cseq=2      body=0      -                               ! => 401"
        ));
        assert!(trace_is_pairing_attempt(
            "[     30ms] -> POST           /pair-pin-start                          cseq=3      body=0      -                                       => 200"
        ));
        assert!(trace_is_pairing_attempt(
            "[     40ms] -> POST           /pair-setup                             cseq=4      body=32     application/octet-stream                => 200"
        ));
        assert!(!trace_is_pairing_attempt(
            "[     50ms] -> POST           /feedback                               cseq=5      body=0      -                                       => 200"
        ));
        assert!(!trace_is_pairing_attempt("not a trace line"));
    }
}
