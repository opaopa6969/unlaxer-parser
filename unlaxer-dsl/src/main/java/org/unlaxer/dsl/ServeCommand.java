package org.unlaxer.dsl;

import java.io.IOException;
import java.io.PrintStream;

/** CLI for the read-only analysis service. */
final class ServeCommand {
    private static final String USAGE = "Usage: unlaxer serve (--stdio | --http <port>)";

    private ServeCommand() {}

    static int run(String[] args, PrintStream out, PrintStream err) {
        try {
            if (args.length == 2 && args[1].equals("--help")) {
                out.println(USAGE);
                return CodegenMain.EXIT_OK;
            }
            if (args.length == 2 && args[1].equals("--stdio")) {
                AnalysisService.stdio(System.in, out);
                return CodegenMain.EXIT_OK;
            }
            if (args.length == 3 && args[1].equals("--http") && args[2].matches("[0-9]{1,5}")
                    && Integer.parseInt(args[2]) <= 65535) {
                // The server's own threads keep the process alive after this returns.
                AnalysisService.http(Integer.parseInt(args[2]), out);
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
