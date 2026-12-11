//! Document URIs, as Java's `URI.create` and `Path.of(URI)` read them. Only a local file URI
//! names a path; nothing is opened here, and no other provider is consulted.
use std::path::PathBuf;

const NO_FILE: &str = "URI does not name a file";
type Allowed = fn(char) -> bool;

fn alphanumeric_or(c: char, punctuation: &str) -> bool {
    c.is_ascii_alphanumeric() || punctuation.contains(c)
}
fn scheme_char(c: char) -> bool {
    alphanumeric_or(c, "+-.")
}
fn path_char(c: char) -> bool {
    alphanumeric_or(c, "_-!.~'()*:@&=+$,;/")
}
fn uric(c: char) -> bool {
    alphanumeric_or(c, "_-!.~'()*:@&=+$,;/?[]")
}
fn registry_char(c: char) -> bool {
    alphanumeric_or(c, "_-!.~'()*$,;:@&=+")
}
fn server_char(c: char) -> bool {
    registry_char(c) || "[]".contains(c)
}
/// Unescaped non-ASCII is legal in a URI unless it is a space or control character.
fn visible(c: char) -> bool {
    u32::from(c) > 0x80
        && !matches!(c, '\u{7f}'..='\u{a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}' |
            '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}')
}

fn fail(uri: &str, reason: &str, at: usize) -> String {
    let index = uri[..at].encode_utf16().count();
    format!("{reason} at index {index}: {uri}")
}
/// Java `URI.Parser.scan` up to `end`: the first character that is not allowed, or `end`.
fn scan(uri: &str, from: usize, end: usize, allowed: Allowed) -> Result<usize, String> {
    let mut at = from;
    while at < end {
        let c = uri[at..].chars().next().unwrap();
        if c == '%' {
            let hex = uri.as_bytes().get(at + 1..at + 3);
            if at + 3 > end || !hex.is_some_and(|hex| hex.iter().all(u8::is_ascii_hexdigit)) {
                return Err(fail(uri, "Malformed escape pair", at));
            }
        } else if !allowed(c) && !visible(c) {
            return Ok(at);
        }
        at += if c == '%' { 3 } else { c.len_utf8() };
    }
    Ok(end)
}
fn component(
    uri: &str,
    from: usize,
    end: usize,
    allowed: Allowed,
    what: &str,
) -> Result<(), String> {
    let at = scan(uri, from, end, allowed)?;
    if at < end {
        return Err(fail(uri, &format!("Illegal character in {what}"), at));
    }
    Ok(())
}

#[derive(Default)]
struct Parts<'a> {
    scheme: Option<&'a str>,
    opaque: bool,
    authority: bool,
    path: &'a str,
    query: bool,
    fragment: bool,
}

/// Java `URI.Parser.parse`, in its own order: the first error it would report.
fn parse(uri: &str) -> Result<Parts<'_>, String> {
    let end = uri.len();
    let until = |from: usize, stop: &[char]| uri[from..].find(stop).map_or(end, |at| from + at);
    let mut parts = Parts::default();
    let mut at = 0;
    let colon = until(0, &['/', '?', '#', ':']);
    if uri[colon..].starts_with(':') {
        if colon == 0 {
            return Err(fail(uri, "Expected scheme name", 0));
        }
        let illegal = uri[..colon]
            .char_indices()
            .find(|&(i, c)| !(c.is_ascii_alphabetic() || i > 0 && scheme_char(c)));
        if let Some((at, _)) = illegal {
            return Err(fail(uri, "Illegal character in scheme name", at));
        }
        parts.scheme = Some(&uri[..colon]);
        at = colon + 1;
        parts.opaque = !uri[at..].starts_with('/');
    }
    if parts.opaque {
        let stop = until(at, &['#']);
        if stop <= at {
            return Err(fail(uri, "Expected scheme-specific part", at));
        }
        component(uri, at, stop, uric, "opaque part")?;
        at = stop;
    } else {
        if uri[at..].starts_with("//") {
            at += 2;
            let stop = until(at, &['/', '?', '#']);
            if stop > at {
                // Either form is refused later; only the first illegal character matters here.
                let illegal = scan(uri, at, stop, registry_char)?;
                if illegal != stop && scan(uri, at, stop, server_char)? != stop {
                    return Err(fail(uri, "Illegal character in authority", illegal));
                }
                parts.authority = true;
                at = stop;
            } else if stop == end {
                return Err(fail(uri, "Expected authority", at));
            }
        }
        let stop = until(at, &['?', '#']);
        component(uri, at, stop, path_char, "path")?;
        parts.path = &uri[at..stop];
        at = stop;
        if uri[at..].starts_with('?') {
            let stop = until(at, &['#']);
            component(uri, at + 1, stop, uric, "query")?;
            parts.query = true;
            at = stop;
        }
    }
    if at < end {
        component(uri, at + 1, end, uric, "fragment")?;
        parts.fragment = true;
    }
    Ok(parts)
}

/// The local file of a document URI (Java `Path.of(URI.create(uri))` on Unix).
pub fn file_path(uri: &str) -> Result<PathBuf, String> {
    let parts = parse(uri)?;
    let scheme = parts.scheme.ok_or("Missing scheme")?;
    if !scheme.eq_ignore_ascii_case("file") {
        return Err(format!("Provider \"{scheme}\" not installed"));
    }
    if parts.opaque {
        return Err("URI is not hierarchical".into());
    }
    for (present, part) in [
        (parts.authority, "an authority"),
        (parts.fragment, "a fragment"),
        (parts.query, "a query"),
    ] {
        if present {
            return Err(format!("URI has {part} component"));
        }
    }
    // The literal `file:///` form is read byte by byte; any other spelling goes through
    // `java.io.File`, which decodes UTF-8 text first.
    let bytewise = uri.starts_with("file:///");
    let mut decoded = Vec::new();
    let bytes = parts.path.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'%' {
            // `parse` has checked both hexadecimal digits.
            let octet = u8::from_str_radix(&parts.path[at + 1..at + 3], 16).unwrap();
            if octet == 0 && bytewise {
                return Err("Nul character not allowed".into());
            }
            decoded.push(octet);
            at += 3;
        } else if bytewise && !bytes[at].is_ascii() {
            return Err("Bad escape".into());
        } else {
            decoded.push(bytes[at]);
            at += 1;
        }
    }
    if !bytewise {
        let text = String::from_utf8_lossy(&decoded).into_owned();
        if text.contains('\0') {
            return Err(format!("Nul character not allowed: {text}"));
        }
        decoded = text.into_bytes();
    }
    let path = local(decoded)?;
    // An import is resolved next to its document, so the root itself is not one.
    if unlaxer_generator::modules::normalize(&path)?
        .parent()
        .is_none()
    {
        return Err(NO_FILE.into());
    }
    Ok(path)
}
#[cfg(unix)]
fn local(bytes: Vec<u8>) -> Result<PathBuf, String> {
    use std::os::unix::ffi::OsStringExt;
    Ok(PathBuf::from(std::ffi::OsString::from_vec(bytes)))
}
/// Drive letters and UNC hosts follow other rules, and no such host has verified them.
#[cfg(not(unix))]
fn local(_: Vec<u8>) -> Result<PathBuf, String> {
    Err("native file URIs are supported on Unix only; use the Java server".into())
}
