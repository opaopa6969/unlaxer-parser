package org.unlaxer.dsl;

import java.io.IOException;
import java.io.PrintStream;
import java.nio.file.Files;
import java.nio.file.Path;

/** CLI for the analysis service. */
final class ServeCommand {
    private static final String USAGE = "Usage: unlaxer serve (--stdio | --http <port>) [--output-root <directory>]";

    private ServeCommand() {}

    static int run(String[] args, PrintStream out, PrintStream err) {
        if (args.length == 2 && args[1].equals("--help")) {
            out.println(USAGE);
            return CodegenMain.EXIT_OK;
        }
        int length = args.length;
        Path root = null;
        // The only directory a request may write into is chosen here, by the operator (#1117).
        if (length == 4 || length == 5) {
            if (!args[length - 2].equals("--output-root") || args[length - 1].isEmpty()) {
                err.println(USAGE);
                return CodegenMain.EXIT_CLI_ERROR;
            }
            Path given = Path.of(args[length - 1]);
            if (!Files.isDirectory(given)) {
                err.println("output root must be an existing directory: " + args[length - 1]);
                return CodegenMain.EXIT_CLI_ERROR;
            }
            try {
                root = given.toRealPath();
            } catch (IOException error) {
                err.println("I/O error: " + error.getMessage());
                return CodegenMain.EXIT_GENERATION_ERROR;
            }
            length -= 2;
        }
        try {
            if (length == 2 && args[1].equals("--stdio")) {
                AnalysisService.stdio(System.in, out, root);
                return CodegenMain.EXIT_OK;
            }
            if (length == 3 && args[1].equals("--http") && args[2].matches("[0-9]{1,5}")
                    && Integer.parseInt(args[2]) <= 65535) {
                // The server's own threads keep the process alive after this returns.
                AnalysisService.http(Integer.parseInt(args[2]), out, root);
                return CodegenMain.EXIT_OK;
            }
        } catch (IOException error) {
            err.println("I/O error: " + error.getMessage());
            return CodegenMain.EXIT_GENERATION_ERROR;
        }
        err.println(USAGE);
        return CodegenMain.EXIT_CLI_ERROR;
    }
}
