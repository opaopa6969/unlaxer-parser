//! Document URIs, as Java's `URI.create` and `Path.of(URI)` read them. Only a local file URI
//! names a path; nothing is opened here, and no other provider is consulted.
use std::path::PathBuf;
use unlaxer_generator::windows_path::visible;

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
    authority: Option<&'a str>,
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
                parts.authority = Some(&uri[at..stop]);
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

/// The local file of a document URI (Java `Path.of(URI.create(uri))` on the same system).
pub fn file_path(uri: &str) -> Result<PathBuf, String> {
    let parts = hierarchical(uri)?;
    #[cfg(windows)]
    {
        let current = std::env::current_dir().map_err(|error| error.to_string())?;
        windows(&parts, &current.to_string_lossy()).map(PathBuf::from)
    }
    #[cfg(not(windows))]
    unix(uri, &parts)
}

fn hierarchical(uri: &str) -> Result<Parts<'_>, String> {
    let parts = parse(uri)?;
    let scheme = parts.scheme.ok_or("Missing scheme")?;
    if !scheme.eq_ignore_ascii_case("file") {
        return Err(format!("Provider \"{scheme}\" not installed"));
    }
    if parts.opaque {
        return Err("URI is not hierarchical".into());
    }
    Ok(parts)
}

/// The octets of a path. `parse` has checked both hexadecimal digits of every escape.
fn octets(path: &str) -> impl Iterator<Item = (u8, bool)> + '_ {
    let mut bytes = path.bytes();
    std::iter::from_fn(move || {
        let byte = bytes.next()?;
        if byte != b'%' {
            return Some((byte, false));
        }
        let digit = |byte: u8| char::from(byte).to_digit(16).unwrap() as u8;
        Some(((digit(bytes.next()?) << 4) | digit(bytes.next()?), true))
    })
}
/// Java `URI.getPath`.
fn text(path: &str) -> String {
    let octets: Vec<u8> = octets(path).map(|(octet, _)| octet).collect();
    String::from_utf8_lossy(&octets).into_owned()
}

#[cfg(not(windows))]
fn unix(uri: &str, parts: &Parts<'_>) -> Result<PathBuf, String> {
    for (present, part) in [
        (parts.authority.is_some(), "an authority"),
        (parts.fragment, "a fragment"),
        (parts.query, "a query"),
    ] {
        if present {
            return Err(format!("URI has {part} component"));
        }
    }
    // The literal `file:///` form is read byte by byte; any other spelling goes through
    // `java.io.File`, which decodes UTF-8 text first.
    let decoded = if uri.starts_with("file:///") {
        let read = |(octet, escaped): (u8, bool)| match octet {
            0 if escaped => Err("Nul character not allowed"),
            _ if !escaped && !octet.is_ascii() => Err("Bad escape"),
            _ => Ok(octet),
        };
        octets(parts.path).map(read).collect::<Result<_, _>>()?
    } else {
        let text = text(parts.path);
        if text.contains('\0') {
            return Err(format!("Nul character not allowed: {text}"));
        }
        text.into_bytes()
    };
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
#[cfg(not(any(unix, windows)))]
fn local(_: Vec<u8>) -> Result<PathBuf, String> {
    Err("native file URIs are supported on Unix and Windows only; use the Java server".into())
}

/// JDK `WindowsUriSupport.fromUri`, then the absolute, normalized path. A path that only a
/// current directory could complete (`C:name`) is refused; IPv6 hosts are not read.
#[cfg(any(windows, test))]
fn windows(parts: &Parts<'_>, current: &str) -> Result<String, String> {
    use unlaxer_generator::windows_path;
    for (present, part) in [(parts.fragment, "a fragment"), (parts.query, "a query")] {
        if present {
            return Err(format!("URI has {part} component"));
        }
    }
    if parts.path.is_empty() {
        return Err("URI path component is empty".into());
    }
    let mut path = text(parts.path);
    if let Some(authority) = parts.authority {
        if authority.contains(['[', ']']) {
            return Err("URI has an authority component".into());
        }
        let (user, server) = match authority.split_once('@') {
            Some((_, server)) => (true, server),
            None => (false, authority),
        };
        path = match windows_path::host(server) {
            None => return Err("URI authority component has undefined host".into()),
            Some(_) if user => return Err("URI authority component has user-info".into()),
            Some((host, "")) => format!("\\\\{host}{path}"),
            Some(_) => return Err("URI authority component has port number".into()),
        };
    } else if path.encode_utf16().nth(2) == Some(u16::from(b':')) {
        path.remove(0);
    }
    windows_path::document(current, &path)?.ok_or_else(|| NO_FILE.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use unlaxer_generator::windows_path;

    fn document(uri: &str) -> Result<String, String> {
        windows(&hierarchical(uri)?, "W:\\work\\here")
    }
    /// What an import of an open or absent module does, without an editor or a file system.
    /// No module of the table exists on disk.
    fn import(main: &str, reference: &str, buffer: Option<&str>) -> Result<String, String> {
        if reference.starts_with("pkg:") {
            return Err(
                "E-PACKAGE: missing lock; run unlaxer deps resolve --manifest ubnf.json".into(),
            );
        }
        let (folder, _) = main.rsplit_once('\\').unwrap();
        let folder = format!("{folder}\\");
        let target = windows_path::resolve(&folder, reference)?.ok_or_else(|| {
            format!("E-PACKAGE: import depends on a current directory: {reference}")
        })?;
        let same = |other: &str| windows_path::identity(other) == windows_path::identity(&target);
        if same(main) {
            return Err(format!("E-MODULE: cyclic import: {target}"));
        }
        windows_path::same_root(&folder, &target)?;
        if !buffer.is_some_and(|buffer| same(&document(buffer).unwrap())) {
            return Err(if windows_path::device(&target) {
                "E-MODULE: local import is not a regular file".into()
            } else {
                target
            });
        }
        Ok(windows_path::uri(&target))
    }

    #[test]
    fn windows_documents_and_imports_follow_the_authored_table_on_every_host() {
        let fixture: serde_json::Value = serde_json::from_str(include_str!(
            "../../../spec-corpus/ubnf-authoring-lsp/input-boundaries.json"
        ))
        .unwrap();
        let cases = fixture["windows"]["cases"].as_array().unwrap();
        assert!(cases.len() >= 70, "{}", cases.len());
        let drive = |text: &str| text.replace("{DRIVE}", "W:");
        for case in cases {
            let reference = case["import"].as_str().unwrap_or("m.ubnf");
            let actual = document(case["uri"].as_str().unwrap()).and_then(|main| {
                import(
                    &main,
                    reference,
                    case["buffer"].as_str().map(drive).as_deref(),
                )
                .map_err(|error| format!("import m: {error}"))
            });
            let expected = match case["error"].as_str() {
                Some(error) => Err(error.to_owned()),
                None => Ok(drive(case["module"].as_str().unwrap())),
            };
            assert_eq!(actual, expected, "{case}");
        }
    }
}
