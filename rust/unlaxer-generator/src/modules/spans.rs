//! Moves the byte ranges of an imported grammar behind the already linked sources.
//! Code-point ranges stay those of the grammar's own source.
use unlaxer_ubnf::*;

pub(super) fn shift(grammar: &mut GrammarDecl, base: usize, scalar: bool) {
    let shift = Shift { base, scalar };
    shift.span(&mut grammar.span);
    for import in &mut grammar.imports {
        shift.span(&mut import.span);
    }
    for setting in &mut grammar.settings {
        shift.span(&mut setting.span);
        shift.span(&mut setting.value_span);
        if let SettingValue::Block(entries) = &mut setting.value {
            for entry in entries {
                shift.span(&mut entry.span);
            }
        }
    }
    for token in &mut grammar.tokens {
        shift.span(&mut token.span);
        shift.span(&mut token.name_span);
    }
    for rule in &mut grammar.rules {
        shift.span(&mut rule.span);
        for annotation in &mut rule.annotations {
            shift.span(&mut annotation.span);
            if let AnnotationKind::Eval { params, .. } = &mut annotation.kind {
                for entry in params {
                    shift.span(&mut entry.span);
                }
            }
        }
        shift.body(&mut rule.body);
    }
}

struct Shift {
    base: usize,
    /// A non-scalar source has no byte offsets; its code points identify its nodes.
    scalar: bool,
}

impl Shift {
    fn span(&self, span: &mut Span) {
        if !self.scalar {
            span.byte_start = span.codepoint_start;
            span.byte_end = span.codepoint_end;
        }
        span.byte_start += self.base;
        span.byte_end += self.base;
    }
    fn body(&self, body: &mut RuleBody) {
        self.span(&mut body.span);
        for sequence in &mut body.alternatives {
            self.span(&mut sequence.span);
            for item in &mut sequence.elements {
                self.span(&mut item.span);
                for span in [&mut item.capture_span, &mut item.typeof_span]
                    .into_iter()
                    .flatten()
                {
                    self.span(span);
                }
                self.atom(&mut item.element);
            }
        }
    }
    fn atom(&self, atom: &mut AtomicElement) {
        self.span(&mut atom.span);
        match &mut atom.kind {
            ElementKind::Catch { choice, operands } => {
                self.span(&mut operands.body_span);
                self.span(&mut operands.alternative_span);
                self.body(choice);
            }
            ElementKind::OwnedCapture { body, .. }
            | ElementKind::CaptureScope(body)
            | ElementKind::Commit { body, .. }
            | ElementKind::Label { body, .. }
            | ElementKind::Group(body)
            | ElementKind::Optional(body)
            | ElementKind::Repeat(body) => self.body(body),
            ElementKind::OneOrMore(child) | ElementKind::BoundedRepeat { element: child, .. } => {
                self.atom(child);
            }
            ElementKind::Separated { element, separator } => {
                self.atom(element);
                self.atom(separator);
            }
            ElementKind::Terminal(_)
            | ElementKind::RuleRef { .. }
            | ElementKind::Replay { .. }
            | ElementKind::Error(_) => {}
        }
    }
}
