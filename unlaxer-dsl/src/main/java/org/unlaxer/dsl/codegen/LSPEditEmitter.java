package org.unlaxer.dsl.codegen;

/** Generated LSP edit transports: incremental document sync and provider-backed rename/formatting/code actions. */
final class LSPEditEmitter {
    private LSPEditEmitter() {}

    /** Server members. */
    static void emit(IndentedWriter w) {
        """
            /** Provider operations this transport forwards. A subclass replacing the document service must narrow it. */
            protected java.util.Set<String> languageQueryTransports() {
                return java.util.Set.of("VALIDATE", "COMPLETION", "HOVER", "DEFINITION", "RENAME", "FORMAT", "CODE_ACTION");
            }
            private void configureLanguageEditCapabilities(ServerCapabilities capabilities) {
                var registered = languageQueryCapabilities();
                var transports = languageQueryTransports();
                if (transports.contains("RENAME") && registered.contains(org.unlaxer.source.LanguageRegions.Operation.RENAME)) capabilities.setRenameProvider(true);
                if (transports.contains("FORMAT") && registered.contains(org.unlaxer.source.LanguageRegions.Operation.FORMAT)) capabilities.setDocumentFormattingProvider(true);
                if (transports.contains("CODE_ACTION") && registered.contains(org.unlaxer.source.LanguageRegions.Operation.CODE_ACTION)) capabilities.setCodeActionProvider(true);
            }

            /** Last accepted client text per open document; absent while the base of a ranged edit is unknown. */
            private final Map<String, String> synchronizedTexts = new HashMap<>();
            /** Apply ordered changes to the client text, or return null leaving later ranged edits without a base. */
            private String applyContentChanges(String uri, List<TextDocumentContentChangeEvent> changes) {
                String text = synchronizedTexts.remove(uri);
                try {
                    for (var change : changes) {
                        if (change == null || change.getText() == null) return null;
                        if (change.getRange() == null) { text = change.getText(); continue; }
                        if (text == null) return null;
                        int start = changeOffset(text, change.getRange().getStart()), end = changeOffset(text, change.getRange().getEnd());
                        if (start > end) return null;
                        text = text.substring(0, start) + change.getText() + text.substring(end);
                    }
                    new org.unlaxer.source.DocumentSnapshot(uri, 0, text);
                } catch (IllegalArgumentException invalid) { return null; }
                synchronizedTexts.put(uri, text);
                return text;
            }
            /** LSP 3.17 clamps a character past its line end; a missing line or a split surrogate pair is invalid. */
            private static int changeOffset(String text, Position position) {
                if (position == null || position.getLine() < 0 || position.getCharacter() < 0) throw new IllegalArgumentException("invalid change position");
                int start = 0;
                for (int line = position.getLine(); line > 0; line--) {
                    while (start < text.length() && text.charAt(start) != '\\r' && text.charAt(start) != '\\n') start++;
                    if (start == text.length()) throw new IllegalArgumentException("change line outside document");
                    start += text.startsWith("\\r\\n", start) ? 2 : 1;
                }
                int end = start;
                while (end < text.length() && text.charAt(end) != '\\r' && text.charAt(end) != '\\n') end++;
                int offset = (int) Math.min((long) start + position.getCharacter(), end);
                if (offset < end && Character.isLowSurrogate(text.charAt(offset))) throw new IllegalArgumentException("change splits a surrogate pair");
                return offset;
            }

            private static boolean usableEdits(org.unlaxer.source.LanguageQueries.Result result) {
                return result.state() == org.unlaxer.source.LanguageRegions.State.COMPLETE || result.state() == org.unlaxer.source.LanguageRegions.State.PARTIAL;
            }
            private static List<TextEdit> textEdits(org.unlaxer.source.DocumentSnapshot host, List<org.unlaxer.source.LanguageRegions.Edit> edits) {
                var result = new ArrayList<TextEdit>();
                for (var edit : edits) result.add(new TextEdit(queryRange(host, edit.span()), edit.replacement()));
                return result;
            }
            private WorkspaceEdit workspaceEdit(org.unlaxer.source.DocumentSnapshot host, List<TextEdit> edits) {
                if (!versionedWorkspaceEdits) return new WorkspaceEdit(Map.of(host.uri(), edits));
                return new WorkspaceEdit(List.of(Either.forLeft(new TextDocumentEdit(
                    new VersionedTextDocumentIdentifier(host.uri(), (int) host.version()), edits))));
            }
            /** The provider's single checked plan, or null when nothing can be renamed. */
            private WorkspaceEdit languageRename(RenameParams params) {
                var view = languageQuery(params, org.unlaxer.source.LanguageRegions.Operation.RENAME, Map.of("newName", params.getNewName()));
                if (view == null || !usableEdits(view.result()) || view.result().items().size() != 1) return null;
                try {
                    var edits = textEdits(view.host(), view.result().items().get(0).edits());
                    return edits.isEmpty() ? null : workspaceEdit(view.host(), edits);
                } catch (IllegalArgumentException unmappable) { return null; }
            }
            /** Every formatting region contributes one plan; any invalid or conflicting plan abandons the whole edit. */
            private List<TextEdit> languageFormatting(DocumentFormattingParams params) {
                String uri = params.getTextDocument().getUri();
                DocumentState state = documents.get(uri);
                if (state == null || !profileAllows("FORMAT")) return List.of();
                try {
                    var host = new org.unlaxer.source.DocumentSnapshot(uri, documentVersions.getOrDefault(uri, 0L), state.content());
                    var queries = languageQueries(host);
                    if (queries == null) return List.of();
                    var operation = org.unlaxer.source.LanguageRegions.Operation.FORMAT;
                    var parameters = new HashMap<>(languageQueryParameters(host, 0, operation));
                    var options = params.getOptions();
                    if (options != null && options.get("tabSize") != null && options.get("tabSize").isSecond()) parameters.put("tabSize", Integer.toString(options.getTabSize()));
                    if (options != null && options.get("insertSpaces") != null && options.get("insertSpaces").isThird()) parameters.put("insertSpaces", Boolean.toString(options.isInsertSpaces()));
                    var edits = new ArrayList<org.unlaxer.source.LanguageRegions.Edit>();
                    for (var result : queries.queryAll(host, queries.project(), operation, parameters)) {
                        if (!usableEdits(result)) continue;
                        if (result.items().size() > 1) return List.of();
                        for (var item : result.items()) edits.addAll(item.edits());
                    }
                    org.unlaxer.source.LanguageRegions.validateEdits(edits);
                    return textEdits(host, edits);
                } catch (IllegalArgumentException failed) { return List.of(); }
            }
            private List<Either<Command, CodeAction>> languageCodeActions(CodeActionParams params) {
                var actions = new ArrayList<Either<Command, CodeAction>>();
                var only = params.getContext() == null ? null : params.getContext().getOnly();
                if (only != null && only.stream().noneMatch(kind -> kind.isEmpty() || kind.equals(CodeActionKind.QuickFix))) return actions;
                DocumentState state = documents.get(params.getTextDocument().getUri());
                if (state == null || params.getRange() == null || params.getRange().getStart() == null || params.getRange().getEnd() == null) return actions;
                try {
                    var host = new org.unlaxer.source.DocumentSnapshot(state.uri(), documentVersions.getOrDefault(state.uri(), 0L), state.content());
                    Position from = params.getRange().getStart(), to = params.getRange().getEnd();
                    int start = host.fromLsp(new org.unlaxer.source.DocumentSnapshot.Position(from.getLine(), from.getCharacter()));
                    int end = host.fromLsp(new org.unlaxer.source.DocumentSnapshot.Position(to.getLine(), to.getCharacter()));
                    if (start > end) return actions;
                    var view = languageQuery(new TextDocumentPositionParams(params.getTextDocument(), from), org.unlaxer.source.LanguageRegions.Operation.CODE_ACTION,
                        Map.of("rangeStart", Integer.toString(start), "rangeEnd", Integer.toString(end)));
                    if (view == null || !usableEdits(view.result())) return actions;
                    for (var item : view.result().items()) {
                        if (item.edits().isEmpty()) continue;
                        var action = new CodeAction(item.label());
                        action.setKind(CodeActionKind.QuickFix);
                        action.setEdit(workspaceEdit(view.host(), textEdits(view.host(), item.edits())));
                        action.setData(Map.of("uri", host.uri(), "version", Long.toString(host.version()), "region", view.result().region(), "state", view.result().state().name(), "detail", item.detail()));
                        actions.add(Either.forRight(action));
                    }
                } catch (IllegalArgumentException unmappable) { return List.of(); }
                return actions;
            }
            """.lines().forEach(line -> write(w, line));
        w.blankLine();
    }

    /** Text document service members. */
    static void emitTransports(IndentedWriter w) {
        """
            @Override
            public CompletableFuture<WorkspaceEdit> rename(RenameParams params) {
                if (server.hasStopped()) return server.stoppedRequest();
                if (!server.initialized) return lifecycleError(-32002, "Server not initialized");
                if (params.getNewName() == null) return lifecycleError(-32602, "invalid newName");
                return CompletableFuture.completedFuture(server.languageRename(params));
            }

            @Override
            public CompletableFuture<List<? extends TextEdit>> formatting(DocumentFormattingParams params) {
                if (server.hasStopped()) return server.stoppedRequest();
                if (!server.initialized) return lifecycleError(-32002, "Server not initialized");
                return CompletableFuture.completedFuture(server.languageFormatting(params));
            }

            @Override
            public CompletableFuture<List<Either<Command, CodeAction>>> codeAction(CodeActionParams params) {
                if (server.hasStopped()) return server.stoppedRequest();
                if (!server.initialized) return lifecycleError(-32002, "Server not initialized");
                return CompletableFuture.completedFuture(server.languageCodeActions(params));
            }
            """.lines().forEach(line -> write(w, line));
        w.blankLine();
    }
    private static void write(IndentedWriter w, String line) {
        if (line.isEmpty()) w.blankLine(); else w.line(line);
    }
}
