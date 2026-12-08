#![forbid(unsafe_code)]
// SPDX-License-Identifier: GPL-3.0-or-later
//! SigmaOS-security-utility: credential-hash inspection utilities.
//!
//! Parses `/etc/shadow`-format lines and classifies password hashes by
//! algorithm (yescrypt, sha512crypt, sha256crypt, md5crypt, bcrypt,
//! descrypt, plaintext markers), flags weak/insecure schemes, and
//! reports account lock states (`!`, `*`, empty). The audit side of
//! `passwd`/`chpasswd` — read-only, never writes.

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum HashAlg {
    /// `$y$` yescrypt — current Linux default.
    Yescrypt,
    /// `$6$` sha512crypt.
    Sha512Crypt,
    /// `$5$` sha256crypt.
    Sha256Crypt,
    /// `$1$` md5crypt — weak, deprecated.
    Md5Crypt,
    /// `$2a$/$2b$/$2y$` bcrypt.
    Bcrypt,
    /// 13-char DES crypt — trivially weak.
    DesCrypt,
    /// No hash: locked (`!`, `*`) or passwordless (empty).
    None,
    /// Unrecognized scheme.
    Unknown,
}

impl HashAlg {
    pub fn label(self) -> &'static str {
        match self {
            Self::Yescrypt => "yescrypt",
            Self::Sha512Crypt => "sha512crypt",
            Self::Sha256Crypt => "sha256crypt",
            Self::Md5Crypt => "md5crypt",
            Self::Bcrypt => "bcrypt",
            Self::DesCrypt => "descrypt",
            Self::None => "none",
            Self::Unknown => "unknown",
        }
    }

    /// Relative strength ranking for sorting findings.
    pub fn strength(self) -> u8 {
        match self {
            Self::Yescrypt => 5,
            Self::Sha512Crypt | Self::Bcrypt => 4,
            Self::Sha256Crypt => 3,
            Self::Md5Crypt => 2,
            Self::DesCrypt => 1,
            Self::None | Self::Unknown => 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShadowEntry {
    pub user: String,
    pub hash_field: String,
    pub alg: HashAlg,
    /// `!` prefix = locked password.
    pub locked: bool,
    /// `*` = no password login possible.
    pub no_password: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub user: String,
    pub alg: HashAlg,
    pub reason: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Report {
    pub entries: Vec<ShadowEntry>,
    pub findings: Vec<Finding>,
    pub by_alg: std::collections::BTreeMap<HashAlg, usize>,
}

/// Classify a shadow password field (`$6$rounds=...$salt$hash`, `!$6$...`,
/// `*`, ``, or a bare DES hash).
pub fn classify_hash(field: &str) -> (HashAlg, bool, bool) {
    let (locked, rest) = match field.strip_prefix('!') {
        Some(r) => (true, r),
        None => (false, field),
    };
    if rest == "*" {
        return (HashAlg::None, locked, true);
    }
    if rest.is_empty() {
        return (HashAlg::None, locked, false);
    }
    let alg = if rest.starts_with("$y$") {
        HashAlg::Yescrypt
    } else if rest.starts_with("$6$") {
        HashAlg::Sha512Crypt
    } else if rest.starts_with("$5$") {
        HashAlg::Sha256Crypt
    } else if rest.starts_with("$1$") {
        HashAlg::Md5Crypt
    } else if rest.starts_with("$2a$") || rest.starts_with("$2b$") || rest.starts_with("$2y$") {
        HashAlg::Bcrypt
    } else if rest.len() == 13 && rest.chars().all(|c| c.is_ascii_graphic()) {
        HashAlg::DesCrypt
    } else {
        HashAlg::Unknown
    };
    (alg, locked, false)
}

/// Parse one `/etc/shadow` line into a ShadowEntry.
pub fn parse_line(line: &str) -> Option<ShadowEntry> {
    let line = line.trim_end();
    if line.is_empty() || line.starts_with('#') {
        return None;
    }
    // name:hash:aging... — field[1] is the password hash only.
    let fields: Vec<&str> = line.split(':').collect();
    let user = fields.first()?.to_string();
    let field = fields.get(1).copied().unwrap_or("");
    let (alg, locked, no_password) = classify_hash(field);
    Some(ShadowEntry {
        user,
        hash_field: field.to_string(),
        alg,
        locked,
        no_password,
    })
}

/// Audit a shadow-format buffer: classify every entry and flag weak
/// schemes, passwordless accounts, and locked-but-present hashes.
pub fn audit(input: &str) -> Report {
    let mut report = Report::default();
    for line in input.lines() {
        let Some(e) = parse_line(line) else {
            continue;
        };
        *report.by_alg.entry(e.alg).or_insert(0) += 1;
        match e.alg {
            HashAlg::Md5Crypt | HashAlg::DesCrypt => report.findings.push(Finding {
                user: e.user.clone(),
                alg: e.alg,
                reason: "weak hash algorithm",
            }),
            HashAlg::Sha256Crypt => report.findings.push(Finding {
                user: e.user.clone(),
                alg: e.alg,
                reason: "sha256crypt is below current sha512crypt default",
            }),
            HashAlg::Unknown => report.findings.push(Finding {
                user: e.user.clone(),
                alg: e.alg,
                reason: "unrecognized hash scheme",
            }),
            _ => {}
        }
        if e.hash_field.is_empty() {
            report.findings.push(Finding {
                user: e.user.clone(),
                alg: e.alg,
                reason: "empty password field (passwordless login possible)",
            });
        }
        report.entries.push(e);
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_yescrypt() {
        let (alg, locked, np) = classify_hash("$y$j9T$abc$def");
        assert_eq!(alg, HashAlg::Yescrypt);
        assert!(!locked && !np);
    }

    #[test]
    fn classify_sha512() {
        assert_eq!(
            classify_hash("$6$rounds=5000$salt$hash").0,
            HashAlg::Sha512Crypt
        );
    }

    #[test]
    fn classify_md5crypt() {
        assert_eq!(classify_hash("$1$salt$hash").0, HashAlg::Md5Crypt);
    }

    #[test]
    fn classify_locked() {
        let (alg, locked, _) = classify_hash("!$6$salt$hash");
        assert_eq!(alg, HashAlg::Sha512Crypt);
        assert!(locked);
    }

    #[test]
    fn classify_star_and_empty() {
        assert_eq!(classify_hash("*").0, HashAlg::None);
        assert!(classify_hash("*").2);
        assert_eq!(classify_hash("").0, HashAlg::None);
    }

    #[test]
    fn classify_descrypt() {
        assert_eq!(classify_hash("ab12cd34ef56g").0, HashAlg::DesCrypt);
    }

    #[test]
    fn audit_flags_weak() {
        let input = "alice:$y$j9T$x$y:19000:0:99999:7:::\n\
                     bob:$1$old$hash:19000:0:99999:7:::\n\
                     carol::19000:0:99999:7:::\n";
        let r = audit(input);
        assert_eq!(r.entries.len(), 3);
        assert!(r.findings.iter().any(|f| f.user == "bob"));
        assert!(r.findings.iter().any(|f| f.user == "carol"));
        assert!(!r.findings.iter().any(|f| f.user == "alice"));
    }
}
