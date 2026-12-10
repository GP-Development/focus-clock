//! The URL policy: the only hosts this program may ever contact.

use std::fmt;

/// Exact host names that may be contacted (lower-case, no wildcards).
pub const ALLOWED_HOSTS: [&str; 1] = ["ssd-api.jpl.nasa.gov"];

/// Largest response body that is read, in bytes.
pub const MAX_BODY_BYTES: u64 = 2 * 1024 * 1024;

/// Most rows of a response that are examined.
pub const MAX_RECORDS: usize = 2_000;

/// Connection + total request timeout, seconds.
pub const TIMEOUT_SECS: u64 = 15;

/// Why a URL was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PolicyError {
    /// Not `https://`.
    NotHttps,
    /// Host is not on [`ALLOWED_HOSTS`].
    HostNotAllowed(String),
    /// Userinfo, port, fragment, whitespace or control characters present.
    Malformed,
}

impl fmt::Display for PolicyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotHttps => f.write_str("only https:// URLs are allowed"),
            Self::HostNotAllowed(h) => write!(f, "host not on the allow-list: {h}"),
            Self::Malformed => f.write_str("malformed URL"),
        }
    }
}

impl std::error::Error for PolicyError {}

/// Accepts a URL only if it is `https://<allowed host>/…` with nothing else unusual in the authority.
///
/// # Errors
/// A [`PolicyError`] naming the first rule the URL breaks.
pub fn check_url(url: &str) -> Result<(), PolicyError> {
    if url
        .chars()
        .any(|c| c.is_control() || c.is_whitespace() || c == '\\')
        || !url.is_ascii()
    {
        return Err(PolicyError::Malformed);
    }
    let rest = url.strip_prefix("https://").ok_or(PolicyError::NotHttps)?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, tail) = rest.split_at(end);
    if authority.contains(['@', ':', '[', ']']) || tail.contains('#') {
        return Err(PolicyError::Malformed);
    }
    if ALLOWED_HOSTS.contains(&authority) {
        Ok(())
    } else {
        Err(PolicyError::HostNotAllowed(authority.to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_the_allow_listed_https_host() {
        assert!(check_url("https://ssd-api.jpl.nasa.gov/sbdb_query.api?fields=a").is_ok());
        assert!(check_url("https://ssd-api.jpl.nasa.gov").is_ok());
    }

    #[test]
    fn rejects_everything_else() {
        for bad in [
            "http://ssd-api.jpl.nasa.gov/x",
            "ftp://ssd-api.jpl.nasa.gov/x",
            "https://evil.example/x",
            "https://ssd-api.jpl.nasa.gov.evil.example/x",
            "https://evil.example/ssd-api.jpl.nasa.gov",
            "https://user@ssd-api.jpl.nasa.gov/x",
            "https://ssd-api.jpl.nasa.gov@evil.example/x",
            "https://ssd-api.jpl.nasa.gov:8443/x",
            "https://ssd-api.jpl.nasa.gov/x#frag",
            "https://SSD-API.jpl.nasa.gov/x",
            "https://ssd-api.jpl.nasa.gov/x y",
            "https://ssd-api.jpl.nasa.gov\\@evil.example/",
            "https://ssd-api.jpl.nasa.gov/\u{0}",
            "https://ssd-api.jpl.nasa.gov/é",
            "//ssd-api.jpl.nasa.gov/x",
            "",
        ] {
            assert!(check_url(bad).is_err(), "must reject {bad:?}");
        }
    }
}
