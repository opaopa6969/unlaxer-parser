//! The layout profiles of #1113. `@indentation: enabled` (docs/indentation.md) reserves INDENT,
//! DEDENT and NEWLINE; `@automaticSemicolon: enabled` (docs/automatic-semicolon.md) reserves ASI.
//! Only an opted-in grammar reserves the names; every other grammar is unchanged. Mirrors Java
//! `org.unlaxer.dsl.codegen.Indentations`: the same codes, subjects and order.
use crate::adapters::AdapterDiagnostic;
use unlaxer_ubnf::*;

pub const SETTING: &str = "indentation";
pub const MARKERS: [&str; 3] = ["INDENT", "DEDENT", "NEWLINE"];
pub const ASI_SETTING: &str = "automaticSemicolon";
pub const ASI: &str = "ASI";

struct Profile {
    setting: &'static str,
    markers: &'static [&'static str],
    /// SETTING, MODE, NAME and CAPTURE codes.
    codes: [&'static str; 4],
}

const PROFILES: [Profile; 2] = [
    Profile {
        setting: SETTING,
        markers: &MARKERS,
        codes: [
            "E-INDENTATION-SETTING",
            "E-INDENTATION-MODE",
            "E-INDENTATION-NAME",
            "E-INDENTATION-CAPTURE",
        ],
    },
    Profile {
        setting: ASI_SETTING,
        markers: &[ASI],
        codes: ["E-ASI-SETTING", "E-ASI-MODE", "E-ASI-NAME", "E-ASI-CAPTURE"],
    },
];

fn has(grammar: &GrammarDecl, key: &str) -> bool {
    grammar.settings.iter().any(|s| s.key == key)
}

pub fn enabled(grammar: &GrammarDecl) -> bool {
    has(grammar, SETTING)
}

/// Marker names reserved by the grammar's enabled profiles, in a fixed order.
pub fn reserved(grammar: &GrammarDecl) -> Vec<&'static str> {
    PROFILES
        .iter()
        .filter(|profile| has(grammar, profile.setting))
        .flat_map(|profile| profile.markers.iter().copied())
        .collect()
}

/// A block rule opens one INDENT ... DEDENT region; its parse restores the caller's stack.
pub fn is_block(grammar: &GrammarDecl, rule: &RuleDecl) -> bool {
    enabled(grammar)
        && single(&rule.body).is_some_and(|sequence| {
            sequence
                .elements
                .iter()
                .any(|element| marker(element, "INDENT"))
        })
}

pub fn problems(grammar: &GrammarDecl) -> Vec<AdapterDiagnostic> {
    let mut issues = vec![];
    let reserved = reserved(grammar);
    if reserved.is_empty() {
        return issues;
    }
    let mut add = |code, subject: &str, span| {
        issues.push(AdapterDiagnostic {
            code,
            subject: subject.into(),
            span,
        })
    };
    for profile in PROFILES.iter().filter(|p| has(grammar, p.setting)) {
        let [setting_code, mode, name, _] = profile.codes;
        let mut first = true;
        for setting in grammar.settings.iter().filter(|s| s.key == profile.setting) {
            if !first || !matches!(&setting.value, SettingValue::String(v) if v == "enabled") {
                add(setting_code, profile.setting, setting.span);
            }
            first = false;
        }
        for setting in grammar.settings.iter().filter(|s| s.key == "tokenStream") {
            add(mode, "tokenStream", setting.span);
        }
        for rule in &grammar.rules {
            if profile.markers.contains(&rule.name.as_str()) {
                add(name, &rule.name, rule.span);
            }
            for annotation in &rule.annotations {
                if matches!(annotation.kind, AnnotationKind::LexicalContext { .. }) {
                    add(mode, "lexicalContext", annotation.span);
                }
            }
        }
        for token in &grammar.tokens {
            if profile.markers.contains(&token.name.as_str()) {
                add(name, &token.name, token.span);
            }
        }
    }
    let blocks = enabled(grammar);
    for rule in &grammar.rules {
        let mut captured = vec![];
        let mut nested = 0;
        walk(&rule.body, true, &reserved, &mut captured, &mut nested);
        for (name, span) in captured {
            let profile = &PROFILES[usize::from(name == ASI)];
            add(profile.codes[3], &rule.name, span);
        }
        if !blocks {
            continue;
        }
        let (mut indent, mut dedent, mut indents, mut dedents) = (-1i64, -1i64, 0, 0);
        if let Some(sequence) = single(&rule.body) {
            for (i, element) in sequence.elements.iter().enumerate() {
                if marker(element, "INDENT") {
                    indents += 1;
                    indent = i as i64;
                }
                if marker(element, "DEDENT") {
                    dedents += 1;
                    dedent = i as i64;
                }
            }
        }
        if nested > 0 || indents > 1 || dedents > 1 || indents != dedents || indent > dedent {
            add("E-INDENTATION-BLOCK", &rule.name, rule.span);
        }
    }
    issues
}

pub fn validate(grammar: &GrammarDecl) -> Result<(), String> {
    match problems(grammar).first() {
        Some(issue) => Err(format!("{}: {}", issue.code, issue.subject)),
        None => Ok(()),
    }
}

fn single(body: &RuleBody) -> Option<&Sequence> {
    match body.alternatives.as_slice() {
        [sequence] => Some(sequence),
        _ => None,
    }
}

fn marker_name<'a>(element: &'a AtomicElement, reserved: &[&str]) -> Option<&'a str> {
    match &element.kind {
        ElementKind::RuleRef {
            namespace: None,
            name,
        } if reserved.contains(&name.as_str()) => Some(name),
        _ => None,
    }
}

fn marker(element: &AnnotatedElement, name: &str) -> bool {
    marker_name(&element.element, &MARKERS) == Some(name)
}

fn block_marker(name: &str) -> bool {
    matches!(name, "INDENT" | "DEDENT")
}

/// Collects captured markers and counts INDENT / DEDENT outside the rule's own top-level sequence.
fn walk(
    body: &RuleBody,
    top: bool,
    reserved: &[&str],
    captured: &mut Vec<(String, Span)>,
    nested: &mut usize,
) {
    let direct = top && body.alternatives.len() == 1;
    for sequence in &body.alternatives {
        for element in &sequence.elements {
            if let Some(name) = marker_name(&element.element, reserved) {
                if element.capture.is_some() || element.typeof_constraint.is_some() {
                    captured.push((name.into(), element.span));
                }
                if !direct && block_marker(name) {
                    *nested += 1;
                }
            } else {
                atomic(&element.element, reserved, captured, nested);
            }
        }
    }
}

fn atomic(
    element: &AtomicElement,
    reserved: &[&str],
    captured: &mut Vec<(String, Span)>,
    nested: &mut usize,
) {
    match &element.kind {
        ElementKind::OwnedCapture { body, .. }
        | ElementKind::CaptureScope(body)
        | ElementKind::Commit { body, .. }
        | ElementKind::Label { body, .. }
        | ElementKind::Catch { choice: body, .. }
        | ElementKind::Group(body)
        | ElementKind::Optional(body)
        | ElementKind::Repeat(body) => walk(body, false, reserved, captured, nested),
        ElementKind::OneOrMore(element) | ElementKind::BoundedRepeat { element, .. } => {
            nested_atom(element, reserved, captured, nested)
        }
        ElementKind::Separated { element, separator } => {
            nested_atom(element, reserved, captured, nested);
            nested_atom(separator, reserved, captured, nested);
        }
        ElementKind::Replay { .. }
        | ElementKind::Terminal(_)
        | ElementKind::RuleRef { .. }
        | ElementKind::Error(_) => {}
    }
}

fn nested_atom(
    element: &AtomicElement,
    reserved: &[&str],
    captured: &mut Vec<(String, Span)>,
    nested: &mut usize,
) {
    match marker_name(element, reserved) {
        Some(name) if block_marker(name) => *nested += 1,
        Some(_) => {}
        None => atomic(element, reserved, captured, nested),
    }
}
