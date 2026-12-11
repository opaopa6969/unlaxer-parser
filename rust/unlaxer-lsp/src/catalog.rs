//! Snapshot-bound dispatch for generated catalog targets.
use std::{collections::HashSet, fs, path::Path};
use unlaxer_runtime::{editor_cst::EditorCst, Span};

pub struct CatalogTarget {
    pub rule: &'static str,
    pub context: &'static str,
    pub captures: &'static [&'static str],
}

#[derive(Clone)]
pub struct CatalogEntry {
    pub name: String,
    pub description: String,
    pub context: String,
}

pub type CatalogParser = fn(&str) -> Result<EditorCst, &'static str>;
pub type CatalogResolver = Box<dyn Fn(&str) -> Result<Vec<CatalogEntry>, String> + Send>;

pub(crate) struct Catalog {
    pub targets: &'static [CatalogTarget],
    pub parse: CatalogParser,
    pub resolver: Option<CatalogResolver>,
    pub files: Option<Vec<CatalogEntry>>,
}

pub(crate) struct Hit<'a> {
    pub context: &'a str,
    pub span: Span,
    pub text: String,
}

impl Catalog {
    pub fn hit(&self, source: &str, cursor: usize, at_end: bool) -> Option<Hit<'_>> {
        if self.resolver.is_none() && self.files.as_ref().is_none_or(Vec::is_empty) {
            return None;
        }
        let tree = (self.parse)(source).ok()?;
        self.targets
            .iter()
            .flat_map(|target| {
                tree.nodes()
                    .iter()
                    .filter(move |node| !node.synthetic && node.rule == target.rule)
                    .flat_map(move |node| {
                        node.captures.iter().filter_map(move |capture| {
                            let span = capture.span;
                            (!capture.synthetic
                                && span.start < span.end
                                && span.start <= cursor
                                && (cursor < span.end || at_end && cursor == span.end)
                                && target.captures.contains(&capture.name.as_str()))
                            .then_some((span.end - span.start, span.start, target.context, capture))
                        })
                    })
            })
            .min_by_key(|&(length, start, _, _)| (length, start))
            .map(|(_, _, context, capture)| Hit {
                context,
                span: capture.span,
                text: capture.text.clone(),
            })
    }

    pub fn entries(&self, context: &str) -> Result<Vec<CatalogEntry>, (i64, String)> {
        let entries = match &self.resolver {
            Some(resolve) => {
                resolve(context).map_err(|_| (-32603, "Catalog resolver failed".into()))?
            }
            None => self.files.clone().unwrap_or_default(),
        };
        let mut seen = HashSet::new();
        Ok(entries
            .into_iter()
            .filter(|entry| {
                entry.context == context
                    && !entry.name.is_empty()
                    && seen.insert(entry.name.clone())
            })
            .collect())
    }

    pub fn configure(&mut self, options: &serde_json::Value, grammar: &str) {
        if self.files.is_some() || self.resolver.is_some() {
            return;
        }
        let env = std::env::var(format!("{}_CATALOG_PATH", grammar.to_uppercase())).ok();
        if let Some(paths) = options["catalogPath"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .or(env.as_deref())
        {
            self.files = Some(
                std::env::split_paths(paths)
                    .flat_map(|path| {
                        let trimmed = path.to_str().map(|value| value.trim_matches(|c| c <= ' '));
                        let path = trimmed.map_or(path.as_path(), Path::new);
                        if !path.is_dir() {
                            return file_entries(path);
                        }
                        let mut paths: Vec<_> = fs::read_dir(path)
                            .into_iter()
                            .flatten()
                            .flatten()
                            .map(|entry| entry.path())
                            .filter(|path| path.extension().is_some_and(|ext| ext == "tecatalog"))
                            .collect();
                        paths.sort();
                        paths.iter().flat_map(|path| file_entries(path)).collect()
                    })
                    .collect(),
            );
        }
    }
}

fn file_entries(path: &Path) -> Vec<CatalogEntry> {
    let Ok(text) = fs::read_to_string(path) else {
        return Vec::new();
    };
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut lines = text.lines();
    let canonical = lines
        .next()
        .is_some_and(|line| line.starts_with("tinyexpression-catalog-v"));
    lines
        .filter(|line| !line.trim().is_empty() && !line.starts_with('#'))
        .filter_map(|line| {
            let (name, description, context) = if canonical {
                let mut fields = line.split('|').skip(1);
                (fields.next()?, fields.next()?, fields.next().unwrap_or(""))
            } else {
                let (name, description) = line.split_once('|').unwrap_or((line, ""));
                (name, description, "")
            };
            Some(CatalogEntry {
                name: name.trim_matches(|c| c <= ' ').into(),
                description: description.trim_matches(|c| c <= ' ').into(),
                context: context.trim_matches(|c| c <= ' ').into(),
            })
        })
        .collect()
}
