package org.unlaxer.dsl;

import org.unlaxer.dsl.bootstrap.UBNFAST.TransparentElement;

import java.util.ArrayList;
import java.util.Comparator;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Set;
import org.unlaxer.dsl.bootstrap.UBNFAST.*;
import org.unlaxer.dsl.bootstrap.UBNFMapper;
import org.unlaxer.dsl.bootstrap.UBNFSourceSnapshot;
import org.unlaxer.dsl.bootstrap.UBNFSourceSnapshot.Span;
import org.unlaxer.dsl.bootstrap.TokenAdapterRegistry;
import org.unlaxer.dsl.bootstrap.TokenContractRegistry;
import org.unlaxer.dsl.codegen.GrammarValidator;
import org.unlaxer.dsl.codegen.rust.RustGrammarLowering;

/** Read-only analysis of one UBNF source for one generation target. */
public final class PortabilityCheck {
    private PortabilityCheck() {}

    /** {@code source} is the source ID of a {@code span} in an imported grammar, otherwise null (#1065). */
    public record Diagnostic(String code, Span span, String subject, String source) {
        public Diagnostic(String code, Span span, String subject) { this(code, span, subject, null); }
        public String severity() { return "error"; }
        @Override public String toString() {
            return "Diagnostic[code=" + code + (source == null ? "" : ", source=" + source) + ", span=" + span
                + ", subject=" + subject + "]";
        }
    }
    public record Result(boolean portable, String structure, List<Diagnostic> diagnostics) {}
    /** Generation target; the one-argument entry points keep analyzing Rust. */
    public enum Target { RUST, JAVA }

    public static Result check(String source) { return check(source, Target.RUST); }

    public static Result check(String source, Target target) {
        UBNFSourceSnapshot snapshot;
        try {
            snapshot = UBNFMapper.parseWithSource(source);
        } catch (org.unlaxer.dsl.bootstrap.RegexRetirement.MigrationException error) {
            return new Result(false, "unavailable", List.of(new Diagnostic(
                org.unlaxer.dsl.bootstrap.RegexRetirement.CODE, new Span(error.start(), error.end()),
                org.unlaxer.dsl.bootstrap.RegexRetirement.MESSAGE)));
        } catch (org.unlaxer.dsl.bootstrap.ParameterizedRules.ExpansionException error) {
            return new Result(false, "unavailable", List.of(new Diagnostic(
                error.code(), new Span(error.start(), error.end()), error.diagnostic())));
        } catch (IllegalArgumentException error) {
            return new Result(false, "unavailable", List.of(new Diagnostic("P-SYNTAX", null, "UBNF syntax")));
        }
        return check(snapshot, snapshot.ast(), target);
    }

    /** File API opts into local module loading; the String API remains I/O-free. */
    public static Result checkFile(java.nio.file.Path path) throws java.io.IOException {
        return checkFile(path, Target.RUST);
    }

    public static Result checkFile(java.nio.file.Path path, Target target) throws java.io.IOException {
        path = path.toAbsolutePath().normalize();
        UBNFSourceSnapshot snapshot;
        try {
            snapshot = UBNFMapper.parseWithSource(java.nio.file.Files.readString(path));
        } catch (org.unlaxer.dsl.bootstrap.RegexRetirement.MigrationException error) {
            return new Result(false, "unavailable", List.of(new Diagnostic(
                org.unlaxer.dsl.bootstrap.RegexRetirement.CODE, new Span(error.start(), error.end()),
                org.unlaxer.dsl.bootstrap.RegexRetirement.MESSAGE)));
        } catch (org.unlaxer.dsl.bootstrap.ParameterizedRules.ExpansionException error) {
            return new Result(false, "unavailable", List.of(new Diagnostic(
                error.code(), new Span(error.start(), error.end()), error.diagnostic())));
        } catch (IllegalArgumentException error) {
            return new Result(false, "unavailable", List.of(new Diagnostic("P-SYNTAX", null, "UBNF syntax")));
        }
        if (snapshot.ast().grammars().stream().noneMatch(g -> !g.imports().isEmpty()
                && g.settings().stream().anyMatch(s -> s.key().equals("ubnf")
                    && s.value() instanceof StringSettingValue v && v.value().equals("v2"))))
            return check(snapshot, snapshot.ast(), target);
        try {
            var linked = org.unlaxer.dsl.bootstrap.UBNFModuleLoader.resolveWithSource(
                snapshot, path, org.unlaxer.dsl.bootstrap.UBNFPackageResolver.diskReader());
            return check(linked, linked.ast(), target);
        } catch (IllegalArgumentException | java.io.IOException error) {
            return new Result(false, "blocked", List.of(new Diagnostic("P-MODULE", null, "UBNF module resolution")));
        }
    }

    private static Result check(UBNFSourceSnapshot snapshot, org.unlaxer.dsl.bootstrap.UBNFAST.UBNFFile file, Target target) {
        return target == Target.JAVA ? JavaTargetCheck.check(snapshot, file) : check(snapshot, file);
    }

    public static Result check(UBNFSourceSnapshot snapshot, org.unlaxer.dsl.bootstrap.UBNFAST.UBNFFile file) {
        List<Diagnostic> diagnostics = new ArrayList<>();
        List<GrammarDecl> grammars = file.grammars();
        if (grammars.isEmpty()) add(diagnostics, "P-GRAMMAR-COUNT", snapshot, snapshot.ast(), "expected one grammar");
        for (GrammarDecl grammar : grammars)
            if (!org.unlaxer.dsl.codegen.GrammarFileLayout.validName(grammar))
                add(diagnostics, "P-GRAMMAR-NAME", snapshot, grammar, grammar.name());
        for (var collision : org.unlaxer.dsl.codegen.GrammarFileLayout.collisions(file))
            add(diagnostics, "P-OUTPUT-COLLISION", snapshot, collision.grammar(), collision.module());
        for (GrammarDecl grammar : grammars) scanGrammar(grammar, snapshot, diagnostics);
        if (!diagnostics.isEmpty()) return result(false, "blocked", diagnostics);

        for (GrammarDecl grammar : grammars) {
            try {
                // Lowering is a pure IR conversion. The common validator's token
                // suggestion path is excluded to avoid probing Java classes.
                RustGrammarLowering.lower(grammar);
                boolean invalid = GrammarValidator.validateWithoutClassLoading(grammar).stream()
                    .anyMatch(issue -> "ERROR".equals(issue.severity()));
                invalid |= grammar.rules().stream().anyMatch(rule ->
                    rule.annotations().stream().anyMatch(annotation -> annotation instanceof LeftAssocAnnotation
                        || annotation instanceof RightAssocAnnotation)
                        && rule.annotations().stream().noneMatch(annotation -> annotation instanceof PrecedenceAnnotation));
                if (invalid) add(diagnostics, "P-STRUCTURE", snapshot, grammar, "Rust structural constraints");
            } catch (RuntimeException error) {
                var nestedIssues = error.getMessage() != null && error.getMessage().contains("E-NESTED-SHAPE")
                    ? org.unlaxer.dsl.codegen.NestedCaptures.problems(grammar) : List.<GrammarValidator.ValidationIssue>of();
                var commonRule=org.unlaxer.dsl.codegen.CommonFieldSchema.errorRule(error);
                if(!nestedIssues.isEmpty()) {
                    var origin=grammar.rules().stream().filter(r->r.name().equals(nestedIssues.get(0).rule())).findFirst().orElseThrow();
                    add(diagnostics,"P-NESTED-SHAPE",snapshot,origin,"nested capture schema");
                } else if(commonRule.isPresent()) {
                    var origin=grammar.rules().stream().filter(r->r.name().equals(commonRule.get())).findFirst().orElseThrow();
                    add(diagnostics,"P-COMMONFIELD",snapshot,origin,"commonField schema");
                } else add(diagnostics, "P-STRUCTURE", snapshot, grammar, "Rust structural constraints");
            }
        }
        return diagnostics.isEmpty() ? result(true, "passed", diagnostics) : result(false, "failed", diagnostics);
    }

    static Result result(boolean portable, String structure, List<Diagnostic> diagnostics) {
        Set<Diagnostic> unique = new LinkedHashSet<>(diagnostics);
        List<Diagnostic> ordered = new ArrayList<>(unique);
        // Root positions first, then each imported source, then unlocated diagnostics. Source IDs
        // are ordered by code point, as the native check orders UTF-8 strings.
        ordered.sort(Comparator.comparing((Diagnostic d) -> d.span() == null)
            .thenComparing(d -> d.source() == null ? new int[0] : d.source().codePoints().toArray(), java.util.Arrays::compare)
            .thenComparingInt(d -> d.span() == null ? Integer.MAX_VALUE : d.span().start())
            .thenComparingInt(d -> d.span() == null ? Integer.MAX_VALUE : d.span().end())
            .thenComparing(Diagnostic::code).thenComparing(Diagnostic::subject));
        return new Result(portable, structure, List.copyOf(ordered));
    }

    static void add(List<Diagnostic> out, String code, UBNFSourceSnapshot snapshot, Object node, String subject) {
        var imported = snapshot.importedOriginOf(node);
        if (imported.isPresent()) out.add(new Diagnostic(code, imported.get().span(), subject, imported.get().source().id()));
        else out.add(new Diagnostic(code, snapshot.spanOf(node).orElse(null), subject));
    }

    private static void scanGrammar(GrammarDecl grammar, UBNFSourceSnapshot snapshot, List<Diagnostic> out) {
        for (TokenAdapterRegistry.Diagnostic issue : TokenAdapterRegistry.build(grammar, snapshot).diagnostics()) {
            out.add(new Diagnostic(issue.code(), issue.span(), issue.subject()));
        }
        for (TokenContractRegistry.Diagnostic issue : TokenContractRegistry.build(grammar, snapshot).diagnostics()) {
            out.add(new Diagnostic(issue.code(), issue.span(), issue.subject()));
        }
        for (var issue : org.unlaxer.dsl.codegen.LexicalContexts.problems(grammar))
            add(out, issue.code(), snapshot, issue.node(), issue.subject());
        for (var issue : org.unlaxer.dsl.codegen.TokenStreamGrammar.problems(grammar))
            add(out, issue.code(), snapshot, issue.node(), issue.subject());
        for (var issue : org.unlaxer.dsl.codegen.Indentations.problems(grammar))
            add(out, issue.code(), snapshot, issue.node(), issue.subject());
        for (var problem : org.unlaxer.dsl.codegen.RaisingOperators.problems(grammar))
            add(out, problem.code(), snapshot, problem.element(), problem.subject());
        for (var issue : org.unlaxer.dsl.codegen.GlobalComment.problems(grammar))
            add(out, issue.code(), snapshot, issue.node(), issue.subject());
        for (ImportDecl decl : grammar.imports()) add(out, "P-IMPORT", snapshot, decl, decl.path());
        for (GlobalSetting setting : grammar.settings()) {
            // @comment has its own E-COMMENT-* diagnostics, including the block form check.
            if (!Set.of("whitespace", "package", "memoSafeToken", "tokenAdapter", "tokenContract", "ubnf", "feature", "tokenStream", "embedded", "embedding", "comment", "indentation", "automaticSemicolon", "literalBoundary").contains(setting.key())
                || (setting.value() instanceof BlockSettingValue && !Set.of("tokenAdapter", "tokenContract", "embedded", "comment").contains(setting.key()))) {
                add(out, "P-SETTING", snapshot, setting, setting.key());
            }
            if (setting.key().equals("whitespace") && setting.value() instanceof StringSettingValue value
                && !whitespaceStyle(grammar, value.value())) {
                add(out, "P-WHITESPACE", snapshot, value, value.value());
            }
        }
        for (TokenDecl token : grammar.tokens()) {
            if (org.unlaxer.dsl.bootstrap.RegexRetirement.retired(token)) {
                add(out, org.unlaxer.dsl.bootstrap.RegexRetirement.CODE, snapshot, token,
                    org.unlaxer.dsl.bootstrap.RegexRetirement.MESSAGE);
            } else if (token instanceof TokenDecl.Simple simple && !RustGrammarLowering.supportsSimpleToken(simple.parserClass())) {
                add(out, "P-EXTERNAL-TOKEN", snapshot, token, simple.parserClass());
            }
        }
        for (RuleDecl rule : grammar.rules()) {
            boolean skip = rule.annotations().stream().anyMatch(a -> a instanceof SkipAnnotation || a instanceof EnumAnnotation);
            for (Annotation annotation : rule.annotations()) {
                if (!(skip && annotation instanceof MappingAnnotation)) scanAnnotation(grammar, annotation, snapshot, out);
            }
            scanBody(rule.body(), snapshot, out);
        }
    }

    private static boolean whitespaceStyle(GrammarDecl grammar, String style) {
        try { org.unlaxer.dsl.bootstrap.WhitespaceDefinitions.resolve(style,
            org.unlaxer.dsl.bootstrap.LexicalCompiler.compile(grammar)); return true; }
        catch (IllegalArgumentException error) { return false; }
    }

    private static boolean identifier(String value) {
        return value.matches("[A-Za-z][A-Za-z0-9_]*") && !Set.of("Self", "self", "super", "crate").contains(value);
    }

    private static void scanAnnotation(GrammarDecl grammar, Annotation annotation, UBNFSourceSnapshot snapshot, List<Diagnostic> out) {
        // A Simple annotation is generated as if absent, like Java; SimpleAnnotations.warnings
        // reports the ignored ones as W-ANNOTATION-IGNORED (#715), so P-ANNOTATION is no longer issued.

        if (annotation instanceof MappingAnnotation mapping) {
            if (!identifier(org.unlaxer.dsl.codegen.CommonFieldSchema.rustName(mapping.className()))) add(out, "P-MAPPING-TYPE", snapshot, annotation, mapping.className());
            for (String param : mapping.paramNames()) {
                if (!identifier(param) || Set.of("span", "semantics").contains(param)) {
                    add(out, "P-FIELD-NAME", snapshot, annotation, param);
                }
            }
        } else if (annotation instanceof WhitespaceAnnotation whitespace) {
            String style = whitespace.style().orElse("javaStyle");
            if (!whitespaceStyle(grammar, style)) add(out, "P-WHITESPACE", snapshot, annotation, style);
        } else if (annotation instanceof InterleaveAnnotation interleave) {
            String profile = interleave.profile().trim();
            if (!profile.equals("javaStyle") && !profile.equals("commentsAndSpaces")) {
                add(out, "P-INTERLEAVE", snapshot, annotation, interleave.profile());
            }
        } else if (annotation instanceof ScopeTreeAnnotation scope) {
            String mode = scope.mode().trim();
            if (!mode.equals("lexical") && !mode.equals("dynamic")) {
                add(out, "P-SCOPE-MODE", snapshot, annotation, scope.mode());
            }
        }
    }

    private static void scanBody(RuleBody body, UBNFSourceSnapshot snapshot, List<Diagnostic> out) {
        if (body instanceof ChoiceBody choice) {
            for (SequenceBody alternative : choice.alternatives()) scanBody(alternative, snapshot, out);
        } else if (body instanceof SequenceBody sequence) {
            for (AnnotatedElement element : sequence.elements()) {
                scanAtomic(element.element(), snapshot, out);
            }
        }
    }

    private static void scanAtomic(AtomicElement atomic, UBNFSourceSnapshot snapshot, List<Diagnostic> out) {
        if (atomic instanceof RuleRefElement ref && ref.namespace().isPresent()) {
            add(out, "P-QUALIFIED-REFERENCE", snapshot, atomic, ref.namespace().get() + "." + ref.name());
        } else if (atomic instanceof TransparentElement group) {
            scanBody(group.body(), snapshot, out);
        } else if (atomic instanceof OptionalElement optional) {
            scanBody(optional.body(), snapshot, out);
        } else if (atomic instanceof RepeatElement repeat) {
            scanBody(repeat.body(), snapshot, out);
        } else if (atomic instanceof OneOrMoreElement repeat) {
            scanAtomic(repeat.body(), snapshot, out);
        } else if (atomic instanceof BoundedRepeatElement repeat) {
            scanAtomic(repeat.body(), snapshot, out);
        } else if (atomic instanceof SeparatedElement separated) {
            scanAtomic(separated.element(), snapshot, out);
            scanAtomic(separated.separator(), snapshot, out);
        }
    }
}
