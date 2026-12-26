//! Recognition is purely lexical. Never probe a drive or contact a host while typing.
use std::fmt::Write;
use std::net::{IpAddr, Ipv6Addr, SocketAddr};

fn host(authority: &str, explicit: bool) -> bool {
    if authority.parse::<IpAddr>().is_ok() || authority.parse::<SocketAddr>().is_ok() {
        return true;
    }
    if let Some(inner) = authority
        .strip_prefix('[')
        .and_then(|a| a.strip_suffix(']'))
    {
        return inner.parse::<Ipv6Addr>().is_ok();
    }
    let name = match authority.rsplit_once(':') {
        Some((name, port))
            if !port.is_empty()
                && port.bytes().all(|c| c.is_ascii_digit())
                && port.parse::<u16>().is_ok() =>
        {
            name
        }
        Some(_) => return false,
        None => authority,
    };
    if name.eq_ignore_ascii_case("localhost") {
        return true;
    }
    if name.len() > 253
        || !name.split('.').all(|label| {
            (1..=63).contains(&label.len())
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label.chars().all(|c| c.is_alphanumeric() || c == '-')
        })
    {
        return false;
    }
    let Some((_, suffix)) = name.rsplit_once('.') else {
        return explicit && name.chars().any(char::is_alphabetic);
    };
    (suffix.chars().count() >= 2 && suffix.chars().all(char::is_alphabetic)
        || suffix.starts_with("xn--"))
        && (explicit
            || !matches!(
                suffix.to_ascii_lowercase().as_str(),
                "exe" | "cmd" | "bat" | "lnk" | "dll"
            ))
}

pub(crate) fn web(s: &str) -> Option<String> {
    if s.contains(['\\', '"', '<', '>']) || s.chars().any(char::is_whitespace) {
        return None;
    }
    let (scheme, rest) = match s.split_once("://") {
        Some((p, rest)) if p.eq_ignore_ascii_case("http") || p.eq_ignore_ascii_case("https") => {
            (p, rest)
        }
        Some(_) => return None,
        None => ("", s),
    };
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..end];
    if !host(authority, !scheme.is_empty()) {
        return None;
    }
    let scheme = if scheme.is_empty() { "https" } else { scheme };
    if authority.parse::<Ipv6Addr>().is_ok() {
        Some(format!("{scheme}://[{authority}]{}", &rest[end..]))
    } else {
        Some(format!("{scheme}://{rest}"))
    }
}

pub fn resolve(input: &str) -> Option<String> {
    let input = input.trim();
    let s = input
        .strip_prefix('"')
        .and_then(|v| v.strip_suffix('"'))
        .unwrap_or(input);
    if s.is_empty() || s.chars().any(char::is_control) {
        return None;
    }
    let bytes = s.as_bytes();
    let drive = bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'/' | b'\\');
    if drive || s.starts_with(r"\\") || s.starts_with('%') {
        let path = if s.contains('%') {
            crate::util::expand_env(s)
        } else {
            s.to_owned()
        };
        if path.contains(['*', '?', '"', '<', '>', '|'])
            || path.chars().any(char::is_control)
            || path.starts_with(r"\\.\")
            || !std::path::Path::new(&path).is_absolute()
            || path.get(2..).is_some_and(|tail| tail.contains(':'))
        {
            return None;
        }
        return Some(path);
    }
    if !s.contains(['.', ':']) && !s.eq_ignore_ascii_case("localhost") {
        return None;
    }
    web(s)
}

pub fn alias(template: &str, query: &str) -> Option<String> {
    if !template.contains("{q}") {
        return query.is_empty().then(|| resolve(template)).flatten();
    }
    // Placeholders are allowed only after a fixed HTTP(S) authority.
    let (scheme, rest) = template.split_once("://")?;
    if !scheme.eq_ignore_ascii_case("https") && !scheme.eq_ignore_ascii_case("http") {
        return None;
    }
    let end = rest.find(['/', '?', '#'])?;
    if rest[..end].contains("{q}") || template.chars().any(char::is_control) {
        return None;
    }
    let mut encoded = String::new();
    for b in query.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            encoded.push(b as char);
        } else {
            write!(&mut encoded, "%{b:02X}").ok()?;
        }
    }
    web(&template.replace("{q}", &encoded))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        for s in [
            "https://пример.рф/a?x=1",
            "http://localhost:80",
            "https://[::1]:443",
        ] {
            assert_eq!(resolve(s).as_deref(), Some(s));
        }
        for s in [
            "example.org",
            "127.0.0.1:8080/a",
            "пример.рф",
            "localhost:3000",
        ] {
            assert_eq!(resolve(s), Some(format!("https://{s}")));
        }
        assert_eq!(resolve("::1").unwrap(), "https://[::1]");
        for s in [
            "1.5",
            "1.2.3.400",
            "cmd.exe",
            "http://",
            "ftp://a.b",
            "javascript:alert(1)",
            "https://a@b.org",
            "a.org:77777",
            "a..org",
            "x test.org",
            r"\\.\pipe\x",
            "C:foo",
        ] {
            assert_eq!(resolve(s), None, "{s}");
        }
    }

    #[test]
    fn paths_and_aliases() {
        for s in [r"C:\Папка с пробелами\a.exe", r"\\server\share\a b"] {
            assert_eq!(resolve(&format!("\"{s}\"")).as_deref(), Some(s));
        }
        assert_eq!(resolve("%SystemRoot%"), std::env::var("SystemRoot").ok());
        assert_eq!(
            alias("https://example.org/?q={q}", "я +&/#%").unwrap(),
            "https://example.org/?q=%D1%8F%20%2B%26%2F%23%25"
        );
        assert!(alias(r"C:\tool.exe", "/c bad").is_none());
        assert!(alias(r"C:\{q}", "thing").is_none());
        assert!(alias("https://{q}/", "example.org").is_none());
    }
}
