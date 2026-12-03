//! The host and port of a URL with a special scheme (`http`, `https`, `ftp`,
//! `ws`, `wss`), for RSC-020.
//!
//! EPUB 3 asks for valid URL strings, and the URL Standard says what may
//! follow the `//`: "a valid host string, optionally followed by U+003A (:)
//! and a URL-port string" (4.3). EPUB 2 names RFC 2396, whose generic syntax
//! leaves the host and port to the scheme; there epubcheck's answer is taken,
//! and it is the same one.
//!
//! **EPUB 3 has the stricter half of the URL Standard's rules as well**
//! ([`strict_domain_error`], and no user name): "valid host string" runs the
//! domain parser with beStrict, which epubcheck 5.4.0 does not. In EPUB 2 those
//! hosts pass, as they do there.

use unicode_normalization::UnicodeNormalization;

use crate::url::UnitError;

/// What is wrong with `authority`, the text between `//` and the first `/`,
/// `?` or `#`.
pub(crate) fn authority_error(authority: &str, is_epub3: bool) -> Option<UnitError> {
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
        // "Leading zeros are not allowed" in a valid IPv6-address string.
        let padded = || {
            address
                .split(':')
                .any(|p| p.len() > 1 && p.starts_with('0'))
        };
        if address.parse::<std::net::Ipv6Addr>().is_err() || (is_epub3 && padded()) {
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
    host.and_then(|h| domain_error(h, is_epub3))
        .or_else(|| (!is_port(port)).then_some(UnitError::Port))
        // 4.3 has no place for a user name, and 4.4 calls it a validation
        // error (invalid-credentials).
        .or_else(|| (is_epub3 && authority.contains('@')).then_some(UnitError::User))
}

/// 4.3, "URL-port string": empty, or ASCII digits for a 16-bit number.
/// Leading zeros are allowed, so the value is what counts, not the length.
fn is_port(port: &str) -> bool {
    let digits = port.trim_start_matches('0');
    port.bytes().all(|b| b.is_ascii_digit()) && (digits.is_empty() || digits.parse::<u16>().is_ok())
}

/// 3.4, "valid domain": the domain is percent-decoded and mapped as UTS #46 maps it, and then the
/// forbidden characters and the DNS lengths are asked about.
fn domain_error(host: &str, is_epub3: bool) -> Option<UnitError> {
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
    let (domain, last_dot) = match domain.strip_suffix('.') {
        Some(d) => (d, true),
        None => (domain.as_str(), false),
    };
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
    if length - 1 > 253 {
        return Some(UnitError::LongHost);
    }
    if !is_epub3 {
        return None;
    }
    strict_domain_error(domain).or_else(|| last_dot.then_some(UnitError::LastDot))
}

/// What beStrict adds (3.3): UseSTD3ASCIIRules, CheckHyphens (UTS #46 § 4.1)
/// and, in 3.4, that a domain does not end in a number. VerifyDnsLength's
/// "the empty root label is disallowed" (UTS #46 § 4.2) is the caller's.
///
/// **An underscore is let through.** UseSTD3ASCIIRules forbids it, but the
/// standard's editor wants a definition that accounts for "code points that
/// happen to work in practice, such as `_`" (whatwg/url#245, open), and
/// epubcheck allows it on purpose, after a working link in a real book was
/// reported (w3c/epubcheck#1079).
fn strict_domain_error(domain: &str) -> Option<UnitError> {
    let last = domain.rsplit('.').next().unwrap_or(domain);
    let hex = last
        .strip_prefix("0x")
        .or_else(|| last.strip_prefix("0X"))
        .is_some_and(|h| h.bytes().all(|b| b.is_ascii_hexdigit()));
    if hex || last.bytes().all(|b| b.is_ascii_digit()) {
        // A valid IPv4-address string: four numbers without leading zeros.
        return domain
            .parse::<std::net::Ipv4Addr>()
            .is_err()
            .then_some(UnitError::Ipv4);
    }
    domain.split('.').find_map(|label| {
        if let Some(c) = label
            .chars()
            .find(|c| c.is_ascii() && !c.is_ascii_alphanumeric() && !matches!(c, '-' | '_'))
        {
            return Some(UnitError::HostCharacter(c));
        }
        // The hyphens of `xn--` are the encoding's. The label is judged
        // decoded, and is not decoded here.
        let encoded = label
            .get(..4)
            .is_some_and(|p| p.eq_ignore_ascii_case("xn--"));
        let third_and_fourth = || label.chars().skip(2).take(2).eq(['-', '-']);
        (!encoded && (label.starts_with('-') || label.ends_with('-') || third_and_fourth()))
            .then_some(UnitError::Hyphen)
    })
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
    /// EPUB 3, and has its answer. What is an error here is one in EPUB 3 too.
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
            assert_eq!(authority_error(ok, false), None, "{ok:?}");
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
            assert_eq!(authority_error(bad, false), Some(what), "{bad:?}");
            assert!(authority_error(bad, true).is_some(), "EPUB 3: {bad:?}");
        }
    }

    /// The URL Standard's beStrict rules. epubcheck 5.4.0 passes all of these.
    #[test]
    fn hosts_only_epub_2_accepts() {
        for (host, what) in [
            ("example.com,November", UnitError::HostCharacter(',')),
            ("example.com)", UnitError::HostCharacter(')')),
            ("w,w.example.com", UnitError::HostCharacter(',')),
            ("ü,b.example.com", UnitError::HostCharacter(',')),
            ("-a.example.com", UnitError::Hyphen),
            ("a-.example.com", UnitError::Hyphen),
            ("r3---sn-abc.example.com", UnitError::Hyphen),
            ("1.2.3.999", UnitError::Ipv4),
            ("1.2.3", UnitError::Ipv4),
            ("1.2.3.04", UnitError::Ipv4),
            ("256", UnitError::Ipv4),
            ("example.0x1F", UnitError::Ipv4),
            ("example.org.", UnitError::LastDot),
            ("example.org.:80", UnitError::LastDot),
            ("user@example.org", UnitError::User),
            ("u:p@example.org:80", UnitError::User),
            ("@example.org", UnitError::User),
            ("[0001::1]", UnitError::Host),
        ] {
            assert_eq!(authority_error(host, false), None, "EPUB 2: {host:?}");
            assert_eq!(authority_error(host, true), Some(what), "EPUB 3: {host:?}");
        }
        for ok in [
            "example.org",
            "EXAMPLE.org:80",
            "a_b.example.com",
            "_a.example.com",
            "a-b.example.org",
            "a--b.example.org",
            "1a.2b.example",
            "1.2.3.4",
            "1.2.3.4:80",
            "123.example",
            "example.0xyz",
            "xn--bcher-kva.example",
            "XN--bcher-kva.example",
            "bücher.example",
            "çağ.example",
            "a\u{3002}b",
            "ex%C3%BCample.com",
            "localhost",
            "[::1]",
            "[0::1]",
            "[::ffff:1.2.3.4]:80",
        ] {
            assert_eq!(authority_error(ok, true), None, "{ok:?}");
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
