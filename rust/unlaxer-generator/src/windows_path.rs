//! Java's `WindowsPath` on plain text, so that every host can test the rules that only a
//! Windows build uses (#1116). Nothing here touches a file system.

const SLASH: [char; 2] = ['\\', '/'];

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Absolute,
    Unc,
    /// `\name`: the drive or share comes from the base.
    DirectoryRelative,
    /// `C:name`: the directory would come from the state of the process.
    DriveRelative,
    Relative,
}

struct Parsed {
    kind: Kind,
    root: String,
    names: Vec<String>,
}

fn fail(reason: &str, index: usize, input: &str) -> String {
    format!("{reason} at index {index}: {input}")
}
fn reserved(c: char) -> bool {
    c < ' ' || "<>:\"|?*".contains(c)
}
fn units(text: &str) -> usize {
    text.encode_utf16().count()
}

/// JDK `WindowsPathParser.parse`. The long path prefix (`\\?\`) that newer JDKs strip is refused,
/// as in JDK 21.
fn parse(input: &str) -> Result<Parsed, String> {
    let bytes = input.as_bytes();
    let slash = |at: usize| matches!(bytes.get(at), Some(b'\\' | b'/'));
    let (kind, root, rest) = if slash(0) && slash(1) {
        let mut at = 0;
        let mut part = |what: &str| {
            at += input[at..].len() - input[at..].trim_start_matches(SLASH).len();
            let end = input[at..].find(SLASH).map_or(input.len(), |end| at + end);
            let name = &input[at..end];
            if let Some((i, c)) = name.char_indices().find(|&(_, c)| reserved(c)) {
                let index = units(&input[..at + i]);
                return Err(fail(
                    &format!("Illegal character [{c}] in path"),
                    index,
                    input,
                ));
            }
            if name.is_empty() {
                return Err(format!("UNC path is missing {what}: {input}"));
            }
            at = end;
            Ok(name)
        };
        let host = part("hostname")?;
        let share = part("sharename")?;
        (Kind::Unc, format!("\\\\{host}\\{share}\\"), at)
    } else if bytes.first().is_some_and(u8::is_ascii_alphabetic) && bytes.get(1) == Some(&b':') {
        if slash(2) {
            (Kind::Absolute, format!("{}\\", &input[..2]), 3)
        } else {
            (Kind::DriveRelative, input[..2].to_owned(), 2)
        }
    } else if slash(0) {
        (Kind::DirectoryRelative, "\\".to_owned(), 0)
    } else {
        (Kind::Relative, String::new(), 0)
    };
    // Java reports the index in its own buffer: the normalized root, then the rest as written.
    let mut index = units(&root);
    let mut last = '\0';
    for c in input[rest..].chars() {
        if SLASH.contains(&c) {
            if last == ' ' {
                break;
            }
        } else if reserved(c) {
            return Err(fail(&format!("Illegal char <{c}>"), index, input));
        }
        // A separator does not replace the last name character, but a checked one is never ' '.
        last = c;
        index += c.len_utf16();
    }
    if last == ' ' {
        return Err(fail("Trailing char < >", index - 1, input));
    }
    let names = input[rest..].split(SLASH).filter(|name| !name.is_empty());
    Ok(Parsed {
        kind,
        root,
        names: names.map(str::to_owned).collect(),
    })
}

fn join(root: &str, names: Vec<String>) -> String {
    let mut result: Vec<String> = Vec::new();
    for name in names {
        match name.as_str() {
            "." => {}
            ".." => {
                result.pop();
            }
            _ => result.push(name),
        }
    }
    format!("{root}{}", result.join("\\"))
}

/// `reference` next to the files of the absolute directory `base` (Java `base.resolve(reference)
/// .normalize()`), or None where only the current directory of another drive could complete it.
pub fn resolve(base: &str, reference: &str) -> Result<Option<String>, String> {
    let target = parse(reference)?;
    if matches!(target.kind, Kind::Absolute | Kind::Unc) {
        return Ok(Some(join(&target.root, target.names)));
    }
    let Parsed { root, names, .. } = parse(base)?;
    let drive = root.trim_end_matches('\\');
    Ok(match target.kind {
        Kind::DirectoryRelative => Some(join(&root, target.names)),
        Kind::DriveRelative if !drive.eq_ignore_ascii_case(&target.root) => None,
        _ => Some(join(&root, [names, target.names].concat())),
    })
}

/// The absolute path of a document, or None for a root or a drive-relative path. `current` is
/// the current directory; only its drive or share is used, for `\name`.
pub fn document(current: &str, path: &str) -> Result<Option<String>, String> {
    let Parsed { kind, root, names } = parse(path)?;
    let root = match kind {
        Kind::Absolute | Kind::Unc => root,
        Kind::DirectoryRelative => parse(current)?.root,
        Kind::DriveRelative | Kind::Relative => return Ok(None),
    };
    let path = join(&root, names);
    Ok((path.len() > root.len()).then_some(path))
}

/// Java `base.relativize(path)` of absolute paths: only under one drive or share.
pub fn same_root(base: &str, path: &str) -> Result<(), String> {
    let (base, path) = (parse(base)?, parse(path)?);
    if base.kind != path.kind {
        return Err("'other' is different type of Path".into());
    }
    if identity(&base.root) != identity(&path.root) {
        return Err("'other' has different root".into());
    }
    Ok(())
}

/// Whether even a stat of `path` may reach a device or named pipe instead of a file, as Java's
/// `PortableDiskReader.windowsDevice`.
pub fn device(path: &str) -> bool {
    let mut start = path.chars();
    let separator = |c: Option<char>| c.is_some_and(|c| SLASH.contains(&c));
    let root = separator(start.next())
        && separator(start.next())
        && matches!(start.next(), Some('.' | '?'))
        && separator(start.next());
    let name = path.rsplit(SLASH).next().unwrap_or_default();
    let stem = name.split(['.', ':']).next().unwrap_or_default();
    let stem = stem.trim_end_matches(' ').to_ascii_uppercase();
    let numbered = ["COM", "LPT"].iter().any(|port| {
        stem.strip_prefix(port)
            .is_some_and(|n| n.chars().count() == 1 && n.contains(|c| "0123456789¹²³".contains(c)))
    });
    let named = ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"].contains(&stem.as_str());
    root || numbered || named
}

/// Paths are equal if their UTF-16 units are, after Java's `Character.toUpperCase(char)`.
pub fn identity(path: &str) -> String {
    path.chars()
        .map(|c| {
            let mut upper = c.to_uppercase();
            match (c, upper.next(), upper.next()) {
                // The simple mapping of these letters is their title case.
                ('\u{1f80}'..='\u{1faf}', _, Some(_)) => char::from_u32(u32::from(c) | 8).unwrap(),
                ('\u{1fb3}' | '\u{1fc3}' | '\u{1ff3}', _, _) => {
                    char::from_u32(u32::from(c) + 9).unwrap()
                }
                (_, Some(upper), None) if c.len_utf16() == 1 => upper,
                _ => c,
            }
        })
        .collect()
}

/// Java `URI.getHost`: the host of a server-based authority without brackets, and what follows.
pub fn host(authority: &str) -> Option<(&str, &str)> {
    let end = authority.find(':').unwrap_or(authority.len());
    let (name, port) = authority.split_at(end);
    let labels: Vec<&str> = name.strip_suffix('.').unwrap_or(name).split('.').collect();
    let octet = |label: &&str| {
        let digits = label.trim_start_matches('0');
        !label.is_empty() && digits.len() <= 3 && digits.parse().unwrap_or(0) <= 255
    };
    let numeric = !name.ends_with('.')
        && name.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        && labels.len() == 4
        && labels.iter().all(octet);
    let label = |label: &&str| {
        !label.is_empty()
            && label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            && !label.starts_with('-')
            && !label.ends_with('-')
    };
    let top = labels.last()?;
    let named = labels.iter().all(label)
        && (labels.len() == 1 || top.starts_with(|c: char| c.is_ascii_alphabetic()));
    let digits = port.strip_prefix(':').unwrap_or_default();
    let port_valid = digits.is_empty()
        || digits.bytes().all(|b| b.is_ascii_digit()) && digits.parse::<i32>().is_ok();
    ((numeric || named) && port_valid).then_some((name, digits))
}

/// Java `Path.toUri` of an absolute path that is not a directory: other than on Unix, visible
/// non-ASCII characters stay as they are.
pub fn uri(path: &str) -> String {
    let text = path.replace('\\', "/");
    let (host, path) = match text.strip_prefix("//") {
        None => (Some(""), format!("/{text}")),
        Some(rest) => {
            let (name, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
            match host(name) {
                Some((name, "")) => (Some(name), path.to_owned()),
                // Not a host name: the whole path stays in the path component.
                _ => (None, format!("//{text}")),
            }
        }
    };
    let mut uri = host.map_or("file:".to_owned(), |host| format!("file://{host}"));
    for c in path.chars() {
        let plain = c.is_ascii_alphanumeric() || "/-_.!~*'():@&=+$,;".contains(c);
        if plain || visible(c) {
            uri.push(c);
        } else {
            for byte in c.encode_utf8(&mut [0; 4]).bytes() {
                uri.push_str(&format!("%{byte:02X}"));
            }
        }
    }
    uri
}

/// Unescaped non-ASCII is legal in a Java URI unless it is a space or control character.
pub fn visible(c: char) -> bool {
    u32::from(c) > 0x80
        && !matches!(c, '\u{7f}'..='\u{a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}' |
            '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}')
}

#[cfg(test)]
mod tests {
    #[test]
    fn devices_follow_the_shared_table() {
        let rows = include_str!("../../../spec-corpus/windows-device-paths.tsv").lines();
        let rows: Vec<_> = rows.filter(|row| !row.starts_with('#')).collect();
        assert!(rows.len() >= 25);
        for row in rows {
            let (path, device) = row.split_once('\t').unwrap();
            assert_eq!(super::device(path).to_string(), device, "{path}");
        }
    }
}
