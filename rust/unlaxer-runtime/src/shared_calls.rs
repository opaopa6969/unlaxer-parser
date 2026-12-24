//! Explicit same-context prefix calls. Foreign rule IDs never enter the parent's CST arena.
use crate::embedded::CstGrammar;
use crate::source::Language;
use crate::{token, ParseContext, ParseError, ParseMatch, Span, StateMap, Tree};
use std::collections::HashMap;
use std::rc::Rc;

const BUDGET: &str = "unlaxer.shared-call.budget";
const MAX_RETAINED_CP: usize = 4_194_304;
const DEPTH: &str = "unlaxer.shared-call.depth";

#[derive(Debug, Clone)]
pub struct Call {
    pub language: Language,
    pub span: Span,
    pub tree: Box<Tree>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureKind {
    Unavailable,
    Unsupported,
    Syntax,
    Recovery,
    Limit,
}
#[derive(Debug, Clone)]
pub struct Failure {
    pub kind: FailureKind,
    pub error: ParseError,
}

/// Entries are explicit immutable registrations, not a package resolver or an I/O hook.
pub struct Registry {
    entries: HashMap<Language, CstGrammar>,
}
impl Registry {
    pub fn new(entries: HashMap<Language, CstGrammar>) -> Result<Self, String> {
        if entries.len() > 64 {
            return Err("shared call registry exceeds 64 entries".into());
        }
        for (language, grammar) in &entries {
            for value in [
                &language.id,
                &language.package_id,
                &language.version,
                &language.grammar,
                &language.entry,
            ] {
                if value.is_empty() || value.chars().count() > 256 {
                    return Err("invalid shared call identity".into());
                }
            }
            if language.grammar != grammar.name || !grammar.entries.contains_key(&language.entry) {
                return Err("shared call grammar/entry mismatch".into());
            }
        }
        Ok(Self { entries })
    }
    pub fn call(
        &self,
        context: &mut ParseContext<'_>,
        language: &Language,
    ) -> Result<ParseMatch, Failure> {
        let start = context.position();
        let fail = |kind, offset, hint: &str| Failure {
            kind,
            error: ParseError {
                offset,
                expected: vec![hint.into()],
            },
        };
        let grammar = self.entries.get(language).ok_or_else(|| {
            fail(
                FailureKind::Unavailable,
                start,
                "registered shared language entry",
            )
        })?;
        let root = *grammar.entries.get(&language.entry).ok_or_else(|| {
            fail(
                FailureKind::Unsupported,
                start,
                "public shared grammar entry",
            )
        })?;
        if context.options.diagnostics != crate::Diagnostics::Detailed {
            return Err(fail(
                FailureKind::Unsupported,
                start,
                "detailed diagnostics for shared entry",
            ));
        }
        let retained = context.state::<usize>(BUDGET).copied().unwrap_or(0);
        let source_length = context.byte_offsets.len() - 1;
        let depth = context.state::<usize>(DEPTH).copied().unwrap_or(0);
        if depth >= 32
            || source_length > 1_048_576
            || retained.saturating_add(source_length) > MAX_RETAINED_CP
        {
            return Err(fail(
                FailureKind::Limit,
                start,
                "shared call input/depth limit",
            ));
        }
        let cursor = (context.position, context.matched_position);
        let nodes = std::mem::take(&mut context.nodes);
        let captures = std::mem::take(&mut context.captures);
        let state = std::mem::replace(&mut context.state, Rc::new(StateMap::default()));
        let scopes = std::mem::take(&mut context.scopes);
        let recoveries = std::mem::take(&mut context.recoveries);
        let tokens = std::mem::replace(&mut context.tokens, Rc::new(token::Store::new()));
        let names = std::mem::take(&mut context.names_state);
        // The primitive keeps a lexical session for an outermost grammar parse.
        // A shared boundary must isolate it even when the caller has no rules.
        let lexing = context.lexing.take();
        // shared call は session の範囲も分離し、子の frontier 補正を有効にする (#734)。
        let token_stream_scope = std::mem::replace(&mut context.token_stream_scope, false);
        // The call returns its failure as data; an inner cut or label must not escape (#700).
        let raised = context.raised.take();
        let raised_rules = std::mem::take(&mut context.rule_stacks.raised);
        context.set_state(DEPTH, depth + 1);
        context.set_state(BUDGET, retained + source_length);
        // Local diagnostics must not report a farther failure from an earlier caller alternative.
        let old_farthest = context.farthest;
        let old_frames = context.diagnostic_frames.clone();
        let old_expected = std::mem::take(&mut context.expected);
        // The call selects its own failed rule invocation (#703).
        let rule_call = context.begin_rule_call();
        context.farthest = context.position;
        // The child starts with both cursors at the caller's consumed position, as Java's
        // SharedGrammarCalls does; the caller's matched reach is restored with `cursor`.
        context.matched_position = context.position;
        let parsed = context.parse_shared_grammar(&grammar.grammar, root, grammar.whitespace);
        let end = context.position();
        let retained = *context.state::<usize>(BUDGET).unwrap();
        let tree = parsed
            .as_ref()
            .ok()
            .and_then(|value| value.root_node())
            .and_then(|node| context.tree(node));
        // The inner cut stays inside the call, so its message must not reach the local error.
        context.raised = None;
        let local_error = context.failure();
        let succeeded = parsed.is_ok()
            && end > start
            && tree
                .as_ref()
                .is_some_and(|tree| tree.recoveries().is_empty());
        // A limit inside the call saw only the call's own failures (#1194).
        context.keep_syntax_before_limit(old_farthest, &old_expected);
        if succeeded {
            context.farthest = old_farthest;
            context.expected = old_expected;
            context.diagnostic_frames = old_frames;
        } else if old_farthest > context.farthest {
            context.farthest = old_farthest;
            context.expected = old_expected;
        } else if old_farthest == context.farthest {
            for expected in old_expected {
                if !context.expected.contains(&expected) {
                    context.expected.push(expected);
                }
            }
        }
        context.end_rule_call(rule_call, succeeded);
        context.nodes = nodes;
        context.captures = captures;
        context.state = state;
        context.scopes = scopes;
        context.recoveries = recoveries;
        context.tokens = tokens;
        context.names_state = names;
        context.lexing = lexing;
        context.token_stream_scope = token_stream_scope;
        context.raised = raised;
        context.rule_stacks.raised = raised_rules;
        context.position = cursor.0;
        context.matched_position = cursor.1;
        if parsed.is_err() {
            return Err(Failure {
                kind: FailureKind::Syntax,
                error: local_error,
            });
        }
        let tree =
            tree.ok_or_else(|| fail(FailureKind::Unsupported, start, "one shared entry CST root"))?;
        if !tree.recoveries().is_empty() {
            return Err(fail(
                FailureKind::Recovery,
                tree.recoveries()[0].span.start,
                "strict shared entry without recovery",
            ));
        }
        if end <= start {
            return Err(fail(FailureKind::Limit, start, "nonempty shared entry"));
        }
        let span = Span { start, end };
        let node = context
            .add_token_node(
                crate::VALUE_BOUNDARY_RULE,
                token::TokenKind::Consumed,
                token::TokenSource::Input(span),
            )
            .ok_or_else(|| fail(FailureKind::Limit, start, "shared call token capacity"))?;
        context.set_state(BUDGET, retained);
        Rc::make_mut(&mut context.tokens).calls.insert(
            node.index(),
            Call {
                language: language.clone(),
                span,
                tree: Box::new(tree),
            },
        );
        assert!(context.advance(end - start));
        Ok(ParseMatch {
            span,
            nodes: vec![node.index()],
            captures: vec![],
        })
    }
    /// Existing UBNF ADAPTER functions can directly return this ordinary parser result.
    pub fn parse(&self, context: &mut ParseContext<'_>, language: &Language) -> crate::ParseResult {
        self.call(context, language)
            .map_err(|failure| failure.error)
    }
}
impl Tree {
    /// Metadata is owned by this retained tree and follows the selected opaque CST node.
    pub fn shared_call(&self, node: usize) -> Option<&Call> {
        self.tokens.calls.get(&node)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexical::{LexicalExpression, Op};
    use crate::lexing::{Mode, Options, Session, Terminal};
    use crate::{Expr, Rule};
    use std::sync::Arc;

    #[test]
    fn direct_entry_isolates_and_restores_existing_lexical_session_without_outer_rules() {
        let language = Language {
            id: "child".into(),
            package_id: "example/child".into(),
            version: "1".into(),
            grammar: "Child".into(),
            entry: "Root".into(),
        };
        let registry = Registry::new(HashMap::from([(
            language.clone(),
            CstGrammar {
                name: "Child".into(),
                grammar: Arc::from(vec![Rule {
                    name: "Root",
                    expression: Expr::literal("a").then(Expr::literal("b")),
                }]),
                entries: HashMap::from([("Root".into(), 0)]),
                bindings: vec![],
                whitespace: false,
            },
        )]))
        .unwrap();
        for mode in [
            Mode::Direct,
            Mode::TriviaCache,
            Mode::TokensLazy,
            Mode::TokensEager,
        ] {
            for source in ["ab!", "ax!"] {
                let mut context = ParseContext::new(source);
                context.lexing = Some(
                    Session::new(
                        source,
                        Options {
                            mode,
                            preserve_trivia: true,
                        },
                        Arc::from(vec![Terminal {
                            name: "!",
                            literal: true,
                            expression: LexicalExpression {
                                op: Op::LITERAL,
                                text: "!",
                                min: 0,
                                max: 0,
                                children: vec![],
                            },
                        }]),
                        false,
                    )
                    .unwrap(),
                );
                let before = context.lexing.as_ref().unwrap().metrics();
                let result = registry.call(&mut context, &language);
                assert_eq!(result.is_ok(), source == "ab!");
                let after = context.lexing.as_ref().unwrap().metrics();
                assert_eq!(after.terminal_evaluations, before.terminal_evaluations);
                assert_eq!(after.inventory_evaluations, before.inventory_evaluations);
                assert_eq!(context.position(), if source == "ab!" { 2 } else { 0 });
                let consumed = context.position();
                if result.is_ok() {
                    context.parse(&Expr::literal("!")).unwrap();
                    assert_eq!(context.position(), 3);
                }
                let label = match mode {
                    Mode::Direct => "DIRECT",
                    Mode::TriviaCache => "TRIVIA_CACHE",
                    Mode::TokensLazy => "TOKENS_LAZY",
                    Mode::TokensEager => "TOKENS_EAGER",
                };
                println!(
                    "SHARED_SESSION\t{label}\t{source}\t{}\t{consumed}\t{}\t{}\t{}",
                    result.is_ok(),
                    context.position(),
                    after.terminal_evaluations - before.terminal_evaluations,
                    after.inventory_evaluations - before.inventory_evaluations
                );
            }
        }
    }
}
