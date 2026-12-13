package org.unlaxer.dsl;

import java.io.IOException;
import java.io.PrintStream;
import java.nio.file.Files;
import java.nio.file.InvalidPathException;
import java.nio.file.Path;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.Optional;
import java.util.Set;
import org.unlaxer.dsl.bootstrap.UBNFAST.UBNFFile;
import org.unlaxer.dsl.bootstrap.UBNFModuleLoader;
import org.unlaxer.dsl.tooling.ForestSelection;
import org.unlaxer.dsl.tooling.ParseForest;

/** CLI for the general context-free analysis. */
final class ParseForestCommand {
    private static final String USAGE = "Usage: unlaxer forest --grammar <file.ubnf> --input <file> [--entry <rule>]"
        + " [--max-steps <n>] [--max-nodes <n>] [--max-alternatives <n>] [--select [--prefer <rule>=<n>]... [--claim <rule>=<literal>]... [--names <file.json>]]";
    private static final Set<String> OPTIONS = Set.of("--grammar", "--input", "--entry",
        "--max-steps", "--max-nodes", "--max-alternatives", "--names");

    private ParseForestCommand() {}

    static int run(String[] args, PrintStream out, PrintStream err) {
        if (args.length == 2 && "--help".equals(args[1])) {
            out.println(USAGE);
            return CodegenMain.EXIT_OK;
        }
        Map<String, String> options = new HashMap<>();
        Map<String, Integer> prefer = new LinkedHashMap<>();
        Map<String, String> claims = new LinkedHashMap<>();
        boolean select = false;
        ParseForest.Limits limits;
        try {
            for (int i = 1; i < args.length; i += 2) {
                if (args[i].equals("--select") && !select) {
                    select = true;
                    i--;
                    continue;
                }
                boolean known = OPTIONS.contains(args[i]) || args[i].equals("--prefer") || args[i].equals("--claim");
                if (!known || i + 1 == args.length || args[i + 1].isEmpty() || args[i + 1].startsWith("--")) {
                    throw new IllegalArgumentException();
                }
                if (args[i].equals("--prefer")) prefer(prefer, args[i + 1]);
                else if (args[i].equals("--claim")) claim(claims, args[i + 1]);
                else if (options.put(args[i], args[i + 1]) != null) throw new IllegalArgumentException();
            }
            if (!options.containsKey("--grammar") || !options.containsKey("--input") || !select && (!prefer.isEmpty() || !claims.isEmpty() || options.containsKey("--names"))) {
                throw new IllegalArgumentException();
            }
            limits = new ParseForest.Limits(limit(options, "--max-steps", ParseForest.Limits.DEFAULT.steps()),
                limit(options, "--max-nodes", ParseForest.Limits.DEFAULT.nodes()),
                limit(options, "--max-alternatives", ParseForest.Limits.DEFAULT.alternatives()));
        } catch (IllegalArgumentException error) {
            err.println(USAGE);
            return CodegenMain.EXIT_CLI_ERROR;
        }
        try {
            Path grammar = Path.of(options.get("--grammar")).toAbsolutePath().normalize();
            Files.readString(grammar);
            String input = Files.readString(Path.of(options.get("--input")));
            Optional<ForestSelection.Names> names = Optional.empty();
            if (options.containsKey("--names")) {
                String json;
                try {
                    json = Files.readString(Path.of(options.get("--names")));
                } catch (IOException | InvalidPathException error) {
                    err.println("invalid --names: cannot read name table");
                    return CodegenMain.EXIT_CLI_ERROR;
                }
                try {
                    names = Optional.of(ForestSelection.names(json));
                } catch (IllegalArgumentException error) {
                    err.println("invalid --names: " + error.getMessage());
                    return CodegenMain.EXIT_CLI_ERROR;
                }
            }
            Optional<UBNFFile> file = load(grammar, err);
            ParseForest.Outcome outcome = new ParseForest.InvalidGrammar();
            if (file.isPresent()) {
                // With a name table, @namePredicate narrows the selection, not the candidates.
                UBNFFile candidates = file.get();
                if (names.isPresent()) {
                    try {
                        ForestSelection.require(candidates, names.get());
                    } catch (IllegalArgumentException error) {
                        err.println("invalid --names: " + error.getMessage());
                        return CodegenMain.EXIT_CLI_ERROR;
                    }
                    candidates = ForestSelection.withoutNamePredicates(candidates);
                }
                outcome = ParseForest.parse(candidates, Optional.ofNullable(options.get("--entry")), input, limits);
            }
            if (!select || outcome instanceof ParseForest.Unsupported || outcome instanceof ParseForest.InvalidGrammar) {
                out.println(outcome.toJson());
                return outcome instanceof ParseForest.Accepted ? CodegenMain.EXIT_OK : CodegenMain.EXIT_VALIDATION_ERROR;
            }
            ForestSelection.Rules rules;
            try {
                rules = ForestSelection.claim(ForestSelection.rules(file.get(), prefer), file.get(), claims);
            } catch (ForestSelection.UnsupportedException error) {
                out.println(new ParseForest.Unsupported(error.subject()).toJson());
                return CodegenMain.EXIT_VALIDATION_ERROR;
            }
            if (!(outcome instanceof ParseForest.Accepted accepted)) {
                out.println(outcome.toJson());
                return CodegenMain.EXIT_VALIDATION_ERROR;
            }
            // The selection is the last member of the forest object; the forest itself is unchanged.
            ForestSelection.Named named = ForestSelection.selectNamed(rules, accepted, limits, names, input);
            ForestSelection.Selection selection = named.selection();
            String chosen = selection.toJson();
            if (names.isPresent()) {
                chosen = chosen.substring(0, chosen.length() - 1) + ",\"names\":"
                    + ForestSelection.NameCheck.toJson(named.names()) + "}";
            }
            if (selection instanceof ForestSelection.Selected selected) {
                chosen = chosen.substring(0, chosen.length() - 1) + ",\"value\":"
                    + ForestSelection.value(rules, selected, input).toJson() + "}";
            }
            String forest = accepted.toJson();
            out.println(forest.substring(0, forest.length() - 1) + ",\"selection\":" + chosen + "}");
            return selection instanceof ForestSelection.Selected ? CodegenMain.EXIT_OK
                : CodegenMain.EXIT_VALIDATION_ERROR;
        } catch (IOException | InvalidPathException error) {
            err.println("I/O error: " + error.getMessage());
            return CodegenMain.EXIT_GENERATION_ERROR;
        }
    }

    private static Optional<UBNFFile> load(Path grammar, PrintStream err) {
        try {
            return Optional.of(UBNFModuleLoader.load(grammar));
        } catch (IOException | IllegalArgumentException error) {
            err.println(error.getMessage());
            return Optional.empty();
        }
    }

    /** {@code rule=n}, once per rule. */
    private static void prefer(Map<String, Integer> prefer, String value) {
        int at = value.indexOf('=');
        String number = value.substring(at + 1);
        if (at < 1 || number.isEmpty() || number.length() > 9 || !number.chars().allMatch(c -> c >= '0' && c <= '9')
                || prefer.put(value.substring(0, at), Integer.parseInt(number)) != null) {
            throw new IllegalArgumentException();
        }
    }

    /** {@code rule=literal}, once per rule. */
    private static void claim(Map<String, String> claims, String value) {
        int at = value.indexOf('=');
        if (at < 1 || at == value.length() - 1 || claims.put(value.substring(0, at), value.substring(at + 1)) != null) {
            throw new IllegalArgumentException();
        }
    }

    private static int limit(Map<String, String> options, String name, int defaultValue) {
        String value = options.get(name);
        if (value == null) return defaultValue;
        if (!value.chars().allMatch(c -> c >= '0' && c <= '9')) throw new IllegalArgumentException();
        int limit = Integer.parseInt(value);
        if (limit < 1) throw new IllegalArgumentException();
        return limit;
    }
}
