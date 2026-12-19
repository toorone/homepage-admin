//! What counts as a secret value, and what counts as an env placeholder.

/// Lower-cased `k` contains `password`, `token`, `secret`, `authorization` or
/// `cookie`, ends with `key`, or is exactly `auth`.
pub fn is_secret_key(k: &str) -> bool {
    let k = k.to_lowercase();
    k.contains("password")
        || k.contains("token")
        || k.contains("secret")
        || k.contains("authorization")
        || k.contains("cookie")
        || k == "auth"
        || k.ends_with("key")
}

/// `{{HOMEPAGE_VAR_*}}` or `{{HOMEPAGE_FILE_*}}`: a reference, not a secret.
pub fn is_env_placeholder(s: &str) -> bool {
    (s.starts_with("{{HOMEPAGE_VAR_") || s.starts_with("{{HOMEPAGE_FILE_")) && s.ends_with("}}")
}

/// A placeholder that is safe to show: exactly one `{{...}}` with nothing else
/// around or inside it, so a secret cannot ride along inside the braces.
pub fn is_plain_placeholder(s: &str) -> bool {
    is_env_placeholder(s)
        && s[2..s.len() - 2]
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auth_style_keys_are_secret() {
        for k in [
            "auth",
            "Authorization",
            "cookie",
            "Cookies",
            "proxyAuthorization",
            "session_cookie",
            "authorization_header",
        ] {
            assert!(is_secret_key(k), "{k}");
        }
    }

    #[test]
    fn near_misses_are_not_secret() {
        for k in ["author", "authority", "title", "href", "authentication"] {
            assert!(!is_secret_key(k), "{k}");
        }
    }

    #[test]
    fn existing_rules_still_hold() {
        for k in ["password", "apiToken", "client_secret", "apikey", "key"] {
            assert!(is_secret_key(k), "{k}");
        }
    }
}
