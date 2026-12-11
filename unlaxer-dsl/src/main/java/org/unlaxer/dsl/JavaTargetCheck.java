package org.unlaxer.dsl;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import org.unlaxer.dsl.bootstrap.UBNFAST.GrammarDecl;
import org.unlaxer.dsl.bootstrap.UBNFAST.StringSettingValue;
import org.unlaxer.dsl.bootstrap.UBNFAST.UBNFFile;
import org.unlaxer.dsl.bootstrap.UBNFSourceSnapshot;
import org.unlaxer.dsl.codegen.ASTGenerator;
import org.unlaxer.dsl.codegen.CodeGenerator;
import org.unlaxer.dsl.codegen.EvaluatorGenerator;
import org.unlaxer.dsl.codegen.GrammarFileLayout;
import org.unlaxer.dsl.codegen.GrammarValidator;
import org.unlaxer.dsl.codegen.MapperGenerator;
import org.unlaxer.dsl.codegen.ParserGenerator;

/**
 * Whether the Java generators accept a grammar file, without writing anything (#1068).
 *
 * <p>The order is the Java CLI's: file layout, every grammar's validator errors, then the four base
 * artifacts emitted in memory. The result does not depend on the host's class path: a token class
 * outside Unlaxer's own parsers is an external binding that neither host inspects.
 */
final class JavaTargetCheck {
    private JavaTargetCheck() {}

    /** Package prefixes of the parser classes that ship with Unlaxer. */
    static final List<String> BUNDLED = List.of("org.unlaxer.parser.", "org.unlaxer.dsl.runtime.");

    static PortabilityCheck.Result check(UBNFSourceSnapshot snapshot, UBNFFile file) {
        List<PortabilityCheck.Diagnostic> diagnostics = new ArrayList<>();
        if (file.grammars().isEmpty())
            PortabilityCheck.add(diagnostics, "P-GRAMMAR-COUNT", snapshot, snapshot.ast(), "expected one grammar");
        for (GrammarDecl grammar : file.grammars())
            if (!GrammarFileLayout.validName(grammar))
                PortabilityCheck.add(diagnostics, "P-GRAMMAR-NAME", snapshot, grammar, grammar.name());
        collisions(file, snapshot, diagnostics);
        if (!diagnostics.isEmpty()) return PortabilityCheck.result(false, "blocked", diagnostics);

        for (GrammarDecl grammar : file.grammars()) {
            List<GrammarValidator.ValidationIssue> issues;
            try {
                issues = GrammarValidator.validate(grammar);
            } catch (RuntimeException rejected) {
                // Some schema analyses abort the validator itself; the Java CLI fails there too.
                PortabilityCheck.add(diagnostics, "P-STRUCTURE", snapshot, grammar, "Java structural constraints");
                continue;
            }
            for (var issue : issues) {
                if (!"ERROR".equals(issue.severity()) || external(issue)) continue;
                Object node = grammar.rules().stream().filter(rule -> rule.name().equals(issue.rule()))
                    .map(Object.class::cast).findFirst().orElse(grammar);
                PortabilityCheck.add(diagnostics, issue.code(), snapshot, node,
                    node == grammar ? grammar.name() : issue.rule());
            }
        }
        // Emission starts only when every grammar is valid, like the Java CLI.
        if (diagnostics.isEmpty()) {
            for (GrammarDecl grammar : file.grammars()) {
                try {
                    for (CodeGenerator generator : generators(grammar)) generator.generate(grammar);
                } catch (RuntimeException rejected) {
                    PortabilityCheck.add(diagnostics, "P-STRUCTURE", snapshot, grammar, "Java structural constraints");
                }
            }
        }
        return diagnostics.isEmpty() ? PortabilityCheck.result(true, "passed", diagnostics)
            : PortabilityCheck.result(false, "failed", diagnostics);
    }

    /** The parser emitter repeats the final-class test, so leave it out for an external final class. */
    private static List<CodeGenerator> generators(GrammarDecl grammar) {
        List<CodeGenerator> result = new ArrayList<>(List.of(
            new ASTGenerator(), new MapperGenerator(), new EvaluatorGenerator()));
        if (GrammarValidator.validateJavaTokenBindings(grammar).isEmpty()) result.add(1, new ParserGenerator());
        return result;
    }

    private static boolean external(GrammarValidator.ValidationIssue issue) {
        return issue.code().equals("E-JAVA-TOKEN-FINAL")
            && BUNDLED.stream().noneMatch(prefix -> issue.message().contains(" final class " + prefix));
    }

    /** Java destinations collide by package and case-insensitive class name, unlike Rust modules. */
    private static void collisions(UBNFFile file, UBNFSourceSnapshot snapshot,
            List<PortabilityCheck.Diagnostic> diagnostics) {
        Map<String, GrammarDecl> owners = new HashMap<>();
        for (GrammarDecl grammar : file.grammars()) {
            String packageName = grammar.settings().stream().filter(setting -> setting.key().equals("package"))
                .map(setting -> setting.value() instanceof StringSettingValue value ? value.value() : "")
                .findFirst().orElse("generated");
            if (owners.putIfAbsent(packageName + "/" + grammar.name().toLowerCase(Locale.ROOT), grammar) != null)
                PortabilityCheck.add(diagnostics, "P-OUTPUT-COLLISION", snapshot, grammar,
                    packageName + "." + grammar.name());
        }
    }
}
