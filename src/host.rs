//! The host and port of a URL with a special scheme (`http`, `https`, `ftp`,
//! `ws`, `wss`), for RSC-020.
//!
//! EPUB 3 asks for valid URL strings, and the URL Standard says what may
//! follow the `//`: "a valid host string, optionally followed by U+003A (:)
//! and a URL-port string" (4.3). EPUB 2 names RFC 2396, whose generic syntax
//! leaves the host and port to the scheme; there epubcheck's answer is taken,
//! and it is the same one.
//!
//! **Two things the URL Standard asks are not asked here:** that a label holds
//! only letters, digits and hyphens (`a_b.example.com`, `w,w.example.com`),
//! and that a host ending in a number is an IPv4 address (`1.2.3.999`).
//! epubcheck 5.4.0 accepts both, and so far so do we.

use unicode_normalization::UnicodeNormalization;

use crate::url::UnitError;

/// What is wrong with `authority`, the text between `//` and the first `/`,
/// `?` or `#`.
pub(crate) fn authority_error(authority: &str) -> Option<UnitError> {
    let host_and_port = match authority.rsplit_once('@') {
        // A second `@` had to be written %40.
        Some((user, _)) if user.contains('@') => return Some(UnitError::Host),
        Some((_, h)) => h,
        None => authority,
    };
    let (host, port) = if let Some(after) = host_and_port.strip_prefix('[') {
        let Some((address, rest)) = after.split_once(']') else {
            return Some(UnitError::Host);
        };
        if address.parse::<std::net::Ipv6Addr>().is_err() {
            return Some(UnitError::Host);
        }
        match rest.strip_prefix(':') {
            Some(port) => (None, port),
            None if rest.is_empty() => (None, ""),
            None => return Some(UnitError::Host),
        }
    } else {
        let (host, port) = host_and_port.split_once(':').unwrap_or((host_and_port, ""));
        (Some(host), port)
    };
    host.and_then(domain_error)
        .or_else(|| (!is_port(port)).then_some(UnitError::Port))
}

/// 4.3, "URL-port string": empty, or ASCII digits for a 16-bit number.
/// Leading zeros are allowed, so the value is what counts, not the length.
fn is_port(port: &str) -> bool {
    let digits = port.trim_start_matches('0');
    port.bytes().all(|b| b.is_ascii_digit()) && (digits.is_empty() || digits.parse::<u16>().is_ok())
}

/// 3.4, "valid domain", in the parts the module comment does not leave out:
/// the domain is percent-decoded and mapped as UTS #46 maps it, and then the
/// forbidden characters and the DNS lengths are asked about.
fn domain_error(host: &str) -> Option<UnitError> {
    let domain = mapped(&crate::url::percent_decode_lossy(host));
    if domain.chars().any(|c| {
        c.is_control()
            || crate::url::is_noncharacter(c)
            || matches!(
                c,
                ' ' | '#' | '%' | '/' | ':' | '?' | '@' | '[' | '\\' | ']' | '\u{fffd}'
            )
    }) {
        return Some(UnitError::Host);
    }
    // One dot at the end stands for the root and is not a label.
    let domain = domain.strip_suffix('.').unwrap_or(&domain);
    let mut length = 0;
    for label in domain.split('.') {
        if label.is_empty() {
            return Some(UnitError::EmptyLabel);
        }
        let n = ascii_length(label);
        if n > 63 {
            return Some(UnitError::LongHost);
        }
        length += n + 1;
    }
    (length - 1 > 253).then_some(UnitError::LongHost)
}

/// UTS #46's mapping, near enough for lengths and separators: compatibility
/// forms and case are folded, the ideographic full stop is a dot, and the
/// characters the table ignores are dropped.
fn mapped(host: &str) -> String {
    if host.is_ascii() {
        return host.to_string();
    }
    host.nfkc()
        .flat_map(char::to_lowercase)
        .filter(|c| {
            !matches!(
                c,
                '\u{ad}' | '\u{200b}' | '\u{2060}' | '\u{feff}' | '\u{fe00}'..='\u{fe0f}'
            )
        })
        .map(|c| if c == '\u{3002}' { '.' } else { c })
        .nfc()
        .collect()
}

/// The length of a label as DNS holds it: itself in ASCII, `xn--` and its
/// Punycode otherwise (RFC 3492 § 6.3). Its UTF-8 length is no measure: 33
/// Cyrillic letters are 66 bytes there and well under 63 in Punycode.
fn ascii_length(label: &str) -> usize {
    if label.is_ascii() {
        return label.len();
    }
    // A label this long is too long in any encoding, and the loop below is
    // quadratic.
    let chars: Vec<u32> = label.chars().take(64).map(|c| c as u32).collect();
    if chars.len() > 63 {
        return chars.len();
    }
    let basic = chars.iter().filter(|c| **c < 0x80).count();
    let mut out = "xn--".len() + basic + usize::from(basic > 0);
    let (mut n, mut delta, mut bias, mut handled) = (0x80u32, 0u32, 72u32, basic as u32);
    while (handled as usize) < chars.len() {
        let Some(m) = chars.iter().copied().filter(|c| *c >= n).min() else {
            break;
        };
        delta += (m - n) * (handled + 1);
        n = m;
        for &c in &chars {
            if c < n {
                delta += 1;
            }
            if c == n {
                let mut q = delta;
                let mut k = 36u32;
                loop {
                    out += 1;
                    let t = k.saturating_sub(bias).clamp(1, 26);
                    if q < t {
                        break;
                    }
                    q = (q - t) / (36 - t);
                    k += 36;
                }
                bias = adapt(delta, handled + 1, handled as usize == basic);
                delta = 0;
                handled += 1;
            }
        }
        delta += 1;
        n += 1;
    }
    out
}

/// RFC 3492 § 6.1.
fn adapt(delta: u32, points: u32, first: bool) -> u32 {
    let mut delta = if first { delta / 700 } else { delta / 2 };
    delta += delta / points;
    let mut k = 0;
    while delta > 455 {
        delta /= 35;
        k += 36;
    }
    k + 36 * delta / (delta + 38)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every row was asked of epubcheck 5.4.0 in an `a href`, in EPUB 2 and
    /// EPUB 3, and has its answer.
    #[test]
    fn hosts_and_ports() {
        let a = |n| "a".repeat(n);
        let long = |last: usize| format!("{}.{}", [a(61), a(61), a(61), a(61)].join("."), a(last));
        for ok in [
            "example.org",
            "example.org.",
            "example.org:",
            "example.org:80",
            "example.org:065",
            "example.org:00000080",
            "example.org:0",
            "example.org:65535",
            "user@example.org",
            "u:p@example.org:80",
            "@a.org",
            "[::1]",
            "[::1]:80",
            "[1:2:3:4:5:6:7:8]",
            "[::ffff:1.2.3.4]",
            "ex%C3%BCample.com",
            "a\u{3002}b",
            "a\u{200b}b.org",
            "w,w.example.com",
            "a_b.example.com",
            "1.2.3.999",
            &"а".repeat(33),
            &"Ç".repeat(40),
            "абвгдежзиклмнопрстуфхцчшщыэюяабвгдежзик.example",
            &a(63),
            &long(5),
            &format!("{}.", long(5)),
        ] {
            assert_eq!(authority_error(ok), None, "{ok:?}");
        }
        for (bad, what) in [
            ("", UnitError::EmptyLabel),
            ("user@", UnitError::EmptyLabel),
            (":80", UnitError::EmptyLabel),
            (".", UnitError::EmptyLabel),
            (".example", UnitError::EmptyLabel),
            ("example..org", UnitError::EmptyLabel),
            ("example.org..", UnitError::EmptyLabel),
            ("a%2E%2Eb", UnitError::EmptyLabel),
            ("a\u{3002}\u{3002}b", UnitError::EmptyLabel),
            ("a.\u{ad}.b", UnitError::EmptyLabel),
            ("example.org:example.org", UnitError::Port),
            ("a:b:c", UnitError::Port),
            ("example.org:65536", UnitError::Port),
            ("example.org:99999999999999999999", UnitError::Port),
            ("example.org:+80", UnitError::Port),
            ("example.org:%38", UnitError::Port),
            ("example.org:८०", UnitError::Port),
            ("u:p@example.org:x", UnitError::Port),
            ("[::1]:x", UnitError::Port),
            ("[::1]x", UnitError::Host),
            ("[::1", UnitError::Host),
            ("[1:2]", UnitError::Host),
            ("[]", UnitError::Host),
            ("a]", UnitError::Host),
            ("a[b", UnitError::Host),
            ("a@b@c.org", UnitError::Host),
            ("a%40b.org", UnitError::Host),
            ("a%00b.org", UnitError::Host),
            ("a%23b.org", UnitError::Host),
            ("a%25b.org", UnitError::Host),
            ("a%3Ab.org", UnitError::Host),
            ("a%zzb.org", UnitError::Host),
            ("a%FFb.org", UnitError::Host),
            ("a%C2%80b.org", UnitError::Host),
            ("a\u{a0}b.org", UnitError::Host),
            ("\u{ff1a}.org", UnitError::Host),
            (&a(64), UnitError::LongHost),
            (&"ü".repeat(58), UnitError::LongHost),
            (&format!("{}ü", a(56)), UnitError::LongHost),
            (&long(6), UnitError::LongHost),
        ] {
            assert_eq!(authority_error(bad), Some(what), "{bad:?}");
        }
    }

    /// Checked against Python's `punycode` codec.
    #[test]
    fn punycode_lengths() {
        for (label, ascii) in [
            ("bücher", "xn--bcher-kva"),
            ("münchen", "xn--mnchen-3ya"),
            ("пример", "xn--e1afmkfd"),
            ("例え", "xn--r8jz45g"),
            ("☕", "xn--53h"),
        ] {
            assert_eq!(ascii_length(label), ascii.len(), "{label}");
        }
    }
}
