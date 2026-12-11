package org.unlaxer.dsl.codegen;

/** Completion and definition from the grammar's own {@code @declares} / {@code @backref} bindings. */
final class LSPScopeEmitter {
    private LSPScopeEmitter() {}

    static void emit(IndentedWriter w, String parsersClass) {
        for (String line : """
                /** Scopes of a completely parsed document; a broken document has no committed bindings. */
                private org.unlaxer.dsl.runtime.ScopeTree documentScopes(DocumentState state) {
                    var parse = state == null ? null : state.parseResult();
                    if (parse == null || !parse.succeeded() || parse.consumedLength() < parse.totalLength()) return null;
                    try (ParseContext context = new ParseContext(createRootSourceCompat(state.content()))) {
                        Parsed result = %s.getRootParser().parse(context);
                        if (!result.isSucceeded() || codePointOffsetToStringOffset(state.content(), context.getConsumedPosition().value()) < state.content().length()) return null;
                        return %s.scopeTree(result.getConsumed());
                    }
                }

                private int scopeCursor(DocumentState state, Position position) {
                    return new org.unlaxer.source.DocumentSnapshot(state.uri(), 0, state.content())
                        .fromLsp(new org.unlaxer.source.DocumentSnapshot.Position(position.getLine(), position.getCharacter()));
                }

                private void appendScopeItems(List<CompletionItem> items, DocumentState state, Position position) {
                    var scopes = documentScopes(state);
                    if (scopes == null) return;
                    for (var binding : scopes.visibleAt(scopeCursor(state, position))) {
                        if (items.stream().anyMatch(item -> binding.name().equals(item.getLabel()))) continue;
                        var item = new CompletionItem(binding.name());
                        item.setKind(CompletionItemKind.Variable);
                        items.add(item);
                    }
                }

                private Location scopeDefinition(DocumentState state, Position position) {
                    var scopes = documentScopes(state);
                    if (scopes == null) return null;
                    int cursor;
                    try { cursor = scopeCursor(state, position); }
                    catch (IllegalArgumentException invalid) { return null; }
                    String source = state.content();
                    return scopes.bindingAt(cursor).map(binding -> new Location(state.uri(), new Range(
                        offsetToPosition(source, source.offsetByCodePoints(0, binding.span().start())),
                        offsetToPosition(source, source.offsetByCodePoints(0, binding.span().end()))))).orElse(null);
                }
                """.formatted(parsersClass, parsersClass).split("\n", -1)) {
            w.line(line);
        }
    }
}
