package org.unlaxer.context;

import java.util.concurrent.CancellationException;
import java.util.function.BooleanSupplier;

/** Cooperative request scope; ordinary parsing has no cancellation token. */
public final class ParseCancellation implements AutoCloseable {
    private static final ThreadLocal<BooleanSupplier> CURRENT = new ThreadLocal<>();
    private final BooleanSupplier previous;

    public ParseCancellation(BooleanSupplier cancelled) {
        previous = CURRENT.get();
        CURRENT.set(java.util.Objects.requireNonNull(cancelled));
    }

    public static void check() {
        var token = CURRENT.get();
        if (token != null && token.getAsBoolean()) throw new CancellationException("Request cancelled");
    }

    @Override public void close() {
        if (previous == null) CURRENT.remove(); else CURRENT.set(previous);
    }
}
