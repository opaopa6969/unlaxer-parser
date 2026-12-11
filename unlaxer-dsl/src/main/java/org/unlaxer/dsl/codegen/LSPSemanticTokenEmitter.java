package org.unlaxer.dsl.codegen;

/** Generated LSP semantic tokens: grammar coloring, its UTF-16 encoded extension hook, and full/delta/range requests. */
final class LSPSemanticTokenEmitter {
    private LSPSemanticTokenEmitter() {}

    static void emitValidation(IndentedWriter w) {
        String source = """
            private static List<Integer> validateSemanticTokenData(String content, int[] data, SemanticTokensLegend legend,
                    boolean multiline, boolean overlapping) {
                if (data == null) return List.of();
                if (data.length % 5 != 0 || legend == null) throw new IllegalArgumentException("invalid semantic token encoding");
                if (data.length == 0) return List.of();
                int modifiers = legend.getTokenModifiers().size();
                int allowedModifiers = modifiers >= 31 ? Integer.MAX_VALUE : (1 << modifiers) - 1;
                List<Integer> starts = new ArrayList<>(), ends = new ArrayList<>();
                BitSet boundaries = new BitSet(content.length() + 1);
                starts.add(0); boundaries.set(0);
                for (int index = 0; index < content.length();) {
                    int scalar = content.codePointAt(index);
                    if (scalar == '\\r' || scalar == '\\n') {
                        ends.add(index++);
                        if (scalar == '\\r' && index < content.length() && content.charAt(index) == '\\n') index++;
                        starts.add(index);
                    } else index += Character.charCount(scalar);
                    boundaries.set(index);
                }
                ends.add(content.length());
                long tokenLine = 0, tokenStart = 0, previousEnd = 0;
                List<Integer> result = new ArrayList<>(data.length);
                for (int offset = 0; offset < data.length; offset += 5) {
                    for (int part = 0; part < 5; part++) {
                        if (data[offset + part] < 0) throw new IllegalArgumentException("invalid semantic token encoding");
                        result.add(data[offset + part]);
                    }
                    tokenLine += data[offset];
                    tokenStart = data[offset] == 0 ? tokenStart + data[offset + 1] : data[offset + 1];
                    if (data[offset + 3] >= 65536 || data[offset + 3] >= legend.getTokenTypes().size()
                            || (data[offset + 4] & ~allowedModifiers) != 0)
                        throw new IllegalArgumentException("invalid semantic token length or legend index");
                    if (tokenLine >= starts.size()) throw new IllegalArgumentException("semantic token outside document");
                    long absolute = starts.get((int) tokenLine) + tokenStart;
                    int lineEnd = ends.get((int) tokenLine);
                    if (absolute > lineEnd) throw new IllegalArgumentException("semantic token outside line");
                    long rawEnd = absolute + data[offset + 2];
                    // LSP 3.17: excess length is interpreted at line end without multiline support.
                    long end = multiline ? rawEnd : Math.min(rawEnd, lineEnd);
                    if (end > content.length() || !boundaries.get((int) absolute) || !boundaries.get((int) end)
                            || !overlapping && end > absolute && absolute < previousEnd)
                        throw new IllegalArgumentException("invalid semantic token position or overlap");
                    previousEnd = Math.max(previousEnd, end);
                }
                return result;
            }
            """;
        source.lines().forEach(w::line);
        w.blankLine();
    }

    /** Server members. */
    static void emit(IndentedWriter w, String parsersClass, boolean hasScopeStore) {
        emitValidation(w);
        write(w, """
            /** The current result of each open document, the base of the next delta. */
            private final Map<String, SemanticTokens> semanticTokenResults = new HashMap<>();
            private long semanticTokenSerial;
            private SemanticTokens rememberSemanticTokens(String uri, List<Integer> data) {
                var result = new SemanticTokens(Long.toString(++semanticTokenSerial), data);
                semanticTokenResults.put(uri, result);
                return result;
            }

            // Grammar coloring: the committed terminals of a complete parse, or no token while the document has a syntax error.
            protected int[] grammarSemanticTokenData(String content) {
                Parser parser = @@PARSERS@@.getRootParser();
                try (ParseContext context = new ParseContext(createRootSourceCompat(content))) {
                    @@SCOPES@@Parsed result = parser.parse(context);
                    if (!result.isSucceeded() || codePointOffsetToStringOffset(content, context.getConsumedPosition().value()) != content.length()) return new int[0];
                    return org.unlaxer.dsl.runtime.GrammarSemanticTokens.encode(content, result.getConsumed(),
                        semanticTokenLegend == null ? List.of() : semanticTokenLegend.getTokenTypes());
                }
            }

            // Hook: full UTF-16 LSP data indexed by the advertised legend and negotiated client support.
            // Invalid data fails the request with InternalError; null means no tokens.
            protected int[] additionalSemanticTokenData(String uri, String documentContent) {
                return grammarSemanticTokenData(documentContent);
            }
            """.replace("@@PARSERS@@", parsersClass)
            .replace("@@SCOPES@@", hasScopeStore ? "ScopeStore.registerDispatcher(context);\n        " : ""));
    }

    /** Document service members. */
    static void emitRequests(IndentedWriter w) {
        write(w, """
            private List<Integer> semanticTokenData(DocumentState state) {
                int[] data = server.additionalSemanticTokenData(state.uri(), state.content());
                return validateSemanticTokenData(state.content(), data, server.semanticTokenLegend, server.semanticMultiline, server.semanticOverlapping);
            }
            private <T> CompletableFuture<T> semanticTokenRequest(TextDocumentIdentifier document, T unopened, java.util.function.Function<DocumentState, T> answer) {
                if (server.hasStopped()) return server.stoppedRequest();
                if (!server.initialized) return lifecycleError(-32002, "Server not initialized");
                DocumentState state = server.documents.get(document.getUri());
                if (state == null) return CompletableFuture.completedFuture(unopened);
                try {
                    return CompletableFuture.completedFuture(answer.apply(state));
                } catch (java.util.concurrent.CancellationException cancelled) {
                    throw cancelled;
                } catch (RuntimeException invalid) {
                    return lifecycleError(-32603, "Invalid semantic token provider result");
                }
            }
            @Override
            public CompletableFuture<SemanticTokens> semanticTokensFull(SemanticTokensParams params) {
                return semanticTokenRequest(params.getTextDocument(), new SemanticTokens(List.of()),
                    state -> server.rememberSemanticTokens(state.uri(), semanticTokenData(state)));
            }
            @Override
            public CompletableFuture<Either<SemanticTokens, SemanticTokensDelta>> semanticTokensFullDelta(SemanticTokensDeltaParams params) {
                if (params.getPreviousResultId() == null) return lifecycleError(-32602, "missing previousResultId");
                return semanticTokenRequest(params.getTextDocument(), Either.forLeft(new SemanticTokens(List.of())), state -> {
                    var data = semanticTokenData(state);
                    var previous = server.semanticTokenResults.get(state.uri());
                    var current = server.rememberSemanticTokens(state.uri(), data);
                    // Only the latest result is a base; any other one is expired and answered in full.
                    if (previous == null || !previous.getResultId().equals(params.getPreviousResultId())) return Either.forLeft(current);
                    var edits = new ArrayList<SemanticTokensEdit>();
                    for (var edit : org.unlaxer.dsl.runtime.SemanticTokenData.delta(previous.getData(), data))
                        edits.add(new SemanticTokensEdit(edit.start(), edit.deleteCount(), edit.data()));
                    return Either.forRight(new SemanticTokensDelta(edits, current.getResultId()));
                });
            }
            @Override
            public CompletableFuture<SemanticTokens> semanticTokensRange(SemanticTokensRangeParams params) {
                var range = params.getRange();
                if (range == null || range.getStart() == null || range.getEnd() == null) return lifecycleError(-32602, "missing range");
                if (Math.min(Math.min(range.getStart().getLine(), range.getStart().getCharacter()), Math.min(range.getEnd().getLine(), range.getEnd().getCharacter())) < 0)
                    return lifecycleError(-32602, "negative position");
                return semanticTokenRequest(params.getTextDocument(), new SemanticTokens(List.of()),
                    state -> new SemanticTokens(org.unlaxer.dsl.runtime.SemanticTokenData.range(state.content(), semanticTokenData(state),
                        range.getStart().getLine(), range.getStart().getCharacter(), range.getEnd().getLine(), range.getEnd().getCharacter())));
            }
            """);
    }

    private static void write(IndentedWriter w, String source) {
        source.lines().forEach(line -> {
            if (line.isEmpty()) w.blankLine(); else w.line(line);
        });
        w.blankLine();
    }
}
