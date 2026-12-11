package org.unlaxer.dsl.codegen;

import java.util.List;
import java.util.stream.Collectors;
import org.unlaxer.dsl.bootstrap.UBNFAST.GrammarDecl;
import org.unlaxer.dsl.bootstrap.UBNFSourceSnapshot;
import org.unlaxer.dsl.bootstrap.UBNFSourceSnapshot.ImportedRule;

/** Origins of imported rules in diagnostics and generated sources (docs/ubnf-rule-modules.md). */
public final class ImportedRules {
    private ImportedRules() {}

    private static List<ImportedRule> of(GrammarDecl grammar, UBNFSourceSnapshot linked) {
        return linked == null ? List.of() : linked.importedRules().stream()
            .filter(rule -> rule.grammar().equals(grammar.name())).toList();
    }

    private static String position(ImportedRule rule) {
        return rule.declaration().source().id() + " [" + rule.declaration().span().start() + ","
            + rule.declaration().span().end() + ")";
    }

    /** The root reference that imported {@code rule}; empty for a root rule. */
    public static java.util.Optional<UBNFSourceSnapshot.Span> reference(GrammarDecl grammar, String rule, UBNFSourceSnapshot linked) {
        return of(grammar, linked).stream().filter(item -> item.rule().equals(rule)).findFirst().map(ImportedRule::reference);
    }

    /** Suffix of a validation message about {@code rule}; empty for a root rule. */
    public static String suffix(GrammarDecl grammar, String rule, UBNFSourceSnapshot linked) {
        return of(grammar, linked).stream().filter(item -> item.rule().equals(rule)).findFirst()
            .map(item -> " (imported from " + position(item) + ")").orElse("");
    }

    /** Add one line per rejected imported rule to a generation failure. */
    public static RuntimeException annotate(RuntimeException error, GrammarDecl grammar, UBNFSourceSnapshot linked) {
        var rules = of(grammar, linked);
        if (rules.isEmpty() || !(error instanceof IllegalArgumentException)) return error;
        var rejected = GrammarValidator.validateWithoutClassLoading(grammar).stream()
            .filter(issue -> "ERROR".equals(issue.severity())).map(GrammarValidator.ValidationIssue::rule).toList();
        String notes = rules.stream().filter(rule -> rejected.contains(rule.rule()))
            .map(rule -> "\nnote: rule " + rule.rule() + " is imported from " + position(rule)).collect(Collectors.joining());
        return notes.isEmpty() ? error : new IllegalArgumentException(error.getMessage() + notes, error);
    }

    /** The table of a generated Rust parser; empty without imported rules. */
    public static String rustTable(GrammarDecl grammar, UBNFSourceSnapshot linked) {
        var rules = of(grammar, linked);
        return rules.isEmpty() ? "" : rules.stream().map(rule -> "    (" + org.unlaxer.dsl.codegen.rust.RustBackend.quote(rule.rule())
                + ", " + org.unlaxer.dsl.codegen.rust.RustBackend.quote(rule.declaration().source().id())
                + ", " + rule.declaration().span().start() + ", " + rule.declaration().span().end() + "),\n")
            .collect(Collectors.joining("", "\n/// UBNF rules imported from other sources: (rule, source ID, code-point start, end).\n"
                + "pub const UBNF_IMPORTED_RULES: &[(&str, &str, usize, usize)] = &[\n", "];\n"));
    }

    /** The same table as the last member of a generated Java parsers class. */
    public static CodeGenerator.GeneratedSource withJavaTable(CodeGenerator.GeneratedSource parsers,
            GrammarDecl grammar, UBNFSourceSnapshot linked) {
        var rules = of(grammar, linked);
        if (rules.isEmpty()) return parsers;
        String table = rules.stream().map(rule -> "        new UbnfImportedRule(" + quote(rule.rule()) + ", "
                + quote(rule.declaration().source().id()) + ", " + rule.declaration().span().start() + ", "
                + rule.declaration().span().end() + ")").collect(Collectors.joining(",\n", """

                    /** A UBNF rule imported from another source, with its code-point range in that source. */
                    public record UbnfImportedRule(String rule, String source, int start, int end) {}
                    public static final java.util.List<UbnfImportedRule> UBNF_IMPORTED_RULES = java.util.List.of(
                """, "\n    );\n"));
        int end = parsers.source().lastIndexOf('}');
        return new CodeGenerator.GeneratedSource(parsers.packageName(), parsers.className(),
            parsers.source().substring(0, end) + table + parsers.source().substring(end));
    }

    private static String quote(String value) {
        var out = new StringBuilder("\"");
        value.chars().forEach(unit -> {
            if (unit == '"' || unit == '\\') out.append('\\').append((char) unit);
            else if (unit < 32 || unit == 127) out.append("\\%03o".formatted(unit));
            else out.append((char) unit);
        });
        return out.append('"').toString();
    }
}
