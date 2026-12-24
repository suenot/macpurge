//! Recognizes files that hold keys, tokens or passwords.

use std::path::Path;

/// Larger files are data, not credentials, and are not read.
const MAX_CHECKED_BYTES: u64 = 1024 * 1024;

const SECRET_NAMES: &[&str] = &[
    ".env", ".netrc", ".pgpass", ".pypirc", ".htpasswd", ".git-credentials", "credentials", "credentials.json",
    "id_rsa", "id_dsa", "id_ecdsa", "id_ed25519", "wallet.dat",
];
const SECRET_EXTENSIONS: &[&str] = &["pem", "key", "p8", "p12", "pfx", "jks", "keystore", "kdbx", "ovpn", "session"];
/// `.env.example` and similar show the format and hold no values.
const SAMPLE_ENDINGS: &[&str] = &[".example", ".sample", ".template", ".dist"];

/// How the tokens of popular services start, and how many characters follow at least.
const TOKEN_PREFIXES: &[(&str, usize)] = &[
    ("AKIA", 16), ("AIza", 35), ("ghp_", 36), ("gho_", 36), ("ghs_", 36), ("github_pat_", 40), ("glpat-", 20),
    ("npm_", 36), ("hf_", 30), ("sk-ant-", 30), ("sk-proj-", 30), ("sk_live_", 20), ("rk_live_", 20),
    ("xoxb-", 20), ("xoxp-", 20),
];

/// Whether files with this name usually hold secrets.
pub fn has_secret_name(path: &Path) -> bool {
    let name = path.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    if SAMPLE_ENDINGS.iter().any(|e| name.ends_with(e)) {
        return false;
    }
    SECRET_NAMES.contains(&name.as_str())
        || name.starts_with(".env.")
        || name.rsplit_once('.').is_some_and(|(_, ext)| SECRET_EXTENSIONS.contains(&ext))
}

/// Whether the file contains a private key or a token of a known service.
pub fn contains_secret(path: &Path) -> bool {
    let is_small_file = std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && m.len() <= MAX_CHECKED_BYTES);
    is_small_file && std::fs::read(path).is_ok_and(|bytes| text_has_secret(&String::from_utf8_lossy(&bytes)))
}

fn text_has_secret(text: &str) -> bool {
    let is_key_header = |line: &str| line.contains("-----BEGIN ") && line.contains("PRIVATE KEY-----");
    let is_token_char = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
    text.lines().any(is_key_header)
        || TOKEN_PREFIXES.iter().any(|(prefix, min_len)| {
            text.match_indices(prefix).any(|(at, _)| {
                let starts_word = !text[..at].chars().next_back().is_some_and(is_token_char);
                starts_word && text[at + prefix.len()..].chars().take_while(|c| is_token_char(*c)).count() >= *min_len
            })
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_files_are_known_by_name() {
        for name in [".env", ".env.local", "server.pem", "id_ed25519", "Credentials.json", "bot.session"] {
            assert!(has_secret_name(Path::new(name)), "{name}");
        }
        for name in [".env.example", "environment.ts", "main.rs", "id_rsa.pub", "keys.md", "monkey"] {
            assert!(!has_secret_name(Path::new(name)), "{name}");
        }
    }

    #[test]
    fn secrets_are_found_in_the_text() {
        // Built from parts, so that secret scanners do not stop at this file.
        let token = format!("{}{}", "ghp_", "a1".repeat(18));
        let key = format!("-----BEGIN {} KEY-----", "OPENSSH PRIVATE");
        assert!(text_has_secret(&format!("token = \"{token}\"")));
        assert!(text_has_secret(&format!("x\n{key}\n")));
        assert!(!text_has_secret("the prefix ghp_ marks a GitHub token"));
        assert!(!text_has_secret(&format!("my{token}")));
        assert!(!text_has_secret("-----BEGIN PUBLIC KEY-----"));
    }
}
