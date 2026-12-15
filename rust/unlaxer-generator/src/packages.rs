//! Explicit artifact resolution and read-only pinned module loading. No runtime dependencies.
use serde_json::{json, Map, Value as OutputValue};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use value::{Object, Value};

pub(crate) mod java_uri;
mod json;
mod text;
mod value;

#[cfg(not(target_arch = "wasm32"))]
pub(crate) use json::credential_fields;

const MAX_BYTES: usize = 8 * 1024 * 1024;
// Share the package graph budget; individual pinned artifacts still have their 8 MiB limit.
const MAX_LOCAL_BYTES: usize = 64 * 1024 * 1024;
const NOT_REGULAR: &str = "E-MODULE: local import is not a regular file";
const TOO_LARGE: &str = "E-MODULE: local import exceeds 64 MiB";
const NO_DISK: &str = if cfg!(target_arch = "aarch64") {
    "native disk reader is unavailable for unsupported-aarch64"
} else {
    "native disk reader is unavailable for unsupported-amd64"
};

pub(crate) fn read_local_source(path: &Path) -> Result<String, String> {
    read_local_with(path, open_local)
}

/// An opened local source and the type/size seen by fstat on that same handle.
struct OpenedLocal<R> {
    reader: R,
    regular: bool,
    len: u64,
}

fn open_local(path: &Path) -> std::io::Result<OpenedLocal<std::fs::File>> {
    open_local_after(path, || Ok(()))
}

// 差替えテストは open と fstat の間でも同じ handle の検査を確認する。
fn open_local_after(
    path: &Path,
    after_open: impl FnOnce() -> std::io::Result<()>,
) -> std::io::Result<OpenedLocal<std::fs::File>> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    // A path replaced by a FIFO after the stat must not block in open(2). O_NONBLOCK
    // does not change reads of regular files; anything else is rejected below.
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::custom_flags(&mut options, libc::O_NONBLOCK);
    let file = options.open(path)?;
    after_open()?;
    let metadata = file.metadata()?;
    Ok(OpenedLocal {
        regular: metadata.is_file(),
        len: metadata.len(),
        reader: file,
    })
}

fn read_local_with<R: Read>(
    path: &Path,
    open: impl FnOnce(&Path) -> std::io::Result<OpenedLocal<R>>,
) -> Result<String, String> {
    let bytes = read_source_with(
        path,
        MAX_LOCAL_BYTES,
        NOT_REGULAR,
        TOO_LARGE,
        |e| {
            // NIO は EPERM に理由を残し、EEXIST は path のみを返す。
            #[cfg(unix)]
            match e.raw_os_error() {
                Some(libc::EPERM) => return format!("{}: Operation not permitted", path.display()),
                Some(libc::EEXIST) => return path.display().to_string(),
                _ => {}
            }
            crate::input::io_message(path, e)
        },
        open,
    )?;
    String::from_utf8(bytes).map_err(|error| crate::input::utf8_message(error, false))
}

fn read_source_with<R: Read>(
    path: &Path,
    limit: usize,
    not_regular: &str,
    too_large: &str,
    io_error: impl Fn(std::io::Error) -> String,
    open: impl FnOnce(&Path) -> std::io::Result<OpenedLocal<R>>,
) -> Result<Vec<u8>, String> {
    // Reject by path first so the usual devices/FIFOs are never opened at all.
    let metadata = std::fs::metadata(path).map_err(&io_error)?;
    if !metadata.is_file() {
        return Err(not_regular.into());
    }
    if metadata.len() > limit as u64 {
        return Err(too_large.into());
    }
    // Re-check the opened handle, then bound growth after the fstat to limit + 1.
    let opened = open(path).map_err(|e| {
        // Sockets can fail during open; normalize a visible non-file replacement.
        if std::fs::metadata(path).is_ok_and(|m| !m.is_file()) {
            not_regular.to_owned()
        } else {
            io_error(e)
        }
    })?;
    if !opened.regular {
        return Err(not_regular.into());
    }
    if opened.len > limit as u64 {
        return Err(too_large.into());
    }
    let mut bytes = Vec::new();
    opened
        .reader
        .take((limit + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(io_error)?;
    if bytes.len() > limit {
        return Err(too_large.into());
    }
    Ok(bytes)
}

fn read_document(path: &Path, subject: &str) -> Result<Vec<u8>, String> {
    read_document_with(path, subject, open_local)
}

fn read_document_with<R: Read>(
    path: &Path,
    subject: &str,
    open: impl FnOnce(&Path) -> std::io::Result<OpenedLocal<R>>,
) -> Result<Vec<u8>, String> {
    read_source_with(
        path,
        MAX_BYTES,
        &error(format!("{subject} is not a regular file")),
        &error(format!("{subject} exceeds 8 MiB")),
        |e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                error(format!(
                    "missing {subject}; run unlaxer deps resolve --manifest ubnf.json"
                ))
            } else {
                error(format!("cannot read {subject}"))
            }
        },
        open,
    )
}

const STANDARD: &[u8] =
    include_bytes!("../../../unlaxer-dsl/src/main/resources/ubnf-packages/std-layout-1.0.0.json");
fn error(message: impl std::fmt::Display) -> String {
    format!("E-PACKAGE: {message}")
}
fn object<'a>(value: &'a Value, name: &str) -> Result<&'a Object, String> {
    value
        .as_object()
        .ok_or_else(|| error(format!("expected object: {name}")))
}
fn string<'a>(value: &'a Value, name: &str) -> Result<&'a str, String> {
    value[name]
        .as_str()
        .ok_or_else(|| error(format!("expected string: {name}")))
}
fn versioned(value: &Value) -> Result<(), String> {
    if !matches!(&value["schemaVersion"], Value::Number(number) if number.as_str() == "1") {
        return Err(error("unsupported schemaVersion"));
    }
    Ok(())
}
fn id(value: &str) -> Result<(), String> {
    if value.split('/').any(|part| {
        part.is_empty()
            || !part.as_bytes()[0].is_ascii_alphabetic()
            || !part
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
    }) {
        return Err(error("invalid package ID"));
    }
    Ok(())
}
fn version(value: &str) -> Result<(), String> {
    let (number, suffix) = value
        .split_once('-')
        .map_or((value, None), |(a, b)| (a, Some(b)));
    if number.split('.').count() != 3
        || number
            .split('.')
            .any(|v| v.is_empty() || !v.bytes().all(|c| c.is_ascii_digit()))
        || suffix.is_some_and(|s| {
            s.is_empty()
                || !s
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b".-".contains(&c))
        })
    {
        return Err(error("exact package version required"));
    }
    Ok(())
}
fn file(value: &str) -> Result<(), String> {
    if value.is_empty()
        || value.chars().any(char::is_control)
        || value.contains(['\\', ':'])
        || value.starts_with('/')
    {
        return Err(error("invalid package file path"));
    }
    if value.split('/').any(|v| matches!(v, "" | "." | "..")) {
        return Err(error("package file path escapes boundary"));
    }
    Ok(())
}
fn parse(bytes: &[u8]) -> Result<Value, String> {
    parse_document(bytes, false)
}
fn parse_document(bytes: &[u8], artifact: bool) -> Result<Value, String> {
    if bytes.len() > MAX_BYTES {
        return Err(error("artifact exceeds 8 MiB"));
    }
    let value = json::parse(bytes, artifact)?;
    object(&value, "document")?;
    Ok(value)
}
fn dependencies(value: &Value) -> Result<(), String> {
    for (name, dependency) in object(value, "dependencies")? {
        id(name.ascii_candidate())?;
        object(dependency, "dependency")?;
        version(string(dependency, "version")?)?;
        if !dependency["source"].is_string() {
            return Err(error("expected string: source"));
        }
    }
    Ok(())
}
fn artifact(bytes: &[u8]) -> Result<Value, String> {
    if bytes.len() > MAX_BYTES {
        return Err(error("artifact exceeds 8 MiB"));
    }
    // Match Java's strict decoder before JSON parsing. Cached callers verify the
    // raw hash first; do not decode in the reader or change manifest/lock parsing.
    std::str::from_utf8(bytes).map_err(|_| error("invalid UTF-8 artifact"))?;
    let value = parse_document(bytes, true)?;
    versioned(&value)?;
    id(string(&value, "id")?)?;
    version(string(&value, "version")?)?;
    let files = object(&value["files"], "files")?;
    if files.is_empty() || files.len() > 128 {
        return Err(error("package requires 1..128 files"));
    }
    for (name, content) in files {
        name.validate_file()?;
        if !content.is_string() {
            return Err(error("package file must contain source text"));
        }
    }
    let entry = value["entry"]
        .as_text()
        .ok_or_else(|| error("expected string: entry"))?;
    entry.validate_file()?;
    if !entry.ends_with_ubnf() || !files.contains_text(entry) {
        return Err(error("missing UBNF package entry"));
    }
    dependencies(&value["dependencies"])?;
    Ok(value)
}
fn references(value: &Value) -> Result<Value, String> {
    let mut result = Vec::new();
    for (name, dependency) in object(value, "dependencies")? {
        result.push((
            name.clone(),
            Value::String(string(dependency, "version")?.into()),
        ));
    }
    Ok(Value::Object(Object::from_entries(result)))
}
// Only validated string references cross into the output JSON tree. Input
// numbers/metadata are never re-encoded; cached artifacts retain their raw bytes.
fn output_references(value: &Value) -> Result<OutputValue, String> {
    let mut result = Map::new();
    for (name, dependency) in object(value, "dependencies")? {
        result.insert(
            name.ascii_candidate().to_owned(),
            string(dependency, "version")?.into(),
        );
    }
    Ok(OutputValue::Object(result))
}
fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn read_bytes<R: Read>(
    path: &Path,
    cached: bool,
    open: impl FnOnce(&Path) -> std::io::Result<OpenedLocal<R>>,
) -> Result<Vec<u8>, String> {
    // Preserve the Java cache diagnostic; explicit local sources keep the existing Rust
    // local wording, since a missing source cannot be fixed by running deps resolve again.
    let (missing, not_regular, unreadable) = if cached {
        let missing = error("missing artifact; run unlaxer deps resolve --manifest ubnf.json");
        (missing.clone(), missing, error("cannot read artifact"))
    } else {
        (
            error("missing local artifact"),
            error("artifact is not a regular file"),
            error("cannot read local artifact"),
        )
    };
    read_source_with(
        path,
        MAX_BYTES,
        &not_regular,
        &error("artifact exceeds 8 MiB"),
        |e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                missing.clone()
            } else {
                unreadable.clone()
            }
        },
        open,
    )
}
/// This command explicitly updates the dependency snapshot. Parsing never calls it.
pub fn resolve(manifest: &Path) -> Result<OutputValue, String> {
    // Match Java's absolute, lexical manifest base without following symlinks.
    let manifest = if manifest.is_absolute() {
        manifest.to_owned()
    } else {
        std::env::current_dir()
            .map_err(|_| error("cannot read manifest"))?
            .join(manifest)
    };
    let manifest = normalize(&manifest);
    let directory = manifest.parent().unwrap_or_else(|| Path::new("."));
    let configuration = parse(&read_document(&manifest, "manifest")?)?;
    versioned(&configuration)?;
    let roots = &configuration["dependencies"];
    dependencies(roots)?;
    let mut packages = Map::new();
    let mut blobs = BTreeMap::new();
    for (name, dependency) in object(roots, "dependencies")? {
        resolve_one(
            name.ascii_candidate(),
            dependency,
            directory,
            &mut packages,
            &mut blobs,
            &mut BTreeSet::new(),
            false,
        )?;
    }
    if packages.len() > 128 || blobs.values().map(Vec::len).sum::<usize>() > MAX_LOCAL_BYTES {
        return Err(error("package graph exceeds cache limits"));
    }
    let lock = json!({"schemaVersion":1,"roots":output_references(roots)?,"packages":packages});
    let cache = directory.join(".ubnf-cache/packages");
    std::fs::create_dir_all(&cache).map_err(|_| error("cannot create package cache"))?;
    for (sha, bytes) in blobs {
        write(&cache.join(format!("{sha}.json")), &bytes)?;
    }
    let text = format!(
        "{}\n",
        serde_json::to_string(&lock).map_err(|_| error("cannot encode lock"))?
    );
    write(&directory.join("ubnf.lock.json"), text.as_bytes())?;
    Ok(lock)
}
fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    use std::io::Write;
    let directory = path.parent().unwrap();
    let mut temporary = None;
    for index in 0..64 {
        let candidate = directory.join(format!(".ubnf-{}-{index}.tmp", std::process::id()));
        match std::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&candidate)
        {
            Ok(mut stream) => {
                if stream.write_all(bytes).is_err() {
                    let _ = std::fs::remove_file(&candidate);
                    return Err(error("cannot write package snapshot"));
                }
                temporary = Some(candidate);
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(_) => return Err(error("cannot create package snapshot")),
        }
    }
    let temporary = temporary.ok_or_else(|| error("cannot allocate package snapshot"))?;
    let result =
        std::fs::rename(&temporary, path).map_err(|_| error("cannot replace package snapshot"));
    if result.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    result
}
fn resolve_one(
    name: &str,
    dependency: &Value,
    directory: &Path,
    packages: &mut Map<String, OutputValue>,
    blobs: &mut BTreeMap<String, Vec<u8>>,
    visiting: &mut BTreeSet<String>,
    remote: bool,
) -> Result<(), String> {
    if !visiting.insert(name.into()) {
        return Err(error(format!("cyclic package dependency: {name}")));
    }
    if visiting.len() > 64 {
        return Err(error("package dependency depth exceeds 64"));
    }
    if !packages.contains_key(name) && packages.len() >= 128 {
        return Err(error("package count exceeds 128"));
    }
    let source_text = dependency["source"]
        .as_text()
        .ok_or_else(|| error("expected string: source"))?;
    let source = match source_text.as_str() {
        Some(source) => source,
        None => {
            return crate::package_fetch::reject_unencodable(&source_text.https_origin()?)
                .map(|_| ())
        }
    };
    let builtin: Option<&[u8]> = match source {
        "builtin:std/layout@1.0.0" => Some(STANDARD),
        "builtin:lang/java@0.1.0" => Some(include_bytes!(
            "../../../unlaxer-dsl/src/main/resources/ubnf-packages/lang-java-0.1.0.json"
        )),
        "builtin:lang/typescript@0.1.0" => Some(include_bytes!(
            "../../../unlaxer-dsl/src/main/resources/ubnf-packages/lang-typescript-0.1.0.json"
        )),
        "builtin:lang/rust@0.1.0" => Some(include_bytes!(
            "../../../unlaxer-dsl/src/main/resources/ubnf-packages/lang-rust-0.1.0.json"
        )),
        _ => None,
    };
    let (bytes, child_directory) = if let Some(bytes) = builtin {
        (bytes.to_vec(), directory.to_owned())
    } else if let Some(relative) = source.strip_prefix("local:") {
        if remote {
            return Err(error("remote artifact cannot use local dependencies"));
        }
        // Validate before normalization: even a component removed by ".." may contain NUL.
        if relative.contains('\0') {
            return Err(error("cannot read local artifact"));
        }
        let path = normalize(&directory.join(relative));
        (
            read_bytes(&path, false, open_local)?,
            path.parent().unwrap().to_owned(),
        )
    } else if source.starts_with("https:") {
        (crate::package_fetch::fetch(source)?, directory.to_owned())
    } else {
        return Err(error(
            "unsupported artifact source; use HTTPS, local: or builtin:",
        ));
    };
    let value = artifact(&bytes)?;
    if string(&value, "id")? != name || string(&value, "version")? != string(dependency, "version")?
    {
        return Err(error(format!("package name/version mismatch: {name}")));
    }
    let sha = hash(&bytes);
    let pinned = json!({"id":name,"version":string(&value,"version")?,"sha256":sha,"dependencies":output_references(&value["dependencies"])?});
    if let Some(previous) = packages.get(name) {
        if previous != &pinned {
            return Err(error(format!("conflicting package identity: {name}")));
        }
    } else {
        if blobs.values().map(Vec::len).sum::<usize>() + bytes.len() > MAX_LOCAL_BYTES {
            return Err(error("package graph exceeds cache limits"));
        }
        packages.insert(name.into(), pinned);
        blobs.insert(sha, bytes);
        for (name, dependency) in object(&value["dependencies"], "dependencies")? {
            resolve_one(
                name.ascii_candidate(),
                dependency,
                &child_directory,
                packages,
                blobs,
                visiting,
                remote || source.starts_with("https:"),
            )?;
        }
    }
    visiting.remove(name);
    Ok(())
}

fn audit(lock: &Value) -> Result<(), String> {
    let packages = object(&lock["packages"], "packages")?;
    if packages.len() > 128 {
        return Err(error("package count exceeds 128"));
    }
    for (name, pinned) in packages {
        id(name.ascii_candidate())?;
        object(pinned, "locked package")?;
        if name.ascii_candidate() != string(pinned, "id")? {
            return Err(error("locked package ID mismatch"));
        }
        version(string(pinned, "version")?)?;
        let sha = string(pinned, "sha256")?;
        if sha.len() != 64
            || !sha
                .bytes()
                .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
        {
            return Err(error("invalid locked SHA-256"));
        }
        for (name, required) in object(&pinned["dependencies"], "dependencies")? {
            id(name.ascii_candidate())?;
            version(
                required
                    .as_str()
                    .ok_or_else(|| error("invalid locked dependency version"))?,
            )?;
            object(&packages[name.ascii_candidate()], "locked dependency")?;
            if Some(string(&packages[name.ascii_candidate()], "version")?) != required.as_str() {
                return Err(error("locked transitive version mismatch"));
            }
        }
    }
    for (name, required) in object(&lock["roots"], "roots")? {
        object(&packages[name.ascii_candidate()], "locked root")?;
        if Some(string(&packages[name.ascii_candidate()], "version")?) != required.as_str() {
            return Err(error("locked root version mismatch"));
        }
    }
    let mut done = BTreeSet::new();
    for name in packages.keys() {
        audit_node(
            name.ascii_candidate(),
            packages,
            &mut BTreeSet::new(),
            &mut done,
        )?;
    }
    Ok(())
}
fn audit_node(
    name: &str,
    packages: &Object,
    visiting: &mut BTreeSet<String>,
    done: &mut BTreeSet<String>,
) -> Result<(), String> {
    if !visiting.insert(name.into()) {
        return Err(error(format!("cyclic package dependency: {name}")));
    }
    if visiting.len() > 64 {
        return Err(error("package dependency depth exceeds 64"));
    }
    if done.insert(name.into()) {
        for child in object(&packages[name]["dependencies"], "dependencies")?.keys() {
            audit_node(child.ascii_candidate(), packages, visiting, done)?;
        }
    }
    visiting.remove(name);
    Ok(())
}

pub struct Resolver {
    directory: PathBuf,
    virtual_root: PathBuf,
    lock: Option<Value>,
    artifacts: BTreeMap<String, Value>,
    loaded_bytes: usize,
    sources: BTreeMap<PathBuf, String>,
    /// False where the reference reads no file from disk.
    disk: bool,
}
pub(crate) fn normalize(path: &Path) -> PathBuf {
    let mut result = PathBuf::new();
    for component in path.components() {
        match component {
            Component::ParentDir => {
                result.pop();
            }
            Component::CurDir => {}
            value => result.push(value),
        }
    }
    result
}
/// The key under which two spellings are the same path: on Windows, case does not matter.
pub(crate) fn identity_key(path: &Path) -> PathBuf {
    #[cfg(windows)]
    if let Some(text) = path.to_str() {
        return crate::windows_path::identity(text).into();
    }
    path.to_owned()
}

/// Whether two spellings name one directory entry, as case or NFC/NFD variants do on a volume
/// that ignores them (#1116). Symbolic links and hard links are entries of their own.
#[cfg(unix)]
fn same_entry(left: &Path, right: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let entry = |path: &Path| {
        let data = std::fs::symlink_metadata(path).ok()?;
        (data.is_dir() || data.nlink() == 1).then(|| (data.dev(), data.ino()))
    };
    left.components().count() == right.components().count()
        && left
            .ancestors()
            .zip(right.ancestors())
            .all(|(left, right)| {
                left.file_name() == right.file_name()
                    || entry(left).is_some_and(|left| entry(right) == Some(left))
            })
}

impl Resolver {
    pub fn new(grammar: &Path) -> Self {
        // Callers supply absolute paths; fold before taking the parent, including LSP URIs.
        let grammar = normalize(grammar);
        let directory = grammar.parent().unwrap().to_owned();
        Self {
            virtual_root: directory.join(".ubnf-cache/sources"),
            directory,
            lock: None,
            artifacts: BTreeMap::new(),
            loaded_bytes: 0,
            sources: BTreeMap::new(),
            disk: true,
        }
    }
    /// Read-only editor snapshots for local modules. Verified package sources
    /// always take precedence; these buffers never replace manifest/lock/artifacts.
    pub fn with_sources(grammar: &Path, sources: BTreeMap<PathBuf, String>) -> Self {
        Self {
            sources: sources
                .into_iter()
                .map(|(p, s)| (identity_key(&normalize(&p)), s))
                .collect(),
            // Like the Java server, which has no disk reader for Windows (#1116).
            disk: !cfg!(windows),
            ..Self::new(grammar)
        }
    }
    /// The open document at `path`, also if its URI spells the same directory entry otherwise.
    fn buffer(&self, path: &Path) -> Option<&String> {
        let path = normalize(path);
        let exact = self.sources.get(&identity_key(&path));
        #[cfg(unix)]
        let exact = exact.or_else(|| {
            let mut sources = self.sources.iter();
            sources.find_map(|(open, source)| same_entry(open, &path).then_some(source))
        });
        exact
    }
    fn lock(&mut self) -> Result<&Value, String> {
        if self.lock.is_none() {
            if !self.disk {
                return Err(error("cannot read lock"));
            }
            // Lock I/O first (including missing lock), then manifest validation, then lock JSON.
            let bytes = read_document(&self.directory.join("ubnf.lock.json"), "lock")?;
            let configuration = read_document(&self.directory.join("ubnf.json"), "manifest")?;
            let configuration = parse(&configuration)?;
            versioned(&configuration)?;
            dependencies(&configuration["dependencies"])?;
            let lock = parse(&bytes)?;
            versioned(&lock)?;
            object(&lock["roots"], "roots")?;
            if lock["roots"] != references(&configuration["dependencies"])? {
                return Err(error(
                    "stale lock; run unlaxer deps resolve --manifest ubnf.json",
                ));
            }
            audit(&lock)?;
            self.lock = Some(lock);
        }
        Ok(self.lock.as_ref().unwrap())
    }
    fn pinned(&mut self, name: &str) -> Result<Value, String> {
        let value = self.lock()?["packages"][name].clone();
        object(&value, "locked package")?;
        if string(&value, "id")? != name {
            return Err(error("locked package ID mismatch"));
        }
        version(string(&value, "version")?)?;
        let sha = string(&value, "sha256")?;
        if sha.len() != 64
            || !sha
                .bytes()
                .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
        {
            return Err(error("invalid locked SHA-256"));
        }
        Ok(value)
    }
    fn loaded(&mut self, name: &str) -> Result<Value, String> {
        if let Some(value) = self.artifacts.get(name) {
            return Ok(value.clone());
        }
        let pinned = self.pinned(name)?;
        let path = self.directory.join(format!(
            ".ubnf-cache/packages/{}.json",
            string(&pinned, "sha256")?
        ));
        let bytes = read_bytes(&path, true, open_local)?;
        self.loaded_bytes += bytes.len();
        if self.loaded_bytes > MAX_LOCAL_BYTES {
            return Err(error("package graph exceeds cache limits"));
        }
        if hash(&bytes) != string(&pinned, "sha256")? {
            return Err(error(format!("artifact hash mismatch: {name}")));
        }
        let value = artifact(&bytes)?;
        if string(&value, "id")? != name
            || string(&value, "version")? != string(&pinned, "version")?
        {
            return Err(error(format!(
                "artifact identity differs from lock: {name}"
            )));
        }
        let actual = references(&value["dependencies"])?;
        if actual != pinned["dependencies"] {
            return Err(error("artifact dependencies differ from lock"));
        }
        for (name, version) in object(&actual, "dependencies")? {
            if version != &self.pinned(name.ascii_candidate())?["version"] {
                return Err(error("locked transitive version mismatch"));
            }
        }
        for name in object(&actual, "dependencies")?.keys() {
            self.loaded(name.ascii_candidate())?;
        }
        // A failed dependency must not leave a parent reusable as verified.
        self.artifacts.insert(name.into(), value.clone());
        Ok(value)
    }
    fn owner(&mut self, path: &Path) -> Result<Option<String>, String> {
        if !identity_key(path).starts_with(identity_key(&self.virtual_root)) {
            return Ok(None);
        }
        let relative: PathBuf = path
            .components()
            .skip(self.virtual_root.components().count())
            .collect();
        let hash = relative
            .components()
            .next()
            .ok_or_else(|| error("invalid package source path"))?
            .as_os_str()
            .to_string_lossy();
        for (name, package) in object(&self.lock()?["packages"], "packages")? {
            if string(package, "sha256")? == hash {
                return Ok(Some(name.ascii_candidate().to_owned()));
            }
        }
        Err(error("unknown package source identity"))
    }
    /// Return only identities whose cached artifact has already passed hash validation.
    pub fn identity(&mut self, path: &Path) -> Result<Option<OutputValue>, String> {
        let Some(name) = self.owner(path)? else {
            return Ok(None);
        };
        self.loaded(&name)?;
        let pinned = self.pinned(&name)?;
        let base = self.virtual_root.join(string(&pinned, "sha256")?);
        let file = path
            .strip_prefix(base)
            .map_err(|_| error("package boundary"))?
            .to_string_lossy()
            .replace('\\', "/");
        self.read_source(path)?;
        Ok(Some(
            json!({"file":file,"id":name,"sha256":string(&pinned,"sha256")?,"version":string(&pinned,"version")?}),
        ))
    }

    pub fn import_path(&mut self, current: &Path, reference: &str) -> Result<PathBuf, String> {
        let owner = self.owner(current)?;
        if let Some(name) = reference.strip_prefix("pkg:") {
            id(name)?;
            let allowed = if let Some(owner) = owner {
                self.pinned(&owner)?["dependencies"].clone()
            } else {
                self.lock()?["roots"].clone()
            };
            if allowed.get(name).is_none() {
                return Err(error(format!("undeclared package dependency: {name}")));
            }
            let value = self.loaded(name)?;
            let pinned = self.pinned(name)?;
            return Ok(self
                .virtual_root
                .join(string(&pinned, "sha256")?)
                .join(value["entry"].as_text().unwrap().path_text()?));
        }
        let directory = current.parent().unwrap();
        #[cfg(windows)]
        let reference = &crate::windows_path::resolve(&directory.to_string_lossy(), reference)?
            .ok_or_else(|| {
                error(format!(
                    "import depends on a current directory: {reference}"
                ))
            })?;
        let target = normalize(&directory.join(reference));
        if let Some(owner) = owner {
            let pinned = self.pinned(&owner)?;
            if !target.starts_with(self.virtual_root.join(string(&pinned, "sha256")?)) {
                return Err(error("relative import escapes package boundary"));
            }
        }
        Ok(target)
    }
    pub fn read(&mut self, path: &Path) -> Result<String, String> {
        self.read_with_errors(path)
            .map_err(|error| error.to_string())
    }

    pub(crate) fn read_with_errors(
        &mut self,
        path: &Path,
    ) -> Result<String, crate::input::FileError> {
        match self.read_source_with_errors(path)? {
            unlaxer_ubnf::source::SourceText::Scalar(text) => Ok(text.into_string()),
            unlaxer_ubnf::source::SourceText::Units(_) => {
                Err(error("package source contains unpaired UTF-16 surrogate").into())
            }
        }
    }

    /// Lossless package body. Callers must preserve non-scalar UTF-16 through
    /// parsing and snapshots; `read` remains the scalar-only compatibility API.
    pub fn read_source(&mut self, path: &Path) -> Result<unlaxer_ubnf::source::SourceText, String> {
        self.read_source_with_errors(path)
            .map_err(|error| error.to_string())
    }

    pub(crate) fn read_source_with_errors(
        &mut self,
        path: &Path,
    ) -> Result<unlaxer_ubnf::source::SourceText, crate::input::FileError> {
        let Some(owner) = self.owner(path)? else {
            if let Some(source) = self.buffer(path) {
                return Ok(source.clone().into());
            }
            if !self.disk {
                return Err(crate::input::FileError::Io(NO_DISK.into()));
            }
            return read_local_source(path)
                .map(Into::into)
                .map_err(crate::input::FileError::Io);
        };
        let value = self.loaded(&owner)?;
        let pinned = self.pinned(&owner)?;
        let base = self.virtual_root.join(string(&pinned, "sha256")?);
        let relative = path
            .strip_prefix(base)
            .map_err(|_| error("package boundary"))?
            .to_string_lossy()
            .replace('\\', "/");
        value["files"][&relative]
            .as_text()
            .map(|text| text.source_text())
            .ok_or_else(|| error(format!("missing package file: {relative}")).into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn package_source_reader_preserves_shared_utf16_units_and_raw_artifacts() {
        for row in include_str!("../../../spec-corpus/package-source-utf16/positions.tsv").lines() {
            if row.starts_with('#') {
                continue;
            }
            let fields: Vec<_> = row.split('\t').collect();
            let units: Vec<u16> = if fields[1] == "-" {
                vec![]
            } else {
                fields[1]
                    .split_whitespace()
                    .map(|v| u16::from_str_radix(v, 16).unwrap())
                    .collect()
            };
            use std::fmt::Write as _;
            let mut encoded = String::with_capacity(units.len() * 6);
            for unit in &units {
                write!(encoded, "\\u{unit:04x}").unwrap();
            }
            let fixture = LocalFixture::new();
            let manifest = fixture.0.join("ubnf.json");
            std::fs::write(&manifest, r#"{"schemaVersion":1,"dependencies":{"std/layout":{"version":"1.0.0","source":"local:artifact.json"}}}"#).unwrap();
            let artifact = format!(
                r#"{{"schemaVersion":1,"id":"std/layout","version":"1.0.0","entry":"layout.ubnf","dependencies":{{}},"files":{{"layout.ubnf":"{encoded}"}}}}"#
            );
            std::fs::write(fixture.0.join("artifact.json"), &artifact).unwrap();
            resolve(&manifest).unwrap();
            let lock_path = fixture.0.join("ubnf.lock.json");
            let lock = std::fs::read(&lock_path).unwrap();
            let cache = fixture.0.join(format!(
                ".ubnf-cache/packages/{}.json",
                hash(artifact.as_bytes())
            ));
            assert_eq!(std::fs::read(&cache).unwrap(), artifact.as_bytes());
            let root = fixture.0.join("root.ubnf");
            let mut resolver = Resolver::new(&root);
            let entry = resolver.import_path(&root, "pkg:std/layout").unwrap();
            let source = resolver.read_source(&entry).unwrap();
            assert_eq!(source.utf16(), units, "{}", fields[0]);
            match String::from_utf16(&units) {
                Ok(text) => assert_eq!(resolver.read(&entry).unwrap(), text),
                Err(_) => assert_eq!(
                    resolver.read(&entry).unwrap_err(),
                    error("package source contains unpaired UTF-16 surrogate")
                ),
            }
            assert_eq!(std::fs::read(&lock_path).unwrap(), lock);
            assert_eq!(std::fs::read(&cache).unwrap(), artifact.as_bytes());
        }
    }

    #[test]
    fn artifact_utf8_fixtures_preserve_hash_and_json_order() {
        let cases: Value = serde_json::from_str(include_str!(
            "../../../spec-corpus/ubnf-authoring-lsp/package-artifact-utf8.json"
        ))
        .unwrap();
        let cases = cases.as_array().unwrap();
        assert_eq!(cases.len(), 29);
        for case in cases {
            let fixture = LocalFixture::new();
            let manifest = fixture.0.join("ubnf.json");
            std::fs::write(&manifest, r#"{"schemaVersion":1,"dependencies":{"std/layout":{"version":"1.0.0","source":"local:artifact.json"}}}"#).unwrap();
            std::fs::write(fixture.0.join("artifact.json"), STANDARD).unwrap();
            let mut lock = resolve(&manifest).unwrap();
            let hex = case["bytesHex"].as_str().unwrap();
            let bytes: Vec<u8> = (0..hex.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
                .collect();
            let (actual, expected) = if case["mode"] == "cache" {
                let digest = hash(if case["hashMismatch"] == true {
                    STANDARD
                } else {
                    &bytes
                });
                lock["packages"]["std/layout"]["sha256"] = digest.clone().into();
                std::fs::write(fixture.0.join("ubnf.lock.json"), lock.to_string()).unwrap();
                std::fs::write(
                    fixture
                        .0
                        .join(format!(".ubnf-cache/packages/{digest}.json")),
                    &bytes,
                )
                .unwrap();
                let root = fixture.0.join("root.ubnf");
                (
                    Resolver::new(&root)
                        .import_path(&root, "pkg:std/layout")
                        .unwrap_err(),
                    &case["loadError"],
                )
            } else {
                std::fs::write(fixture.0.join("artifact.json"), &bytes).unwrap();
                (resolve(&manifest).unwrap_err(), &case["resolveError"])
            };
            assert_eq!(actual, error(expected.as_str().unwrap()), "{}", case["id"]);
        }
        // The pre-existing byte limit still wins even for malformed encoding.
        assert_eq!(
            artifact(&vec![0xff; MAX_BYTES + 1]).unwrap_err(),
            error("artifact exceeds 8 MiB")
        );
    }

    #[cfg(unix)]
    #[test]
    fn file_apis_and_editor_resolver_share_lexical_grammar_base() {
        let fixture = LocalFixture::new();
        let work = fixture.0.join("work");
        std::fs::create_dir_all(work.join("a")).unwrap();
        std::fs::create_dir_all(fixture.0.join("physical/deep")).unwrap();
        std::os::unix::fs::symlink("../../physical/deep", work.join("a/link")).unwrap();
        let source = "grammar Main { @import layout from 'pkg:std/layout' @ubnf: v2 @whitespace: layout.SPACES @root @mapping(Value) Start ::= 'a'; }\n";
        std::fs::write(work.join("g.ubnf"), source).unwrap();
        std::fs::write(fixture.0.join("g.ubnf"), "grammar Physical { token HOST = com.example.NonportableParser; @root Start ::= HOST; }").unwrap();
        std::fs::write(work.join("ubnf.json"), r#"{"schemaVersion":1,"dependencies":{"std/layout":{"version":"1.0.0","source":"builtin:std/layout@1.0.0"}}}"#).unwrap();
        resolve(&work.join("ubnf.json")).unwrap();
        std::fs::create_dir(work.join("alias")).unwrap();
        std::os::unix::fs::symlink("../g.ubnf", work.join("alias/g.ubnf")).unwrap();
        std::os::unix::fs::symlink("../ubnf.json", work.join("alias/ubnf.json")).unwrap();
        resolve(&work.join("alias/ubnf.json")).unwrap();
        let cases: Value = serde_json::from_str(include_str!(
            "../../../spec-corpus/package-grammar-paths.json"
        ))
        .unwrap();
        assert_eq!(cases.as_array().unwrap().len(), 14);
        for case in cases.as_array().unwrap() {
            if case["id"] == "symlink-file" {
                std::fs::remove_file(work.join("ubnf.lock.json")).unwrap();
            }
            let path = work.join(
                case["grammar"]
                    .as_str()
                    .unwrap()
                    .replace("${WORK}", work.to_str().unwrap()),
            );
            assert_eq!(
                crate::modules::load(&path).unwrap().grammars[0].name,
                "Main",
                "{case}"
            );
            assert!(crate::portability::check_file(&path).portable, "{case}");
            let files = crate::playground::generate_file(&path).unwrap();
            assert_eq!(
                files
                    .iter()
                    .find(|f| f.relative_path == "public/grammar.ubnf")
                    .unwrap()
                    .content,
                source,
                "{case}"
            );
            let mut resolver = Resolver::with_sources(&path, BTreeMap::new());
            let entry = resolver.import_path(&path, "pkg:std/layout").unwrap();
            assert_eq!(
                resolver.identity(&entry).unwrap().unwrap()["sha256"],
                "2701f6884ea6c712d28c76ec3d340c3b27fca4575846239bd0854933205f4b67",
                "{case}"
            );
        }
    }

    struct LocalFixture(std::path::PathBuf);
    impl LocalFixture {
        fn new() -> Self {
            Self::new_in(&std::env::temp_dir())
        }

        fn new_in(base: &Path) -> Self {
            let path = base.join(format!(
                "ubnf-local-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            std::fs::create_dir(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for LocalFixture {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).unwrap();
        }
    }

    #[cfg(unix)]
    #[test]
    fn shared_reader_replacement_corpus_before_and_after_open() {
        use std::os::unix::fs::{symlink, OpenOptionsExt};
        let mut observed = 0;
        for row in include_str!("../../../spec-corpus/disk-reader-replacements.tsv").lines() {
            if row.starts_with('#') || row.is_empty() {
                continue;
            }
            let fields: Vec<_> = row.split('\t').collect();
            for after_open in [false, true] {
                if after_open && fields[1] == "socket" {
                    continue;
                }
                let fixture = LocalFixture::new();
                let source = fixture.0.join("source");
                std::fs::write(&source, "original").unwrap();
                let mut replacement = fixture.0.join("replacement");
                let mut writer = None;
                let mut socket = None;
                let limit = if fields[0] == "local import" {
                    MAX_LOCAL_BYTES
                } else {
                    MAX_BYTES
                };
                match fields[1] {
                    "regular" => std::fs::write(&replacement, "original").unwrap(),
                    "zero" | "null" => replacement = PathBuf::from(format!("/dev/{}", fields[1])),
                    "directory" => std::fs::create_dir(&replacement).unwrap(),
                    "oversized" => std::fs::File::create(&replacement)
                        .unwrap()
                        .set_len(limit as u64 + 1)
                        .unwrap(),
                    "fifo" | "fifo-writer" => {
                        assert!(std::process::Command::new("mkfifo")
                            .arg(&replacement)
                            .status()
                            .unwrap()
                            .success());
                        if fields[1] == "fifo-writer" {
                            writer = Some(
                                std::fs::OpenOptions::new()
                                    .read(true)
                                    .write(true)
                                    .custom_flags(libc::O_NONBLOCK)
                                    .open(&replacement)
                                    .unwrap(),
                            );
                        }
                    }
                    "socket" => {
                        // CI の runner.temp 配下は Unix domain socket の path 上限（約 108 byte）を超えるため、
                        // socket だけ短い /tmp 直下の一時ディレクトリに作る（Java の NativeDiskReaderTest と同じ）。
                        let directory = LocalFixture::new_in(Path::new("/tmp"));
                        replacement = directory.0.join("s");
                        socket = Some((
                            std::os::unix::net::UnixListener::bind(&replacement).unwrap(),
                            directory,
                        ))
                    }
                    other => panic!("unknown replacement {other}"),
                }
                let subject = fields[0];
                let source_for_worker = source.clone();
                let replacement_for_worker = replacement.clone();
                let (send, receive) = std::sync::mpsc::channel();
                let worker = std::thread::spawn(move || {
                    let open = |path: &Path| {
                        std::fs::remove_file(path)?;
                        symlink(&replacement_for_worker, path)?;
                        open_local_after(path, || {
                            if after_open {
                                std::fs::remove_file(path)?;
                                std::fs::write(path, "unrelated")?;
                            }
                            Ok(())
                        })
                    };
                    let result = if subject == "local import" {
                        read_local_with(&source_for_worker, open)
                    } else {
                        read_document_with(&source_for_worker, subject, open)
                            .map(|bytes| String::from_utf8(bytes).unwrap())
                    };
                    let _ = send.send(result.unwrap_or_else(std::convert::identity));
                });
                let result = receive.recv_timeout(std::time::Duration::from_secs(5));
                if result.is_err() {
                    drop(writer.take());
                    if fields[1].starts_with("fifo") {
                        // 修正撤去時もwriterを接続してopenを解放し、threadを回収する。
                        drop(
                            std::fs::OpenOptions::new()
                                .read(true)
                                .write(true)
                                .custom_flags(libc::O_NONBLOCK)
                                .open(&replacement)
                                .unwrap(),
                        );
                    }
                }
                worker.join().unwrap();
                assert_eq!(
                    result.expect("open blocked on replacement"),
                    fields[2],
                    "{row} after_open={after_open}"
                );
                observed += 1;
                drop(writer);
                drop(socket);
            }
        }
        assert_eq!(observed, 45);
    }

    #[cfg(unix)]
    #[test]
    fn local_reader_open_errors_match_nio_fixture() {
        let fixture = LocalFixture::new();
        let source = fixture.0.join("source");
        std::fs::write(&source, "original").unwrap();
        let mut observed = 0;
        for row in include_str!("../../../spec-corpus/disk-reader-open-errors.tsv").lines() {
            if row.starts_with('#') || row.is_empty() {
                continue;
            }
            let fields: Vec<_> = row.split('\t').collect();
            let errno = match fields[0] {
                "EPERM" => libc::EPERM,
                "EACCES" => libc::EACCES,
                "ENOENT" => libc::ENOENT,
                "ELOOP" => libc::ELOOP,
                "EEXIST" => libc::EEXIST,
                "EIO" => libc::EIO,
                other => panic!("unknown errno {other}"),
            };
            let result = read_local_with(
                &source,
                |_| -> std::io::Result<OpenedLocal<std::fs::File>> {
                    Err(std::io::Error::from_raw_os_error(errno))
                },
            );
            assert_eq!(
                result.unwrap_err(),
                fields[2].replace("{path}", &source.to_string_lossy()),
                "{row}"
            );
            observed += 1;
        }
        assert_eq!(observed, 6);
    }

    #[cfg(unix)]
    #[test]
    fn repeated_reader_rejections_leave_normal_import_available() {
        let fixture = LocalFixture::new();
        let source = fixture.0.join("source");
        std::fs::write(&source, "after").unwrap();
        for _ in 0..256 {
            assert_eq!(
                read_local_with(&source, |_| open_local(Path::new("/dev/null"))).unwrap_err(),
                NOT_REGULAR
            );
        }
        assert_eq!(read_local_source(&source).unwrap(), "after");
    }

    #[test]
    fn local_reader_rejects_before_open() {
        let fixture = LocalFixture::new();
        let unopened = |_: &Path| -> std::io::Result<OpenedLocal<std::io::Empty>> {
            panic!("rejected file opened")
        };
        assert_eq!(
            read_local_with(&fixture.0, unopened).unwrap_err(),
            NOT_REGULAR
        );
        let file = fixture.0.join("large");
        std::fs::File::create(&file)
            .unwrap()
            .set_len((MAX_LOCAL_BYTES + 1) as u64)
            .unwrap();
        assert_eq!(read_local_with(&file, unopened).unwrap_err(), TOO_LARGE);
    }

    #[test]
    fn local_reader_exact_limit_and_growth_after_stat() {
        let fixture = LocalFixture::new();
        let file = fixture.0.join("source");
        std::fs::File::create(&file)
            .unwrap()
            .set_len(MAX_LOCAL_BYTES as u64)
            .unwrap();
        assert_eq!(read_local_source(&file).unwrap().len(), MAX_LOCAL_BYTES);
        let regular = |reader| OpenedLocal {
            reader,
            regular: true,
            len: MAX_LOCAL_BYTES as u64,
        };
        let exact = read_local_with(&file, |_| {
            Ok(regular(std::io::repeat(b'a').take(MAX_LOCAL_BYTES as u64)))
        })
        .unwrap();
        assert_eq!(exact.len(), MAX_LOCAL_BYTES);
        struct Growing {
            count: usize,
        }
        impl Read for Growing {
            fn read(&mut self, bytes: &mut [u8]) -> std::io::Result<usize> {
                assert!(
                    self.count + bytes.len() <= MAX_LOCAL_BYTES + 1,
                    "read past limit + 1"
                );
                bytes.fill(b'a');
                self.count += bytes.len();
                Ok(bytes.len())
            }
        }
        let mut growing = Growing { count: 0 };
        assert_eq!(
            read_local_with(&file, |_| Ok(OpenedLocal {
                reader: &mut growing,
                regular: true,
                len: MAX_LOCAL_BYTES as u64,
            }))
            .unwrap_err(),
            TOO_LARGE
        );
        assert_eq!(growing.count, MAX_LOCAL_BYTES + 1);
    }

    #[cfg(unix)]
    #[test]
    fn local_reader_rechecks_the_opened_handle_after_replacement() {
        let fixture = LocalFixture::new();
        let file = fixture.0.join("source");
        std::fs::write(&file, "grammar Module { }\n").unwrap();
        let pipe = fixture.0.join("pipe");
        let status = std::process::Command::new("mkfifo")
            .arg(&pipe)
            .status()
            .unwrap();
        assert!(status.success());
        let large = fixture.0.join("large");
        std::fs::File::create(&large)
            .unwrap()
            .set_len((MAX_LOCAL_BYTES + 1) as u64)
            .unwrap();
        // The path stat sees a regular file; open then reaches the replacement.
        let (send, receive) = std::sync::mpsc::channel();
        let (source, swapped) = (file.clone(), pipe.clone());
        std::thread::spawn(move || {
            send.send(read_local_with(&source, |_| open_local(&swapped)))
                .unwrap()
        });
        let result = receive.recv_timeout(std::time::Duration::from_secs(10));
        if result.is_err() {
            // Release a reader blocked in open(2) so the test fails instead of hanging.
            let _ = std::fs::OpenOptions::new().write(true).open(&pipe);
        }
        assert_eq!(
            result.expect("open blocked on a FIFO").unwrap_err(),
            NOT_REGULAR
        );
        // The handle's fstat rejects the oversized replacement before any read.
        let unread = |_: &Path| {
            open_local(&large).map(|opened| OpenedLocal {
                reader: std::io::repeat(0).take(0),
                regular: opened.regular,
                len: opened.len,
            })
        };
        assert_eq!(read_local_with(&file, unread).unwrap_err(), TOO_LARGE);
    }

    #[test]
    fn local_reader_keeps_strict_utf8() {
        let fixture = LocalFixture::new();
        let file = fixture.0.join("source");
        std::fs::write(&file, [0xc3, 0x28]).unwrap();
        assert_eq!(read_local_source(&file).unwrap_err(), "Input length = 1");
    }

    #[test]
    fn document_reader_checks_subject_limits_and_growth() {
        let fixture = LocalFixture::new();
        let file = fixture.0.join("document");
        for subject in ["manifest", "lock"] {
            assert_eq!(
                read_document(&file, subject).unwrap_err(),
                error(format!(
                    "missing {subject}; run unlaxer deps resolve --manifest ubnf.json"
                ))
            );
            let unopened = |_: &Path| -> std::io::Result<OpenedLocal<std::io::Empty>> {
                panic!("rejected document opened")
            };
            assert_eq!(
                read_document_with(&fixture.0, subject, unopened).unwrap_err(),
                error(format!("{subject} is not a regular file"))
            );
            std::fs::File::create(&file)
                .unwrap()
                .set_len((MAX_BYTES + 1) as u64)
                .unwrap();
            assert_eq!(
                read_document_with(&file, subject, unopened).unwrap_err(),
                error(format!("{subject} exceeds 8 MiB"))
            );
            std::fs::File::create(&file)
                .unwrap()
                .set_len(MAX_BYTES as u64)
                .unwrap();
            assert_eq!(read_document(&file, subject).unwrap().len(), MAX_BYTES);
            struct Growing(usize);
            impl Read for Growing {
                fn read(&mut self, bytes: &mut [u8]) -> std::io::Result<usize> {
                    assert!(self.0 + bytes.len() <= MAX_BYTES + 1, "read past limit + 1");
                    bytes.fill(b'a');
                    self.0 += bytes.len();
                    Ok(bytes.len())
                }
            }
            let mut growing = Growing(0);
            assert_eq!(
                read_document_with(&file, subject, |_| Ok(OpenedLocal {
                    reader: &mut growing,
                    regular: true,
                    len: MAX_BYTES as u64,
                }))
                .unwrap_err(),
                error(format!("{subject} exceeds 8 MiB"))
            );
            assert_eq!(growing.0, MAX_BYTES + 1);
            for regular in [false, true] {
                // No readable bytes: only handle metadata can detect this replacement.
                assert_eq!(
                    read_document_with(&file, subject, |_| Ok(OpenedLocal {
                        reader: std::io::empty(),
                        regular,
                        len: (MAX_BYTES + 1) as u64,
                    }))
                    .unwrap_err(),
                    error(format!(
                        "{subject} {}",
                        if regular {
                            "exceeds 8 MiB"
                        } else {
                            "is not a regular file"
                        }
                    ))
                );
            }
            std::fs::remove_file(&file).unwrap();
        }
    }

    #[cfg(unix)]
    #[test]
    fn document_reader_rechecks_replaced_fifo_and_device_handles() {
        let fixture = LocalFixture::new();
        let file = fixture.0.join("document");
        std::fs::write(&file, "{}").unwrap();
        let pipe = fixture.0.join("pipe");
        assert!(std::process::Command::new("mkfifo")
            .arg(&pipe)
            .status()
            .unwrap()
            .success());
        for subject in ["manifest", "lock"] {
            let (send, receive) = std::sync::mpsc::channel();
            let (source, swapped) = (file.clone(), pipe.clone());
            std::thread::spawn(move || {
                let _ = send.send(read_document_with(&source, subject, |_| {
                    open_local(&swapped)
                }));
            });
            let result = receive.recv_timeout(std::time::Duration::from_secs(5));
            if result.is_err() {
                // O_RDWR cannot itself wait for a reader when releasing an open mutation.
                let _ = std::fs::OpenOptions::new()
                    .read(true)
                    .write(true)
                    .open(&pipe);
            }
            assert_eq!(
                result.expect("open blocked on FIFO").unwrap_err(),
                error(format!("{subject} is not a regular file"))
            );
            assert_eq!(
                read_document_with(&file, subject, |_| open_local(Path::new("/dev/zero")))
                    .unwrap_err(),
                error(format!("{subject} is not a regular file"))
            );
        }
    }

    #[test]
    fn artifact_reader_checks_paths_raw_bytes_and_growth() {
        let fixture = LocalFixture::new();
        let file = fixture.0.join("artifact");
        for cached in [true, false] {
            let (missing, non_file, unreadable) = if cached {
                let missing =
                    error("missing artifact; run unlaxer deps resolve --manifest ubnf.json");
                (missing.clone(), missing, error("cannot read artifact"))
            } else {
                (
                    error("missing local artifact"),
                    error("artifact is not a regular file"),
                    error("cannot read local artifact"),
                )
            };
            let unopened = |_: &Path| -> std::io::Result<OpenedLocal<std::io::Empty>> {
                panic!("rejected artifact opened")
            };
            assert_eq!(read_bytes(&file, cached, unopened).unwrap_err(), missing);
            assert_eq!(
                read_bytes(&fixture.0, cached, unopened).unwrap_err(),
                non_file
            );
            std::fs::File::create(&file)
                .unwrap()
                .set_len((MAX_BYTES + 1) as u64)
                .unwrap();
            assert_eq!(
                read_bytes(&file, cached, unopened).unwrap_err(),
                error("artifact exceeds 8 MiB")
            );
            // Hash validation must see the original bytes, even invalid UTF-8 or BOM.
            let raw = [0xef, 0xbb, 0xbf, b'{', 0xff, b'}'];
            std::fs::write(&file, raw).unwrap();
            assert_eq!(read_bytes(&file, cached, open_local).unwrap(), raw);
            std::fs::File::create(&file)
                .unwrap()
                .set_len(MAX_BYTES as u64)
                .unwrap();
            assert_eq!(
                read_bytes(&file, cached, open_local).unwrap().len(),
                MAX_BYTES
            );
            struct Growing(usize);
            impl Read for Growing {
                fn read(&mut self, bytes: &mut [u8]) -> std::io::Result<usize> {
                    assert!(self.0 + bytes.len() <= MAX_BYTES + 1, "read past limit + 1");
                    bytes.fill(b'a');
                    self.0 += bytes.len();
                    Ok(bytes.len())
                }
            }
            let mut growing = Growing(0);
            assert_eq!(
                read_bytes(&file, cached, |_| Ok(OpenedLocal {
                    reader: &mut growing,
                    regular: true,
                    len: MAX_BYTES as u64,
                }))
                .unwrap_err(),
                error("artifact exceeds 8 MiB")
            );
            assert_eq!(growing.0, MAX_BYTES + 1);
            for regular in [false, true] {
                assert_eq!(
                    read_bytes(&file, cached, |_| Ok(OpenedLocal {
                        reader: std::io::empty(),
                        regular,
                        len: (MAX_BYTES + 1) as u64,
                    }))
                    .unwrap_err(),
                    if regular {
                        error("artifact exceeds 8 MiB")
                    } else {
                        non_file.clone()
                    }
                );
            }
            struct Broken;
            impl Read for Broken {
                fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
                    Err(std::io::Error::other("private path detail"))
                }
            }
            assert_eq!(
                read_bytes(&file, cached, |_| Ok(OpenedLocal {
                    reader: Broken,
                    regular: true,
                    len: 0,
                }))
                .unwrap_err(),
                unreadable
            );
            std::fs::remove_file(&file).unwrap();
        }
    }

    #[cfg(unix)]
    #[test]
    fn artifact_reader_rechecks_replaced_fifo_and_device_handles() {
        let fixture = LocalFixture::new();
        let file = fixture.0.join("artifact");
        std::fs::write(&file, "{}").unwrap();
        let pipe = fixture.0.join("pipe");
        assert!(std::process::Command::new("mkfifo")
            .arg(&pipe)
            .status()
            .unwrap()
            .success());
        for cached in [true, false] {
            let expected = error(if cached {
                "missing artifact; run unlaxer deps resolve --manifest ubnf.json"
            } else {
                "artifact is not a regular file"
            });
            let (send, receive) = std::sync::mpsc::channel();
            let (source, swapped) = (file.clone(), pipe.clone());
            let worker = std::thread::spawn(move || {
                let _ = send.send(read_bytes(&source, cached, |_| open_local(&swapped)));
            });
            let result = receive.recv_timeout(std::time::Duration::from_secs(5));
            if result.is_err() {
                // O_RDWR releases a removed-O_NONBLOCK mutation without waiting for a writer.
                let _ = std::fs::OpenOptions::new()
                    .read(true)
                    .write(true)
                    .open(&pipe);
            }
            worker.join().unwrap();
            assert_eq!(result.expect("open blocked on FIFO").unwrap_err(), expected);
            assert_eq!(
                read_bytes(&file, cached, |_| open_local(Path::new("/dev/zero"))).unwrap_err(),
                expected
            );
        }
    }

    #[test]
    fn document_size_limit_uses_utf8_bytes() {
        let cases =
            include_str!("../../../unlaxer-dsl/src/test/resources/packages/document-limits.tsv");
        let directory = std::env::temp_dir().join(format!(
            "ubnf-document-limits-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&directory).unwrap();
        for row in cases
            .lines()
            .filter(|row| !row.starts_with('#') && !row.is_empty())
        {
            let fixture: Vec<_> = row.split('\t').collect();
            let case = directory.join(fixture[0]);
            std::fs::create_dir(&case).unwrap();
            let manifest = case.join("ubnf.json");
            let root = case.join("root.ubnf");
            std::fs::write(&manifest, r#"{"schemaVersion":1,"dependencies":{"std/layout":{"version":"1.0.0","source":"builtin:std/layout@1.0.0"}}}"#).unwrap();
            resolve(&manifest).unwrap();
            let document = if fixture[1] == "manifest" {
                manifest.clone()
            } else {
                case.join("ubnf.lock.json")
            };
            let base = std::fs::read_to_string(&document).unwrap();
            let base = base.trim_end();
            let prefix = format!("{},\"padding\":\"", &base[..base.len() - 1]);
            let suffix = "\"}";
            let bytes: usize = fixture[3].parse().unwrap();
            let fill = bytes - prefix.len() - suffix.len();
            let source = format!(
                "{prefix}{}{suffix}",
                fixture[2].repeat(fill / fixture[2].len()) + &"a".repeat(fill % fixture[2].len())
            );
            assert_eq!(source.len(), bytes, "{}", fixture[0]);
            std::fs::write(document, source).unwrap();
            let mut resolver = Resolver::new(&root);
            if fixture[4] == "LIMIT" {
                assert!(
                    resolver
                        .import_path(&root, "pkg:std/layout")
                        .unwrap_err()
                        .contains("exceeds 8 MiB"),
                    "{}",
                    fixture[0]
                );
                if fixture[1] == "manifest" {
                    assert!(
                        resolve(&manifest).unwrap_err().contains("exceeds 8 MiB"),
                        "{}",
                        fixture[0]
                    );
                }
            } else {
                resolver.import_path(&root, "pkg:std/layout").unwrap();
                if fixture[1] == "manifest" {
                    resolve(&manifest).unwrap();
                }
            }
        }
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn failed_transitive_verification_cannot_publish_a_parent() {
        let fixture: Value = serde_json::from_str(include_str!(
            "../../../unlaxer-dsl/src/test/resources/packages/retry.json"
        ))
        .unwrap();
        let directory = std::env::temp_dir().join(format!(
            "ubnf-package-retry-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&directory).unwrap();
        for (file, content) in fixture["files"].as_object().unwrap() {
            std::fs::write(directory.join(file), content.as_str().unwrap()).unwrap();
        }
        resolve(&directory.join("ubnf.json")).unwrap();
        let cached = directory.join(format!(".ubnf-cache/packages/{}.json", hash(STANDARD)));
        let mut corrupted = STANDARD.to_vec();
        corrupted.push(b' ');
        std::fs::write(&cached, corrupted).unwrap();
        let root = directory.join("root.ubnf");
        let mut resolver = Resolver::new(&root);
        for _ in 0..2 {
            assert!(resolver
                .import_path(&root, "pkg:team/layout")
                .unwrap_err()
                .contains(fixture["message"].as_str().unwrap()));
        }
        std::fs::write(cached, STANDARD).unwrap();
        assert!(resolver.import_path(&root, "pkg:team/layout").is_ok());
        std::fs::remove_dir_all(directory).unwrap();
    }
}
