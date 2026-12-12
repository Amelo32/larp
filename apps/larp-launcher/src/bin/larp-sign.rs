//! Signs a release's `SHA256SUMS.txt` for the launcher's updater (Ed25519).
//!
//! The private key is a 32-byte seed in hex, read from the environment variable
//! `FORK_SIGNING_KEY` (a GitHub Actions secret in the release workflow); it is never
//! written anywhere by this tool. The launcher carries the matching public key
//! (`update::PUBLIC_KEY`) and installs an update only when this signature checks.
//!
//!   larp-sign <file>        writes <file>.sig (the 64-byte signature in hex)
//!   larp-sign --public      prints the public key of FORK_SIGNING_KEY in hex

use ed25519_dalek::{Signer, SigningKey};

fn hex_bytes<const N: usize>(text: &str) -> Option<[u8; N]> {
    let text = text.trim();
    if text.len() != N * 2 {
        return None;
    }
    let mut out = [0u8; N];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(text.get(i * 2..i * 2 + 2)?, 16).ok()?;
    }
    Some(out)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(seed) = std::env::var("FORK_SIGNING_KEY")
        .ok()
        .and_then(|v| hex_bytes::<32>(&v))
    else {
        eprintln!("FORK_SIGNING_KEY is not set to a 64-digit hex seed");
        std::process::exit(2);
    };
    let key = SigningKey::from_bytes(&seed);
    match args.first().map(String::as_str) {
        Some("--public") => println!("{}", hex(key.verifying_key().as_bytes())),
        Some(path) => {
            let data = std::fs::read(path).unwrap_or_else(|e| {
                eprintln!("{path}: {e}");
                std::process::exit(1)
            });
            let signature = key.sign(&data);
            let out = format!("{path}.sig");
            std::fs::write(&out, hex(&signature.to_bytes()) + "\n").unwrap_or_else(|e| {
                eprintln!("{out}: {e}");
                std::process::exit(1)
            });
            println!("signed {path} -> {out}");
        }
        None => {
            eprintln!("usage: larp-sign <file> | --public");
            std::process::exit(2);
        }
    }
}
