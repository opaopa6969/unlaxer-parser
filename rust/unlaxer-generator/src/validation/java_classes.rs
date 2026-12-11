//! The Java classes `GrammarValidator` can look up, without starting a JVM. The bundled index
//! is the reference distribution; a host may add its own provider classes (#893).
use super::*;
use std::collections::BTreeSet;
use std::sync::OnceLock;

/// Packages searched for a short parser name, in Java's order.
const PACKAGES: [&str; 5] = ["elementary", "posix", "clang", "combinator", "ascii"];

/// Java source names (canonical, so a nested class is `Outer.Inner`). A class that is not
/// listed is unavailable, exactly like one that is missing from the Java class path.
#[derive(Clone, Debug)]
pub struct JavaClasses {
    candidates: BTreeSet<String>,
    finals: BTreeSet<String>,
}

static INSTALLED: OnceLock<JavaClasses> = OnceLock::new();

impl JavaClasses {
    pub fn bundled() -> Self {
        let candidates: Vec<String> =
            serde_json::from_str(include_str!("java-classes.json")).expect("bundled class index");
        Self {
            candidates: candidates.into_iter().collect(),
            finals: include_str!("java-final-classes.txt")
                .lines()
                .map(str::to_owned)
                .collect(),
        }
    }
    /// Add provider classes: one `class NAME` or `final NAME` per line; `#` starts a comment.
    /// The bundled entries stay first on the class path, so a provider cannot redefine them.
    pub fn add_provider(&mut self, index: &str) -> Result<(), String> {
        let mut added = vec![];
        for (number, line) in index.lines().enumerate() {
            let line = line.split('#').next().unwrap().trim();
            if line.is_empty() {
                continue;
            }
            let class = match line.split_whitespace().collect::<Vec<_>>()[..] {
                [kind @ ("class" | "final"), name] if source_name(name) => (kind, name),
                _ => return Err(format!("line {}: expected `class NAME` or `final NAME`", number + 1)),
            };
            added.push(class);
        }
        for (kind, name) in added {
            if self.candidates.contains(name) || self.finals.contains(name) {
                continue;
            }
            if kind == "final" {
                self.finals.insert(name.into());
            }
            self.candidates.insert(name.into());
        }
        Ok(())
    }
    /// Use this index for the rest of the process. The first call wins.
    pub fn install(self) {
        let _ = INSTALLED.set(self);
    }
    pub(super) fn current() -> &'static Self {
        INSTALLED.get_or_init(Self::bundled)
    }
    pub(super) fn candidates(&self, short: &str) -> Vec<String> {
        PACKAGES
            .iter()
            .map(|package| format!("org.unlaxer.parser.{package}.{short}"))
            .filter(|name| self.candidates.contains(name))
            .collect()
    }
    /// A generated Java alias cannot extend a final class. Short names need no alias.
    pub(super) fn final_bindings(&self, grammar: &GrammarDecl, out: &mut Vec<Issue>) {
        let (registry, _) = AdapterRegistry::from_grammar(grammar);
        for token in &grammar.tokens {
            let class = match &token.kind {
                TokenKind::Simple { parser_class } => parser_class.as_str(),
                TokenKind::Adapter { id, version } => match registry.resolve(id, version) {
                    Ok(crate::adapters::AdapterBinding::Custom(custom)) => &custom.java_class,
                    _ => continue,
                },
                _ => continue,
            };
            if class.contains('.') && self.finals.contains(class) {
                add(out, "E-JAVA-TOKEN-FINAL", format!("token {} cannot generate a Java alias extending final class {class}", token.name), "Use a public nonfinal Parser with an accessible no-argument constructor for the Java target. Rust bindings are checked separately.");
            }
        }
    }
}

fn source_name(name: &str) -> bool {
    name.split('.').all(|part| {
        part.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_' || c == '$')
            && part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$')
    })
}
