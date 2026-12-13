//! The `@indentation: enabled` profile (#1113, docs/indentation.md). Only an opted-in grammar
//! reserves INDENT, DEDENT and NEWLINE; every other grammar is unchanged. Mirrors Java
//! `org.unlaxer.dsl.codegen.Indentations`: the same codes, subjects and order.
use crate::adapters::AdapterDiagnostic;
use unlaxer_ubnf::*;

pub const SETTING: &str = "indentation";
pub const MARKERS: [&str; 3] = ["INDENT", "DEDENT", "NEWLINE"];

pub fn enabled(grammar: &GrammarDecl) -> bool {
    grammar.settings.iter().any(|s| s.key == SETTING)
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
    if !enabled(grammar) {
        return issues;
    }
    let mut add = |code, subject: &str, span| {
        issues.push(AdapterDiagnostic {
            code,
            subject: subject.into(),
            span,
        })
    };
    let mut first = true;
    for setting in grammar.settings.iter().filter(|s| s.key == SETTING) {
        if !first || !matches!(&setting.value, SettingValue::String(v) if v == "enabled") {
            add("E-INDENTATION-SETTING", SETTING, setting.span);
        }
        first = false;
    }
    for setting in grammar.settings.iter().filter(|s| s.key == "tokenStream") {
        add("E-INDENTATION-MODE", "tokenStream", setting.span);
    }
    for rule in &grammar.rules {
        if MARKERS.contains(&rule.name.as_str()) {
            add("E-INDENTATION-NAME", &rule.name, rule.span);
        }
        for annotation in &rule.annotations {
            if matches!(annotation.kind, AnnotationKind::LexicalContext { .. }) {
                add("E-INDENTATION-MODE", "lexicalContext", annotation.span);
            }
        }
    }
    for token in &grammar.tokens {
        if MARKERS.contains(&token.name.as_str()) {
            add("E-INDENTATION-NAME", &token.name, token.span);
        }
    }
    for rule in &grammar.rules {
        let mut captured = vec![];
        let mut nested = 0;
        walk(&rule.body, true, &mut captured, &mut nested);
        for span in captured {
            add("E-INDENTATION-CAPTURE", &rule.name, span);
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

fn marker_name(element: &AtomicElement) -> Option<&str> {
    match &element.kind {
        ElementKind::RuleRef {
            namespace: None,
            name,
        } if MARKERS.contains(&name.as_str()) => Some(name),
        _ => None,
    }
}

fn marker(element: &AnnotatedElement, name: &str) -> bool {
    marker_name(&element.element) == Some(name)
}

/// Collects captured markers and counts INDENT / DEDENT outside the rule's own top-level sequence.
fn walk(body: &RuleBody, top: bool, captured: &mut Vec<Span>, nested: &mut usize) {
    let direct = top && body.alternatives.len() == 1;
    for sequence in &body.alternatives {
        for element in &sequence.elements {
            if let Some(name) = marker_name(&element.element) {
                if element.capture.is_some() || element.typeof_constraint.is_some() {
                    captured.push(element.span);
                }
                if !direct && name != "NEWLINE" {
                    *nested += 1;
                }
            } else {
                atomic(&element.element, captured, nested);
            }
        }
    }
}

fn atomic(element: &AtomicElement, captured: &mut Vec<Span>, nested: &mut usize) {
    match &element.kind {
        ElementKind::OwnedCapture { body, .. }
        | ElementKind::CaptureScope(body)
        | ElementKind::Commit { body, .. }
        | ElementKind::Label { body, .. }
        | ElementKind::Catch { choice: body, .. }
        | ElementKind::Group(body)
        | ElementKind::Optional(body)
        | ElementKind::Repeat(body) => walk(body, false, captured, nested),
        ElementKind::OneOrMore(element) | ElementKind::BoundedRepeat { element, .. } => {
            nested_atom(element, captured, nested)
        }
        ElementKind::Separated { element, separator } => {
            nested_atom(element, captured, nested);
            nested_atom(separator, captured, nested);
        }
        ElementKind::Replay { .. }
        | ElementKind::Terminal(_)
        | ElementKind::RuleRef { .. }
        | ElementKind::Error(_) => {}
    }
}

fn nested_atom(element: &AtomicElement, captured: &mut Vec<Span>, nested: &mut usize) {
    match marker_name(element) {
        Some("NEWLINE") => {}
        Some(_) => *nested += 1,
        None => atomic(element, captured, nested),
    }
}
