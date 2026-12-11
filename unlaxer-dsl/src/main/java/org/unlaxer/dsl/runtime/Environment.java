package org.unlaxer.dsl.runtime;

import java.util.Collections;
import java.util.Map;
import java.util.Optional;
import java.util.SortedMap;
import java.util.TreeMap;

/**
 * Evaluation-time environment for typed ASTs: a frame and the frames around it.
 *
 * <p>A closure shares its frame: it observes bindings added or assigned after it was created, and
 * keeps its frames alive after the block has ended. The parse-time scope mode only names the
 * policy; the environment is created by evaluation and shares no state with the parser, so a parse
 * rollback cannot reach it. Not thread-safe.
 */
public final class Environment<V> {
    /** A name which no frame binds. */
    public static final class UnboundException extends RuntimeException {
        private final String name;
        public UnboundException(String name) {
            super("unbound name: " + name);
            this.name = name;
        }
        public String name() { return name; }
    }

    /** Code with the environment it was defined in. */
    public record Closure<V, C>(ScopeTree.Mode mode, Environment<V> environment, C code) {
        /**
         * The frame of one call: inside the definition environment for lexical scope, inside the
         * caller's for dynamic scope.
         */
        public Environment<V> frame(Environment<V> caller) {
            return (mode == ScopeTree.Mode.DYNAMIC ? caller : environment).child();
        }
    }

    private final SortedMap<String, V> names = new TreeMap<>(ScopeTree.NAME_ORDER);
    private final Environment<V> parent;

    public Environment() { this(null); }
    private Environment(Environment<V> parent) { this.parent = parent; }

    /** A new innermost frame. */
    public Environment<V> child() { return new Environment<>(this); }
    public Optional<Environment<V>> parent() { return Optional.ofNullable(parent); }

    /** Binds in this frame: it shadows outer frames and replaces this frame's earlier binding. */
    public void define(String name, V value) { names.put(name, value); }

    /** The innermost binding of a name. */
    public V get(String name) { return holder(name).names.get(name); }

    /** Replaces the innermost binding of a name. */
    public void assign(String name, V value) { holder(name).names.put(name, value); }

    /** Drops this frame's bindings. */
    public void clear() { names.clear(); }

    /** Every visible binding ordered by name; inner frames shadow outer ones. */
    public SortedMap<String, V> bindings() {
        var found = new TreeMap<String, V>(ScopeTree.NAME_ORDER);
        for (Environment<V> frame = this; frame != null; frame = frame.parent) {
            for (Map.Entry<String, V> entry : frame.names.entrySet()) {
                if (!found.containsKey(entry.getKey())) found.put(entry.getKey(), entry.getValue());
            }
        }
        return Collections.unmodifiableSortedMap(found);
    }

    /** Captures this environment as the definition environment of {@code code}. */
    public <C> Closure<V, C> close(ScopeTree.Mode mode, C code) { return new Closure<>(mode, this, code); }

    private Environment<V> holder(String name) {
        for (Environment<V> frame = this; frame != null; frame = frame.parent) {
            if (frame.names.containsKey(name)) return frame;
        }
        throw new UnboundException(name);
    }
}
