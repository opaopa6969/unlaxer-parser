package org.unlaxer.dsl.codegen;

import org.unlaxer.dsl.bootstrap.UBNFAST.CatalogAnnotation;
import org.unlaxer.dsl.bootstrap.UBNFAST.GrammarDecl;

final class LSPCatalogEmitter {
    private LSPCatalogEmitter() {}

    static void emit(IndentedWriter w, GrammarDecl grammar, String parsersClass) {
        w.line("private static final Map<String, String> CATALOG_CONTEXTS = Map.ofEntries(");
        var contexts = grammar.rules().stream().flatMap(rule -> rule.annotations().stream()
            .filter(CatalogAnnotation.class::isInstance).map(CatalogAnnotation.class::cast)
            .limit(1).map(annotation -> "Map.entry(\"" + rule.name() + "\", \""
                + ParserCodegenUtil.escapeJava(annotation.context()) + "\")")).toList();
        w.line("    " + String.join(",\n    ", contexts) + ");");
        w.line("private static String editorRuleName(Parser parser) {");
        for (var rule : grammar.rules()) {
            w.line("    if (parser instanceof " + parsersClass + "." + rule.name() + "Parser) return \"" + rule.name() + "\";");
            if (ParserRuleEmitter.findRecoveryAnnotation(rule).isPresent()) {
                w.line("    if (parser instanceof " + parsersClass + "." + rule.name() + "RecoveryParser) return \"" + rule.name() + "\";");
            }
        }
        w.line("    return null;");
        w.line("}");
        w.line("private static List<String> editorCaptureNames(Parser parser) {");
        w.line("    if (!(parser instanceof " + parsersClass + ".__CaptureBinding binding)) return List.of();");
        w.line("    return binding.captureBindings().stream().map(site -> switch (site) {");
        for (var rule : grammar.rules()) {
            new CaptureBindingPlan(rule).namesBySite().forEach((site, capture) ->
                w.line("        case \"" + site + "\" -> \"" + capture + "\";"));
        }
        w.line("        default -> null;");
        w.line("    }).filter(Objects::nonNull).toList();");
        w.line("}");
        w.line("private org.unlaxer.editor.EditorCst parseEditorCst(String source) {");
        w.line("    return org.unlaxer.editor.EditorCst.parse(source, " + parsersClass + ".getRootParser(), List.of(),");
        w.line("        parser -> editorRuleName(parser), parser -> editorCaptureNames(parser),");
        w.line("        new org.unlaxer.editor.EditorCst.Options(0, 0));");
        w.line("}");
        for (String line : """
                private record CatalogHit(String context, org.unlaxer.editor.EditorCst.Capture capture) {}

                private CatalogHit catalogHit(DocumentState state, Position position, boolean atEnd) {
                    if (state == null || catalogResolver == null) return null;
                    String source = state.content();
                    var snapshot = new org.unlaxer.source.DocumentSnapshot(state.uri(), 0, source);
                    try {
                        int cursor = snapshot.fromLsp(new org.unlaxer.source.DocumentSnapshot.Position(position.getLine(), position.getCharacter()));
                        return parseEditorCst(source).nodes().stream()
                            .filter(node -> !node.synthetic() && CATALOG_CONTEXTS.containsKey(node.rule()))
                            .flatMap(node -> node.captures().stream().filter(capture -> {
                                var span = capture.span();
                                return !capture.synthetic() && span.start() < span.end() && span.start() <= cursor
                                    && (cursor < span.end() || atEnd && cursor == span.end());
                            }).map(capture -> new CatalogHit(CATALOG_CONTEXTS.get(node.rule()), capture)))
                            .min(Comparator.comparingInt((CatalogHit hit) -> hit.capture().span().end() - hit.capture().span().start())
                                .thenComparingInt(hit -> hit.capture().span().start())).orElse(null);
                    } catch (IllegalArgumentException invalid) {
                        return null;
                    }
                }

                private List<CatalogEntry> catalogEntries(String context) {
                    try {
                        var unique = new LinkedHashMap<String, CatalogEntry>();
                        for (var entry : catalogResolver.listAll()) {
                            if (context.equals(entry.context()) && entry.name() != null && !entry.name().isEmpty()) {
                                unique.putIfAbsent(entry.name(), entry);
                            }
                        }
                        return List.copyOf(unique.values());
                    } catch (RuntimeException failure) {
                        throw new org.eclipse.lsp4j.jsonrpc.ResponseErrorException(
                            new org.eclipse.lsp4j.jsonrpc.messages.ResponseError(
                                org.eclipse.lsp4j.jsonrpc.messages.ResponseErrorCode.InternalError, "Catalog resolver failed", null));
                    }
                }

                private Range catalogRange(String source, org.unlaxer.editor.EditorCst.Span span) {
                    return new Range(offsetToPosition(source, source.offsetByCodePoints(0, span.start())),
                        offsetToPosition(source, source.offsetByCodePoints(0, span.end())));
                }

                private void appendCatalogItems(List<CompletionItem> items, DocumentState state, Position position) {
                    var hit = catalogHit(state, position, true);
                    if (hit == null) return;
                    String source = state.content();
                    var snapshot = new org.unlaxer.source.DocumentSnapshot(state.uri(), 0, source);
                    int cursor = snapshot.fromLsp(new org.unlaxer.source.DocumentSnapshot.Position(position.getLine(), position.getCharacter()));
                    var span = hit.capture().span();
                    String prefix = hit.capture().text().substring(0, hit.capture().text().offsetByCodePoints(0, cursor - span.start()));
                    var range = catalogRange(source, span);
                    for (var entry : catalogEntries(hit.context())) {
                        if (!entry.name().startsWith(prefix) || items.stream().anyMatch(item -> entry.name().equals(item.getLabel()))) continue;
                        var item = new CompletionItem(entry.name());
                        item.setKind(CompletionItemKind.Variable);
                        if (entry.description() != null && !entry.description().isEmpty()) item.setDetail(entry.description());
                        item.setTextEdit(Either.forLeft(new TextEdit(range, entry.name())));
                        items.add(item);
                    }
                }

                private Hover automaticCatalogHover(DocumentState state, Position position) {
                    var hit = catalogHit(state, position, false);
                    if (hit == null) return null;
                    for (var entry : catalogEntries(hit.context())) {
                        if (!entry.name().equals(hit.capture().text())) continue;
                        String description = entry.description();
                        return new Hover(new MarkupContent("plaintext", description == null || description.isEmpty() ? entry.name() : description),
                            catalogRange(state.content(), hit.capture().span()));
                    }
                    return null;
                }
                """.split("\n", -1)) {
            w.line(line);
        }
    }
}
