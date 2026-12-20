package org.unlaxer.dsl;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;

/** The pinned TinyExpression grammar and the modules next to it, for tests that change the grammar. */
public final class TinyGrammar {
    private TinyGrammar() {}

    /** Copies the grammar's directory and returns the copied grammar. */
    public static Path copy(Path grammar, Path target) throws IOException {
        Path directory = grammar.toAbsolutePath().getParent();
        try (var files = Files.walk(directory)) {
            for (Path file : files.filter(Files::isRegularFile).toList()) {
                Path copied = target.resolve(directory.relativize(file).toString());
                Files.createDirectories(copied.getParent());
                Files.copy(file, copied);
            }
        }
        return target.resolve(grammar.getFileName().toString());
    }
}
