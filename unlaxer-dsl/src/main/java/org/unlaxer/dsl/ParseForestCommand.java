package org.unlaxer.dsl;

import java.io.IOException;
import java.io.PrintStream;
import java.nio.file.Files;
import java.nio.file.InvalidPathException;
import java.nio.file.Path;
import java.util.HashMap;
import java.util.Map;
import java.util.Optional;
import java.util.Set;
import org.unlaxer.dsl.bootstrap.UBNFAST.UBNFFile;
import org.unlaxer.dsl.bootstrap.UBNFModuleLoader;
import org.unlaxer.dsl.tooling.ParseForest;

/** CLI for the general context-free analysis. */
final class ParseForestCommand {
    private static final String USAGE = "Usage: unlaxer forest --grammar <file.ubnf> --input <file> [--entry <rule>]"
        + " [--max-steps <n>] [--max-nodes <n>] [--max-alternatives <n>]";
    private static final Set<String> OPTIONS = Set.of("--grammar", "--input", "--entry",
        "--max-steps", "--max-nodes", "--max-alternatives");

    private ParseForestCommand() {}

    static int run(String[] args, PrintStream out, PrintStream err) {
        if (args.length == 2 && "--help".equals(args[1])) {
            out.println(USAGE);
            return CodegenMain.EXIT_OK;
        }
        Map<String, String> options = new HashMap<>();
        ParseForest.Limits limits;
        try {
            for (int i = 1; i < args.length; i += 2) {
                if (!OPTIONS.contains(args[i]) || i + 1 == args.length || args[i + 1].isEmpty()
                        || args[i + 1].startsWith("--") || options.put(args[i], args[i + 1]) != null) {
                    throw new IllegalArgumentException();
                }
            }
            if (!options.containsKey("--grammar") || !options.containsKey("--input")) {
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
            Optional<UBNFFile> file = load(grammar, err);
            ParseForest.Outcome outcome = file.isEmpty() ? new ParseForest.InvalidGrammar()
                : ParseForest.parse(file.get(), Optional.ofNullable(options.get("--entry")), input, limits);
            out.println(outcome.toJson());
            return outcome instanceof ParseForest.Accepted ? CodegenMain.EXIT_OK : CodegenMain.EXIT_VALIDATION_ERROR;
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

    private static int limit(Map<String, String> options, String name, int defaultValue) {
        String value = options.get(name);
        if (value == null) return defaultValue;
        if (!value.chars().allMatch(c -> c >= '0' && c <= '9')) throw new IllegalArgumentException();
        int limit = Integer.parseInt(value);
        if (limit < 1) throw new IllegalArgumentException();
        return limit;
    }
}
