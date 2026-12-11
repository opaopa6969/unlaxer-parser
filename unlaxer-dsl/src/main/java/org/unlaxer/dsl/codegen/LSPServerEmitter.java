package org.unlaxer.dsl.codegen;

import org.unlaxer.dsl.bootstrap.UBNFAST.TransparentElement;

import org.unlaxer.dsl.bootstrap.UBNFAST.AnnotatedElement;
import org.unlaxer.dsl.bootstrap.UBNFAST.AtomicElement;
import org.unlaxer.dsl.bootstrap.UBNFAST.ChoiceBody;
import org.unlaxer.dsl.bootstrap.UBNFAST.GrammarDecl;
import org.unlaxer.dsl.bootstrap.UBNFAST.GroupElement;
import org.unlaxer.dsl.bootstrap.UBNFAST.OptionalElement;
import org.unlaxer.dsl.bootstrap.UBNFAST.RepeatElement;
import org.unlaxer.dsl.bootstrap.UBNFAST.RuleBody;
import org.unlaxer.dsl.bootstrap.UBNFAST.RuleDecl;
import org.unlaxer.dsl.bootstrap.UBNFAST.SequenceBody;
import org.unlaxer.dsl.bootstrap.UBNFAST.TerminalElement;

import java.util.ArrayList;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Set;

/**
 * LSP サーバークラスの各メソッド・内部クラスのコード生成を担当する。
 */
class LSPServerEmitter {

    private LSPServerEmitter() {}

    /** サーバークラスの import 文を出力する。 */
    static void emitImports(IndentedWriter w, boolean hasScopeStore) {
        w.line("import java.util.*;");
        w.line("import java.util.concurrent.CompletableFuture;");
        w.line("import org.eclipse.lsp4j.*;");
        w.line("import org.eclipse.lsp4j.jsonrpc.messages.Either;");
        w.line("import org.eclipse.lsp4j.services.*;");
        w.line("import org.unlaxer.Parsed;");
        w.line("import org.unlaxer.StringSource;");
        w.line("import org.unlaxer.context.ParseContext;");
        w.line("import org.unlaxer.context.ParseFailureDiagnostics;");
        w.line("import org.unlaxer.parser.Parser;");
        w.line("import org.unlaxer.parser.incremental.IncrementalParseCache;");
        if (hasScopeStore) {
            w.line("import org.unlaxer.dsl.runtime.ScopeStore;");
        }
        w.blankLine();
    }

    /** KEYWORDS フィールド、client フィールド、documents フィールドを出力する。 */
    static void emitFieldsAndConstructor(IndentedWriter w, String serverClass, List<String> keywords,
            boolean hasCatalog) {
        // KEYWORDS field
        StringBuilder kwBuf = new StringBuilder("private static final List<String> KEYWORDS = List.of(");
        for (int i = 0; i < keywords.size(); i++) {
            if (i > 0) kwBuf.append(", ");
            kwBuf.append("\"").append(ParserCodegenUtil.escapeString(keywords.get(i))).append("\"");
        }
        kwBuf.append(");");
        w.line(kwBuf.toString());
        w.blankLine();

        w.line("protected LanguageClient client;");
        w.line("protected final Map<String, DocumentState> documents = new HashMap<>();");
        w.line("protected final Map<String, Long> documentVersions = new HashMap<>();");
        w.line("private final org.unlaxer.parser.incremental.SnapshotParseCache<ParseResult> parseCache = new org.unlaxer.parser.incremental.SnapshotParseCache<>(128, 1_048_576, value -> value);");
        w.line("public org.unlaxer.parser.incremental.SnapshotParseCache.Stats parseCacheStats() { return parseCache.stats(); }");
        w.line("private org.unlaxer.parser.incremental.SnapshotParseCache.Revisions parseCacheRevisions;");
        w.line("public void invalidateParseCache() { parseCache.invalidateAll(); parseCacheRevisions = null; }");
        w.line("protected String parseStateRevision() { return \"\"; }");
        w.line("private volatile boolean shutdownRequested;");
        w.line("private volatile boolean initialized;");
        w.line("private boolean initializedNotificationReceived;");
        w.line("private boolean semanticMultiline, semanticOverlapping, versionedWorkspaceEdits;");
        w.line("private volatile SemanticTokensLegend semanticTokenLegend = new SemanticTokensLegend(List.of(\"valid\", \"invalid\"), List.of());");
        w.line("private final CompletableFuture<Integer> exitStatus = new CompletableFuture<>();");
        w.blankLine();

        w.line("private volatile org.unlaxer.source.LanguageProfile.Selection selectedLanguageProfile;");

        // Catalog infrastructure fields (when @catalog annotation present)
        if (hasCatalog) {
            w.line("protected volatile CatalogResolver catalogResolver = null;");
            w.blankLine();
            w.line("protected void setCatalogResolver(CatalogResolver r) { this.catalogResolver = r; }");
            w.blankLine();
        }

        // Constructor
        w.line("public " + serverClass + "() {}");
        w.blankLine();
    }

    /** initialize(), shutdown(), exit(), setTrace(), connect() を出力する。 */
    static void emitLifecycleMethods(IndentedWriter w, String serverClass, boolean hasCatalog) {
        // initialize()
        w.line("@Override");
        w.line("public synchronized CompletableFuture<InitializeResult> initialize(InitializeParams params) {");
        w.indent();
        w.line("if (hasStopped()) return stoppedRequest();");
        w.line("if (initialized) return lifecycleError(-32600, \"Server already initialized\");");
        w.line("return configureServer(params).thenApply(result -> { initialized = true; return result; });");
        w.dedent();
        w.line("}");
        w.blankLine();
        w.line("@org.eclipse.lsp4j.jsonrpc.services.JsonRequest(\"unlaxer/configure\")");
        w.line("public synchronized CompletableFuture<InitializeResult> configure(InitializeParams params) {");
        w.indent();
        w.line("if (hasStopped()) return stoppedRequest();");
        w.line("if (!initialized) return lifecycleError(-32002, \"Server not initialized\");");
        w.line("return configureServer(params);");
        w.dedent();
        w.line("}");
        w.blankLine();
        w.line("private CompletableFuture<InitializeResult> configureServer(InitializeParams params) {");
        w.indent();
        w.line("var previousProfile = selectedLanguageProfile;");
        w.line("var previousLegend = semanticTokenLegend;");
        w.line("boolean previousMultiline = semanticMultiline, previousOverlapping = semanticOverlapping, previousVersionedEdits = versionedWorkspaceEdits;");
        if (hasCatalog) w.line("var previousCatalog = catalogResolver;");
        w.line("try {");
        w.indent();
        w.line("return buildConfiguration(params).whenComplete((result, failure) -> {");
        w.line("    if (failure != null) {");
        w.line("        selectedLanguageProfile = previousProfile; semanticTokenLegend = previousLegend;");
        w.line("        semanticMultiline = previousMultiline; semanticOverlapping = previousOverlapping; versionedWorkspaceEdits = previousVersionedEdits;");
        if (hasCatalog) w.line("        catalogResolver = previousCatalog;");
        w.line("    } else { invalidateParseCache(); }");
        w.line("});");
        w.dedent();
        w.line("} catch (RuntimeException failure) {");
        w.indent();
        w.line("selectedLanguageProfile = previousProfile; semanticTokenLegend = previousLegend;");
        w.line("semanticMultiline = previousMultiline; semanticOverlapping = previousOverlapping; versionedWorkspaceEdits = previousVersionedEdits;");
        if (hasCatalog) w.line("catalogResolver = previousCatalog;");
        w.line("return CompletableFuture.failedFuture(failure);");
        w.dedent();
        w.line("}");
        w.dedent();
        w.line("}");
        w.blankLine();
        w.line("private CompletableFuture<InitializeResult> buildConfiguration(InitializeParams params) {");
        w.indent();
        w.line("if (hasStopped()) return stoppedRequest();");
        w.line("try { selectedLanguageProfile = readLanguageProfile(params); }");
        w.line("catch (IllegalArgumentException error) {");
        w.line("    return CompletableFuture.failedFuture(new org.eclipse.lsp4j.jsonrpc.ResponseErrorException(");
        w.line("        new org.eclipse.lsp4j.jsonrpc.messages.ResponseError(org.eclipse.lsp4j.jsonrpc.messages.ResponseErrorCode.InvalidParams, error.getMessage(), null)));");
        w.line("}");
        if (hasCatalog) {
            w.line("initCatalogResolver(params);");
        }
        w.line("ServerCapabilities capabilities = new ServerCapabilities();");
        w.line("capabilities.setTextDocumentSync(TextDocumentSyncKind.Incremental);");
        w.line("CompletionOptions completionOptions = new CompletionOptions();");
        w.line("completionOptions.setResolveProvider(false);");
        w.line("capabilities.setCompletionProvider(completionOptions);");
        w.line("capabilities.setHoverProvider(true);");
        w.line("SemanticTokensWithRegistrationOptions semanticTokensOptions =");
        w.line("    new SemanticTokensWithRegistrationOptions();");
        w.line("semanticTokensOptions.setFull(true);");
        w.line("semanticTokensOptions.setLegend(new SemanticTokensLegend(");
        w.line("    List.of(\"valid\", \"invalid\"), List.of()));");
        w.line("capabilities.setSemanticTokensProvider(semanticTokensOptions);");
        w.line("configureAdditionalCapabilities(capabilities);");
        w.line("configureLanguageQueryCapabilities(capabilities);");
        w.line("applyLanguageProfile(capabilities);");
        w.line("var textCapabilities = params == null || params.getCapabilities() == null ? null : params.getCapabilities().getTextDocument();");
        w.line("var semantic = textCapabilities == null ? null : textCapabilities.getSemanticTokens();");
        w.line("semanticMultiline = semantic != null && Boolean.TRUE.equals(semantic.getMultilineTokenSupport());");
        w.line("semanticOverlapping = semantic != null && Boolean.TRUE.equals(semantic.getOverlappingTokenSupport());");
        w.line("var workspaceCapabilities = params == null || params.getCapabilities() == null ? null : params.getCapabilities().getWorkspace();");
        w.line("versionedWorkspaceEdits = workspaceCapabilities != null && workspaceCapabilities.getWorkspaceEdit() != null && Boolean.TRUE.equals(workspaceCapabilities.getWorkspaceEdit().getDocumentChanges());");
        w.line("var semanticProvider = capabilities.getSemanticTokensProvider();");
        w.line("var legend = semanticProvider == null ? new SemanticTokensLegend(List.of(), List.of()) : semanticProvider.getLegend();");
        w.line("semanticTokenLegend = legend == null ? null : new SemanticTokensLegend(List.copyOf(legend.getTokenTypes()), List.copyOf(legend.getTokenModifiers()));");
        w.line("return CompletableFuture.completedFuture(new InitializeResult(capabilities));");
        w.dedent();
        w.line("}");
        w.blankLine();

        // shutdown()
        w.line("@Override");
        w.line("public CompletableFuture<Object> shutdown() {");
        w.indent();
        w.line("if (hasStopped()) return stoppedRequest();");
        w.line("if (!initialized) return lifecycleError(-32002, \"Server not initialized\");");
        w.line("shutdownRequested = true;");
        w.line("return CompletableFuture.completedFuture(null);");
        w.dedent();
        w.line("}");
        w.blankLine();

        // exit()
        w.line("@Override");
        w.line("public void exit() { exitStatus.complete(shutdownRequested ? 0 : 1); }");
        w.blankLine();
        w.line("public final CompletableFuture<Integer> exitStatus() { return exitStatus.copy(); }");
        w.line("protected final boolean hasStopped() { return shutdownRequested || exitStatus.isDone(); }");
        w.line("protected final <T> CompletableFuture<T> stoppedRequest() {");
        w.line("    return CompletableFuture.failedFuture(new org.eclipse.lsp4j.jsonrpc.ResponseErrorException(");
        w.line("        new org.eclipse.lsp4j.jsonrpc.messages.ResponseError(org.eclipse.lsp4j.jsonrpc.messages.ResponseErrorCode.InvalidRequest, \"Server has shut down\", null)));");
        w.line("}");
        w.blankLine();
        w.line("private static <T> CompletableFuture<T> lifecycleError(int code, String message) {");
        w.line("    return CompletableFuture.failedFuture(new org.eclipse.lsp4j.jsonrpc.ResponseErrorException(");
        w.line("        new org.eclipse.lsp4j.jsonrpc.messages.ResponseError(code, message, null)));");
        w.line("}");
        w.line("private synchronized boolean acceptInitializedNotification() {");
        w.line("    if (initializedNotificationReceived) return false;");
        w.line("    initializedNotificationReceived = true; return true;");
        w.line("}");
        w.blankLine();
        w.line("public final org.eclipse.lsp4j.jsonrpc.Endpoint lifecycleEndpoint() {");
        w.indent();
        w.line("var delegate = org.eclipse.lsp4j.jsonrpc.services.ServiceEndpoints.toEndpoint(this);");
        w.line("var methods = org.eclipse.lsp4j.jsonrpc.services.ServiceEndpoints.getSupportedMethods(getClass());");
        w.line("return new org.eclipse.lsp4j.jsonrpc.Endpoint() {");
        w.line("    @Override public CompletableFuture<?> request(String method, Object params) {");
        w.line("        if (hasStopped()) return stoppedRequest();");
        w.line("        if (initialized && \"initialize\".equals(method)) return lifecycleError(-32600, \"Server already initialized\");");
        w.line("        if (!initialized && !\"initialize\".equals(method)) return lifecycleError(-32002, \"Server not initialized\");");
        w.line("        var descriptor = methods.get(method);");
        w.line("        if (descriptor != null && descriptor.isNotification()) return lifecycleError(-32600, \"Notification method requires a notification\");");
        w.line("        return delegate.request(method, params);");
        w.line("    }");
        w.line("    @Override public void notify(String method, Object params) {");
        w.line("        if (\"exit\".equals(method)) { delegate.notify(method, params); return; }");
        w.line("        if (!initialized || hasStopped()) return;");
        w.line("        var descriptor = methods.get(method);");
        w.line("        if (descriptor != null && !descriptor.isNotification()) return;");
        w.line("        if (\"initialized\".equals(method) && !acceptInitializedNotification()) return;");
        w.line("        delegate.notify(method, params);");
        w.line("    }");
        w.line("};");
        w.dedent();
        w.line("}");
        w.blankLine();

        // setTrace()
        w.line("@Override");
        w.line("public void setTrace(SetTraceParams params) {}");
        w.blankLine();

        // connect()
        w.line("@Override");
        w.line("public void connect(LanguageClient client) {");
        w.indent();
        w.line("this.client = client;");
        w.dedent();
        w.line("}");
        w.blankLine();

        // getTextDocumentService()
        w.line("@Override");
        w.line("public TextDocumentService getTextDocumentService() {");
        w.indent();
        w.line("return new " + serverClass + "TextDocumentService(this);");
        w.dedent();
        w.line("}");
        w.blankLine();

        // getWorkspaceService()
        w.line("@Override");
        w.line("public WorkspaceService getWorkspaceService() {");
        w.indent();
        w.line("return new " + serverClass + "WorkspaceService();");
        w.dedent();
        w.line("}");
        w.blankLine();
    }

    /** parseDocument() および関連ユーティリティメソッドを出力する。 */
    static void emitParseDocument(IndentedWriter w, String parsersClass, boolean hasScopeStore) {
        emitParseDocument(w, parsersClass, hasScopeStore, false);
    }

    /** {@code raising}: the grammar uses COMMIT / LABEL / CATCH (#700); otherwise output is unchanged. */
    static void emitParseDocument(IndentedWriter w, String parsersClass, boolean hasScopeStore, boolean raising) {
        // doParse() — パースコアロジック（副作用なし）
        w.line("private ParseResult doParse(String content) {");
        w.indent();
        w.line("Parser parser = " + parsersClass + ".getRootParser();");
        w.line("try (ParseContext context = new ParseContext(createRootSourceCompat(content))) {");
        if (hasScopeStore) {
            w.line("ScopeStore.registerDispatcher(context);");
        }
        w.line("Parsed result = parser.parse(context);");
        w.line("int consumedLength = 0;");
        w.line("if (result.isSucceeded()) {");
        w.indent();
        w.line("consumedLength = result.getConsumed().source.sourceAsString().length();");
        w.dedent();
        w.line("}");
        w.line("ParseFailureDiagnostics failure = context.getParseFailureDiagnostics();");
        w.line("int farthestFailureOffset = codePointOffsetToStringOffset(content, failure.getFarthestOffset());");
        w.line("int errorOffset = result.isSucceeded() ? consumedLength : farthestFailureOffset;");
        w.line("if (failure.hasFailureCandidate()) {");
        w.indent();
        w.line("errorOffset = Math.max(errorOffset, farthestFailureOffset);");
        w.dedent();
        w.line("}");
        w.line("errorOffset = Math.max(0, Math.min(errorOffset, content.length()));");
        w.line("List<String> expectedTokens = failure.getExpectedTokens().stream()");
        w.line("    .filter(s -> s != null && !s.isBlank()).distinct().sorted().limit(20).toList();");
        w.line("List<String> expectedHints = failure.getExpectedHintCandidates().stream()");
        w.line("    .map(ParseFailureDiagnostics.ExpectedHintCandidate::getDisplayHint)");
        w.line("    .filter(s -> s != null && !s.isBlank()).distinct().sorted().limit(20).toList();");
        w.line("List<String> expectedParsers = failure.getExpectedParsers().stream()");
        w.line("    .filter(s -> s != null && !s.isBlank()).distinct().sorted().limit(20).toList();");
        w.line("String deepestMatchedRule = failure.getDeepestMatchedRule();");
        w.line("return new ParseResult(result.isSucceeded(), consumedLength, content.length(),");
        w.line("    errorOffset, expectedTokens, expectedHints, expectedParsers, deepestMatchedRule,");
        if (raising) {
            w.line("    failure.getRaisedFailure().map(raised -> raised.isCommit() ? \"commit\" : \"label\").orElse(null),");
        }
        // A successful parse with unconsumed input reports the stack a full-input parse would (#703).
        w.line("    (result.isSucceeded() ? context.getUnconsumedInputRuleStack() : failure.getRuleStack()).orElse(null));");
        w.line("}");
        w.dedent();
        w.line("}");
        w.blankLine();

        w.line("private ParseResult cachedParse(String uri, String content, long version) {");
        w.line("    var snapshot = new org.unlaxer.source.DocumentSnapshot(uri, version, content);");
        w.line("    if (!parseCacheEnabled()) { invalidateParseCache(); return doParse(content); }");
        w.line("    String profile = selectedLanguageProfile == null ? \"\" : selectedLanguageProfile.profile().canonicalTsv();");
        w.line("    var revisions = new org.unlaxer.parser.incremental.SnapshotParseCache.Revisions(\"" + parsersClass + "\", profile, parseStateRevision());");
        w.line("    if (!revisions.equals(parseCacheRevisions)) { parseCache.invalidateAll(); parseCacheRevisions = revisions; }");
        w.line("    return parseCache.getOrCompute(snapshot, revisions, () -> doParse(content));");
        w.line("}");
        w.blankLine();

        // parseDocument() — 全文 snapshot cache（didOpen / didSave 用）
        w.line("public ParseResult parseDocument(String uri, String content) {");
        w.indent();
        w.line("ParseResult parseResult = cachedParse(uri, content, documentVersions.getOrDefault(uri, 0L));");
        w.line("documents.put(uri, new DocumentState(uri, content, parseResult, new IncrementalParseCache()));");
        w.line("if (client != null) {");
        w.indent();
        w.line("publishDiagnostics(uri, content, parseResult);");
        w.dedent();
        w.line("}");
        w.line("return parseResult;");
        w.dedent();
        w.line("}");
        w.blankLine();

        // Preserve both public extension hooks, while a throwing hook cannot advance the document.
        w.line("private ParseResult parseNotifiedDocument(String uri, String content, long version, boolean incremental) {");
        w.line("    Long previousVersion = documentVersions.put(uri, version);");
        w.line("    DocumentState previous = documents.get(uri);");
        w.line("    try { return incremental ? parseDocumentIncremental(uri, content) : parseDocument(uri, content); }");
        w.line("    catch (RuntimeException | Error failure) {");
        w.line("        if (previousVersion == null) documentVersions.remove(uri); else documentVersions.put(uri, previousVersion);");
        w.line("        if (previous == null) documents.remove(uri); else documents.put(uri, previous);");
        w.line("        parseCache.invalidate(uri);");
        w.line("        throw failure;");
        w.line("    }");
        w.line("}");
        w.blankLine();

        // Edited snapshots are parsed in full; no chunk-based CST reuse is claimed.
        w.line("public ParseResult parseDocumentIncremental(String uri, String content) {");
        w.line("    return parseDocument(uri, content);");
        w.line("}");
        w.blankLine();

        w.line("private static StringSource createRootSourceCompat(String source) {");
        w.indent();
        w.line("try {");
        w.indent();
        w.line("java.lang.reflect.Method m = StringSource.class.getMethod(\"createRootSource\", String.class);");
        w.line("Object v = m.invoke(null, source);");
        w.line("if (v instanceof StringSource s) {");
        w.indent();
        w.line("return s;");
        w.dedent();
        w.line("}");
        w.dedent();
        w.line("} catch (Throwable ignored) {}");
        w.line("try {");
        w.indent();
        w.line("for (java.lang.reflect.Constructor<?> c : StringSource.class.getDeclaredConstructors()) {");
        w.indent();
        w.line("Class<?>[] types = c.getParameterTypes();");
        w.line("if (types.length == 0 || types[0] != String.class) {");
        w.indent();
        w.line("continue;");
        w.dedent();
        w.line("}");
        w.line("Object[] args = new Object[types.length];");
        w.line("args[0] = source;");
        w.line("c.setAccessible(true);");
        w.line("Object v = c.newInstance(args);");
        w.line("if (v instanceof StringSource s) {");
        w.indent();
        w.line("return s;");
        w.dedent();
        w.line("}");
        w.dedent();
        w.line("}");
        w.dedent();
        w.line("} catch (Throwable ignored) {}");
        w.line("throw new IllegalStateException(\"No compatible StringSource initializer found\");");
        w.dedent();
        w.line("}");
        w.blankLine();

        // publishDiagnostics()
        w.line("private void publishDiagnostics(String uri, String content, ParseResult result) {");
        w.indent();
        w.line("List<Diagnostic> diagnostics = new ArrayList<>();");
        w.line("if (profileAllows(\"VALIDATE\") && (!result.succeeded() || result.consumedLength() < result.totalLength())) {");
        w.indent();
        w.line("int errorStart = result.errorOffset();");
        w.line("int errorEnd = errorStart < content.length() ? content.offsetByCodePoints(errorStart, 1) : errorStart;");
        w.line("if (errorStart > 0 && errorStart < content.length() && content.charAt(errorStart - 1) == '\\r' && content.charAt(errorStart) == '\\n') errorStart--;");
        w.line("if (errorEnd > 0 && errorEnd < content.length() && content.charAt(errorEnd - 1) == '\\r' && content.charAt(errorEnd) == '\\n') errorEnd++;");
        w.line("Position startPos = offsetToPosition(content, errorStart);");
        w.line("Position endPos = offsetToPosition(content, errorEnd);");
        w.line("Diagnostic diagnostic = new Diagnostic();");
        w.line("diagnostic.setRange(new Range(startPos, endPos));");
        w.line("diagnostic.setSeverity(DiagnosticSeverity.Error);");
        w.line("diagnostic.setCode(Either.forLeft(\"ULX-PARSE-001\"));");
        w.line("diagnostic.setSource(\"unlaxer\");");
        w.line("diagnostic.setMessage(parseErrorMessage(result));");
        w.line("Map<String, Object> data = new LinkedHashMap<>();");
        w.line("data.put(\"schemaVersion\", 1);");
        w.line("data.put(\"code\", \"ULX-PARSE-001\");");
        w.line(raising ? "data.put(\"kind\", result.raisedKind() != null ? result.raisedKind() : \"syntax\");"
            : "data.put(\"kind\", \"syntax\");");
        w.line("data.put(\"offset\", errorStart);");
        w.line("data.put(\"line\", startPos.getLine());");
        w.line("data.put(\"character\", startPos.getCharacter());");
        w.line("data.put(\"consumedLength\", result.consumedLength());");
        w.line("data.put(\"totalLength\", result.totalLength());");
        w.line("data.put(\"expectedTokens\", result.expectedTokens());");
        w.line("data.put(\"expectedHints\", result.expectedHints());");
        w.line("data.put(\"expectedParsers\", result.expectedParsers());");
        w.line("if (result.deepestMatchedRule() != null && !result.deepestMatchedRule().isBlank()) {");
        w.indent();
        w.line("data.put(\"deepestMatchedRule\", result.deepestMatchedRule());");
        w.dedent();
        w.line("}");
        // #703: the rules active at the failure, outermost first, when the stack explains it.
        w.line("var stack = result.ruleStack();");
        w.line("if (stack != null && codePointOffsetToStringOffset(content, stack.offset()) == result.errorOffset()) {");
        w.indent();
        w.line("var related = new ArrayList<DiagnosticRelatedInformation>();");
        w.line("var ruleFrames = new ArrayList<Map<String, Object>>();");
        w.line("for (var frame : stack.frames()) {");
        w.line("    int frameStart = Math.min(codePointOffsetToStringOffset(content, frame.start()), errorStart);");
        // A CRLF is one line terminator: a frame starting at its LF starts at its CR, as errorStart does.
        w.line("    if (frameStart > 0 && frameStart < content.length() && content.charAt(frameStart - 1) == '\\r' && content.charAt(frameStart) == '\\n') frameStart--;");
        w.line("    String note = ruleFrames.isEmpty() && stack.omitted() > 0 ? \" (\" + stack.omitted() + \" outer rules omitted)\" : \"\";");
        w.line("    try {");
        w.line("        related.add(new DiagnosticRelatedInformation(new Location(uri, new Range(offsetToPosition(content, frameStart), startPos)),");
        w.line("            \"in rule \" + frame.rule() + note));");
        w.line("    } catch (RuntimeException unmappable) { continue; } // one frame never costs the diagnostic");
        w.line("    ruleFrames.add(Map.<String, Object>of(\"rule\", frame.rule(), \"offset\", frameStart));");
        w.line("}");
        w.line("if (!related.isEmpty()) diagnostic.setRelatedInformation(related);");
        w.line("data.put(\"ruleStack\", ruleFrames);");
        w.line("data.put(\"ruleStackOmitted\", stack.omitted());");
        w.dedent();
        w.line("}");
        w.line("diagnostic.setData(data);");
        w.line("diagnostics.add(diagnostic);");
        w.dedent();
        w.line("}");
        w.line("java.util.List<Diagnostic> additional = profileAllows(\"VALIDATE\") ? additionalDiagnostics(uri, content) : List.of();");
        w.line("if (additional != null && !additional.isEmpty()) {");
        w.indent();
        w.line("diagnostics.addAll(additional);");
        w.dedent();
        w.line("}");
        w.line("publishLanguageDiagnostics(uri, content, diagnostics);");
        w.dedent();
        w.line("}");
        w.blankLine();

        // parseErrorMessage()
        w.line("private String parseErrorMessage(ParseResult result) {");
        w.indent();
        // A committed or labeled failure reports its declared message as is (#700).
        if (raising) w.line("if (result.raisedKind() != null) return String.join(\" or \", result.expectedTokens());");
        w.line("List<String> expected = !result.expectedTokens().isEmpty() ? result.expectedTokens()");
        w.line("    : (!result.expectedHints().isEmpty() ? result.expectedHints() : result.expectedParsers());");
        w.line("String message = expected.isEmpty()");
        w.line("    ? \"Parse error at offset \" + result.errorOffset()");
        w.line("    : \"Expected \" + String.join(\" or \", expected);");
        w.line("if (result.deepestMatchedRule() != null && !result.deepestMatchedRule().isBlank()) {");
        w.indent();
        w.line("message += \" (in \" + result.deepestMatchedRule() + \")\";");
        w.dedent();
        w.line("}");
        w.line("return message;");
        w.dedent();
        w.line("}");
        w.blankLine();

        // The parser runtime counts Unicode code points, while LSP positions use
        // UTF-16 code units. Convert before building ranges and Diagnostic.data.
        w.line("private int codePointOffsetToStringOffset(String content, int codePointOffset) {");
        w.indent();
        w.line("int safeCodePointOffset = Math.max(0, Math.min(codePointOffset,");
        w.line("    content.codePointCount(0, content.length())));");
        w.line("return content.offsetByCodePoints(0, safeCodePointOffset);");
        w.dedent();
        w.line("}");
        w.blankLine();

        // offsetToPosition()
        w.line("private Position offsetToPosition(String content, int offset) {");
        w.indent();
        w.line("var snapshot = new org.unlaxer.source.DocumentSnapshot(\"lsp:position\", 0, content);");
        w.line("var position = snapshot.lsp(snapshot.fromUtf16(offset));");
        w.line("return new Position(position.line(), position.character());");
        w.dedent();
        w.line("}");
        w.blankLine();
    }

    /** GGP フックメソッドを出力する。 */
    static void emitHookMethods(IndentedWriter w) {
        for (String line : """
                /** Opt-in immutable editor result. Exact URI, version and source must match this request. */
                protected org.unlaxer.dsl.semantic.EditorParseResult<?> editorParseResult(String uri, long version, String source) {
                    return null;
                }

                private java.util.List<CompletionItem> editorCompletionItems(CompletionParams params, String source) {
                    String uri = params.getTextDocument().getUri();
                    long version = documentVersions.getOrDefault(uri, 0L);
                    var result = editorParseResult(uri, version, source);
                    if (result == null || !result.uri().equals(uri) || result.version() != version || !result.source().equals(source)) return List.of();
                    Position position = params.getPosition();
                    if (position.getLine() < 0 || position.getCharacter() < 0) return List.of();
                    var snapshot = new org.unlaxer.source.DocumentSnapshot(uri, version, source);
                    int cursor;
                    try { cursor = snapshot.fromLsp(new org.unlaxer.source.DocumentSnapshot.Position(position.getLine(), position.getCharacter())); }
                    catch (IllegalArgumentException invalid) { return List.of(); }
                    int offset = snapshot.utf16(cursor);
                    int start = offset;
                    while (start > 0 && source.charAt(start - 1) != '\\n' && source.charAt(start - 1) != '\\r') start--;
                    int prefixStart = offset;
                    while (prefixStart > start && Character.isUnicodeIdentifierPart(source.codePointBefore(prefixStart))) prefixStart -= Character.charCount(source.codePointBefore(prefixStart));
                    String prefix = source.substring(prefixStart, offset);
                    java.util.List<CompletionItem> items = new ArrayList<>();
                    for (var completion : result.completeAt(cursor, null, version, prefix)) {
                        CompletionItem item = new CompletionItem(completion.symbol().name());
                        item.setKind(CompletionItemKind.Variable);
                        item.setDetail(completion.symbol().type() + " · " + String.join(", ", completion.expectedTypes()));
                        item.setData(Map.of("status", result.status().name(), "version", version, "expectedTypes", completion.expectedTypes()));
                        item.setTextEdit(Either.forLeft(new TextEdit(new Range(offsetToPosition(source, prefixStart), position), completion.symbol().name())));
                        items.add(item);
                    }
                    return items;
                }

                """.split("\\n", -1)) { w.line(line); }
        w.line("// Hook: additional completion items (for metadata, language-specific keywords)");
        w.line("protected java.util.List<CompletionItem> additionalCompletionItems(");
        w.line("        CompletionParams params, String documentContent) {");
        w.indent();
        w.line("return java.util.Collections.emptyList();");
        w.dedent();
        w.line("}");
        w.blankLine();

        w.line("// Hook: additional diagnostics (for semantic validation)");
        w.line("protected java.util.List<Diagnostic> additionalDiagnostics(");
        w.line("        String uri, String documentContent) {");
        w.indent();
        w.line("return java.util.Collections.emptyList();");
        w.dedent();
        w.line("}");
        w.blankLine();

        w.line("// Hook: custom definition (for cross-references like dependsOn)");
        w.line("protected org.eclipse.lsp4j.LocationLink customDefinition(");
        w.line("        DefinitionParams params, String documentContent) {");
        w.indent();
        w.line("return null;");
        w.dedent();
        w.line("}");
        w.blankLine();

        LSPSemanticTokenEmitter.emitValidation(w);
        w.line("// Hook: full UTF-16 LSP data indexed by the advertised legend and negotiated client support.");
        w.line("// Invalid data fails the request with InternalError; null preserves the legacy empty result.");
        w.line("protected int[] additionalSemanticTokenData(String uri, String documentContent) {");
        w.indent();
        w.line("return new int[0];");
        w.dedent();
        w.line("}");
        w.blankLine();

        w.line("// Hook: configure additional server capabilities");
        w.line("protected void configureAdditionalCapabilities(");
        w.line("        ServerCapabilities capabilities) {");
        w.indent();
        w.line("// Override to add capabilities");
        w.dedent();
        w.line("}");
        w.blankLine();
    }

    /** Explicit initialization metadata, with no filesystem/classpath/provider loading. */
    static void emitProfileMethods(IndentedWriter w, GrammarDecl grammar) {
        String root = grammar.rules().stream()
            .filter(rule -> rule.annotations().stream().anyMatch(annotation -> annotation instanceof org.unlaxer.dsl.bootstrap.UBNFAST.RootAnnotation))
            .map(RuleDecl::name).findFirst().orElse(grammar.rules().isEmpty() ? "Root" : grammar.rules().get(0).name());
        String code = """
            public java.util.Optional<org.unlaxer.source.LanguageProfile.Selection> languageProfile() {
                return java.util.Optional.ofNullable(selectedLanguageProfile);
            }
            protected final boolean profileAllows(String capability) {
                return selectedLanguageProfile == null || selectedLanguageProfile.allows(capability, languageQueryCapabilities().stream().anyMatch(value -> value.name().equals(capability)));
            }
            private org.unlaxer.source.LanguageProfile.Selection readLanguageProfile(InitializeParams params) {
                com.google.gson.JsonElement options = new com.google.gson.GsonBuilder().serializeNulls().create().toJsonTree(params.getInitializationOptions());
                if (!options.isJsonObject() || !options.getAsJsonObject().has("languageProfile")) return null;
                com.google.gson.JsonElement value = options.getAsJsonObject().get("languageProfile");
                if (!value.isJsonObject()) throw new IllegalArgumentException("languageProfile must contain tsv and entry");
                com.google.gson.JsonObject object = value.getAsJsonObject();
                if (!object.keySet().equals(java.util.Set.of("tsv", "entry")))
                    throw new IllegalArgumentException("languageProfile must contain only tsv and entry");
                for (String key : java.util.List.of("tsv", "entry")) {
                    if (!object.get(key).isJsonPrimitive() || !object.get(key).getAsJsonPrimitive().isString())
                        throw new IllegalArgumentException("languageProfile fields must be strings");
                }
                if (!object.get("entry").getAsString().equals("@@ROOT@@"))
                    throw new IllegalArgumentException("languageProfile entry must match generated root");
                return org.unlaxer.source.LanguageProfile.parse(object.get("tsv").getAsString()).select("@@GRAMMAR@@", "@@ROOT@@");
            }
            private void applyLanguageProfile(ServerCapabilities capabilities) {
                if (selectedLanguageProfile == null) return;
                if (!profileAllows("COMPLETION")) capabilities.setCompletionProvider(null);
                if (!profileAllows("HOVER")) capabilities.setHoverProvider(false);
                if (!profileAllows("DEFINITION")) capabilities.setDefinitionProvider(false);
                if (!profileAllows("RENAME")) capabilities.setRenameProvider(false);
                if (!profileAllows("FORMAT")) {
                    capabilities.setDocumentFormattingProvider(false);
                    capabilities.setDocumentRangeFormattingProvider(false);
                    capabilities.setDocumentOnTypeFormattingProvider(null);
                }
                if (!profileAllows("CODE_ACTION")) capabilities.setCodeActionProvider(false);
                if (!profileAllows("EXECUTE")) capabilities.setExecuteCommandProvider(null);
                var gson = new com.google.gson.Gson();
                var previous = gson.toJsonTree(capabilities.getExperimental());
                var extensions = previous.isJsonObject() ? previous.getAsJsonObject() : new com.google.gson.JsonObject();
                if (!previous.isJsonNull() && !previous.isJsonObject()) extensions.add("additional", previous);
                var language = selectedLanguageProfile.language();
                extensions.add("languageProfile", gson.toJsonTree(java.util.Map.of(
                    "schemaVersion", 1, "tsv", selectedLanguageProfile.profile().canonicalTsv(),
                    "entry", language.entry(), "grammar", language.grammar(),
                    "language", language.id(), "package", language.packageId(), "version", language.version())));
                capabilities.setExperimental(extensions);
            }
            """.replace("@@GRAMMAR@@", grammar.name()).replace("@@ROOT@@", root);
        code.lines().forEach(w::line);
        w.blankLine();
    }

    /** @catalog アノテーション関連のインフラメソッドを出力する。 */
    static void emitCatalogMethods(IndentedWriter w, String grammarName) {
        String lowerName = grammarName.toLowerCase(java.util.Locale.ROOT);
        String upperName = grammarName.toUpperCase(java.util.Locale.ROOT);
        w.line("protected void initCatalogResolver(InitializeParams params) {");
        w.indent();
        w.line("if (catalogResolver != null) return;");
        w.line("String path = null;");
        w.line("Object initOptions = params.getInitializationOptions();");
        w.line("if (initOptions instanceof Map<?,?> map) {");
        w.indent();
        w.line("Object v = map.get(\"catalogPath\");");
        w.line("if (v instanceof String s && !s.isBlank()) path = s;");
        w.dedent();
        w.line("}");
        w.line("if (initOptions instanceof com.google.gson.JsonObject object"
            + " && object.get(\"catalogPath\") instanceof com.google.gson.JsonPrimitive value && value.isString()"
            + " && !value.getAsString().isBlank()) path = value.getAsString();");
        w.line("if (path == null) path = System.getProperty(\"" + lowerName + ".catalog.path\");");
        w.line("if (path == null) path = System.getenv(\"" + upperName + "_CATALOG_PATH\");");
        w.line("if (path != null && !path.isBlank()) catalogResolver = new FileCatalogResolver(path);");
        w.dedent();
        w.line("}");
        w.blankLine();

        w.line("protected List<CompletionItem> catalogCompletion(String prefix) {");
        w.indent();
        w.line("if (catalogResolver == null || catalogResolver.isEmpty()) return List.of();");
        w.line("List<CompletionItem> items = new ArrayList<>();");
        w.line("for (CatalogEntry entry : catalogResolver.listAll()) {");
        w.indent();
        w.line("if (prefix.isEmpty() || entry.name().startsWith(prefix)) {");
        w.indent();
        w.line("CompletionItem item = new CompletionItem(entry.name());");
        w.line("item.setKind(CompletionItemKind.Variable);");
        w.line("if (entry.description() != null && !entry.description().isBlank()) {");
        w.indent();
        w.line("item.setDetail(entry.description());");
        w.dedent();
        w.line("}");
        w.line("items.add(item);");
        w.dedent();
        w.line("}");
        w.dedent();
        w.line("}");
        w.line("return items;");
        w.dedent();
        w.line("}");
        w.blankLine();

        w.line("protected String catalogHover(String variableName) {");
        w.indent();
        w.line("if (catalogResolver == null) return null;");
        w.line("CatalogEntry entry = catalogResolver.lookup(variableName);");
        w.line("if (entry == null) return null;");
        w.line("return entry.description() != null ? entry.description() : entry.name();");
        w.dedent();
        w.line("}");
        w.blankLine();
    }

    /** DocumentState/ParseResult レコードを出力する。 */
    static void emitRecords(IndentedWriter w) {
        emitRecords(w, false);
    }

    static void emitRecords(IndentedWriter w, boolean raising) {
        w.line("public static class DocumentState {");
        w.indent();
        w.line("private final String uri;");
        w.line("private final String content;");
        w.line("private final ParseResult parseResult;");
        w.line("private final IncrementalParseCache cache;");
        w.blankLine();
        w.line("public DocumentState(String uri, String content, ParseResult parseResult, IncrementalParseCache cache) {");
        w.indent();
        w.line("this.uri = uri;");
        w.line("this.content = content;");
        w.line("this.parseResult = parseResult;");
        w.line("this.cache = cache;");
        w.dedent();
        w.line("}");
        w.blankLine();
        w.line("public String uri() { return uri; }");
        w.line("public String content() { return content; }");
        w.line("public ParseResult parseResult() { return parseResult; }");
        w.line("public IncrementalParseCache cache() { return cache; }");
        w.dedent();
        w.line("}");
        w.blankLine();
        w.line("public record ParseResult(");
        w.line("    boolean succeeded,");
        w.line("    int consumedLength,");
        w.line("    int totalLength,");
        w.line("    int errorOffset,");
        w.line("    List<String> expectedTokens,");
        w.line("    List<String> expectedHints,");
        w.line("    List<String> expectedParsers,");
        w.line("    String deepestMatchedRule,");
        if (raising) w.line("    String raisedKind,");
        w.line("    org.unlaxer.context.RuleStack ruleStack) {");
        w.indent();
        w.line("public ParseResult(boolean succeeded, int consumedLength, int totalLength) {");
        w.indent();
        w.line("this(succeeded, consumedLength, totalLength, consumedLength,");
        w.line(raising ? "    List.of(), List.of(), List.of(), \"\", null);" : "    List.of(), List.of(), List.of(), \"\");");
        w.dedent();
        w.line("}");
        // The canonical signature before #703, without the rule stack.
        w.line("public ParseResult(boolean succeeded, int consumedLength, int totalLength, int errorOffset,");
        w.line("        List<String> expectedTokens, List<String> expectedHints, List<String> expectedParsers,");
        w.line(raising ? "        String deepestMatchedRule, String raisedKind) {" : "        String deepestMatchedRule) {");
        w.indent();
        w.line("this(succeeded, consumedLength, totalLength, errorOffset, expectedTokens, expectedHints,");
        w.line(raising ? "    expectedParsers, deepestMatchedRule, raisedKind, null);" : "    expectedParsers, deepestMatchedRule, null);");
        w.dedent();
        w.line("}");
        w.dedent();
        w.line("}");
        w.blankLine();
    }

    /** TextDocumentService 内部クラスを出力する。 */
    static void emitTextDocumentService(IndentedWriter w, String serverClass, String grammarName, boolean hasCatalog) {
        w.line("static class " + serverClass + "TextDocumentService implements TextDocumentService {");
        w.blankLine();
        w.indent();
        w.line("private final " + serverClass + " server;");
        w.blankLine();
        w.line(serverClass + "TextDocumentService(" + serverClass + " server) {");
        w.indent();
        w.line("this.server = server;");
        w.dedent();
        w.line("}");
        w.blankLine();

        w.line("@Override");
        w.line("public void didOpen(DidOpenTextDocumentParams params) {");
        w.indent();
        w.line("if (!server.initialized || server.hasStopped()) return;");
        w.line("String uri = params.getTextDocument().getUri();");
        w.line("long version = params.getTextDocument().getVersion();");
        w.line("if (version < 0 || server.documentVersions.containsKey(uri) && version <= server.documentVersions.get(uri)) return;");
        w.line("try { new org.unlaxer.source.DocumentSnapshot(uri, version, params.getTextDocument().getText()); } catch (IllegalArgumentException invalid) { return; }");
        w.line("server.parseCache.invalidate(uri);");
        w.line("server.synchronizedTexts.put(uri, params.getTextDocument().getText());");
        w.line("server.parseNotifiedDocument(");
        w.line("    params.getTextDocument().getUri(),");
        w.line("    params.getTextDocument().getText(), version, false);");
        w.dedent();
        w.line("}");
        w.blankLine();

        w.line("@Override");
        w.line("public void didChange(DidChangeTextDocumentParams params) {");
        w.indent();
        w.line("if (!server.initialized || server.hasStopped()) return;");
        w.line("String uri = params.getTextDocument().getUri();");
        w.line("Integer version = params.getTextDocument().getVersion();");
        w.line("Long previous = server.documentVersions.get(uri);");
        w.line("if (previous == null || version == null || version <= previous || params.getContentChanges() == null || params.getContentChanges().isEmpty()) return;");
        w.line("String content = server.applyContentChanges(uri, params.getContentChanges());");
        w.line("if (content == null) return;");
        w.line("server.parseCache.invalidate(uri);");
        w.line("server.parseNotifiedDocument(uri, content, version.longValue(), true);");
        w.dedent();
        w.line("}");
        w.blankLine();

        w.line("@Override");
        w.line("public void didClose(DidCloseTextDocumentParams params) {");
        w.indent();
        w.line("if (!server.initialized || server.hasStopped()) return;");
        w.line("server.documents.remove(params.getTextDocument().getUri());");
        w.line("server.parseCache.invalidate(params.getTextDocument().getUri());");
        w.line("server.documentVersions.remove(params.getTextDocument().getUri());");
        w.line("server.synchronizedTexts.remove(params.getTextDocument().getUri());");
        w.line("server.clearLanguageDiagnostics(params.getTextDocument().getUri());");
        w.dedent();
        w.line("}");
        w.blankLine();

        w.line("@Override");
        w.line("public void didSave(DidSaveTextDocumentParams params) { if (!server.initialized || server.hasStopped()) return; var state = server.documents.get(params.getTextDocument().getUri()); if (state != null) server.parseDocument(state.uri(), state.content()); }");
        w.blankLine();

        // completion()
        w.line("@Override");
        w.line("public CompletableFuture<Either<List<CompletionItem>, CompletionList>> completion(");
        w.line("        CompletionParams params) {");
        w.indent();
        w.line("if (server.hasStopped()) return server.stoppedRequest();");
        w.line("if (!server.initialized) return lifecycleError(-32002, \"Server not initialized\");");
        w.line("var queryItems = server.languageCompletionItems(params);");
        w.line("if (queryItems != null) return CompletableFuture.completedFuture(Either.forLeft(queryItems));");
        w.line("if (!server.profileAllows(\"COMPLETION\")) return CompletableFuture.completedFuture(Either.forLeft(List.of()));");
        w.line("DocumentState current = server.documents.get(params.getTextDocument().getUri());");
        w.line("if (current != null) {");
        w.indent();
        w.line("try { new org.unlaxer.source.DocumentSnapshot(current.uri(), server.documentVersions.getOrDefault(current.uri(), 0L), current.content()).fromLsp(new org.unlaxer.source.DocumentSnapshot.Position(params.getPosition().getLine(), params.getPosition().getCharacter())); }");
        w.line("catch (IllegalArgumentException invalid) { return CompletableFuture.completedFuture(Either.forLeft(List.of())); }");
        w.dedent();
        w.line("}");
        w.line("List<CompletionItem> items = new ArrayList<>();");
        w.line("for (String kw : KEYWORDS) {");
        w.indent();
        w.line("CompletionItem item = new CompletionItem(kw);");
        w.line("item.setKind(CompletionItemKind.Keyword);");
        w.line("items.add(item);");
        w.dedent();
        w.line("}");
        w.line("String uri = params.getTextDocument().getUri();");
        w.line("DocumentState state = server.documents.get(uri);");
        w.line("String content = state != null ? state.content() : \"\";");
        w.line("items.addAll(server.editorCompletionItems(params, content));");
        w.line("java.util.List<CompletionItem> additional = server.additionalCompletionItems(params, content);");
        w.line("if (additional != null && !additional.isEmpty()) {");
        w.indent();
        w.line("items.addAll(additional);");
        w.dedent();
        w.line("}");
        if (hasCatalog) w.line("server.appendCatalogItems(items, state, params.getPosition());");
        w.line("return CompletableFuture.completedFuture(Either.forLeft(items));");
        w.dedent();
        w.line("}");
        w.blankLine();

        // hover()
        w.line("@Override");
        w.line("public CompletableFuture<Hover> hover(HoverParams params) {");
        w.indent();
        w.line("if (server.hasStopped()) return server.stoppedRequest();");
        w.line("if (!server.initialized) return lifecycleError(-32002, \"Server not initialized\");");
        w.line("var queryHover = server.languageHover(params);");
        w.line("if (queryHover != null) return CompletableFuture.completedFuture(queryHover.orElse(null));");
        w.line("if (!server.profileAllows(\"HOVER\")) return CompletableFuture.completedFuture(null);");
        w.line("String uri = params.getTextDocument().getUri();");
        w.line("DocumentState state = server.documents.get(uri);");
        w.line("if (state == null) {");
        w.indent();
        w.line("return CompletableFuture.completedFuture(null);");
        w.dedent();
        w.line("}");
        if (hasCatalog) {
            w.line("Hover catalogHover = server.automaticCatalogHover(state, params.getPosition());");
            w.line("if (catalogHover != null) return CompletableFuture.completedFuture(catalogHover);");
        }
        w.line("String text;");
        w.line("if (state.parseResult().succeeded() &&");
        w.line("        state.parseResult().consumedLength() == state.parseResult().totalLength()) {");
        w.indent();
        w.line("text = \"Valid " + grammarName + "\";");
        w.dedent();
        w.line("} else {");
        w.indent();
        w.line("text = server.parseErrorMessage(state.parseResult());");
        w.dedent();
        w.line("}");
        w.line("MarkupContent content = new MarkupContent();");
        w.line("content.setKind(\"plaintext\");");
        w.line("content.setValue(text);");
        w.line("return CompletableFuture.completedFuture(new Hover(content));");
        w.dedent();
        w.line("}");
        w.blankLine();

        LSPQueryEmitter.emitDefinition(w);
        LSPEditEmitter.emitTransports(w);

        // semanticTokensFull()
        w.line("@Override");
        w.line("public CompletableFuture<SemanticTokens> semanticTokensFull(SemanticTokensParams params) {");
        w.indent();
        w.line("if (server.hasStopped()) return server.stoppedRequest();");
        w.line("if (!server.initialized) return lifecycleError(-32002, \"Server not initialized\");");
        w.line("String uri = params.getTextDocument().getUri();");
        w.line("DocumentState state = server.documents.get(uri);");
        w.line("if (state == null) {");
        w.indent();
        w.line("return CompletableFuture.completedFuture(new SemanticTokens(Collections.emptyList()));");
        w.dedent();
        w.line("}");
        w.line("try {");
        w.indent();
        w.line("int[] tokenData = server.additionalSemanticTokenData(uri, state.content());");
        w.line("return CompletableFuture.completedFuture(new SemanticTokens(validateSemanticTokenData(state.content(), tokenData, server.semanticTokenLegend, server.semanticMultiline, server.semanticOverlapping)));");
        w.dedent();
        w.line("} catch (RuntimeException invalid) {");
        w.indent();
        w.line("return CompletableFuture.failedFuture(new org.eclipse.lsp4j.jsonrpc.ResponseErrorException(");
        w.line("    new org.eclipse.lsp4j.jsonrpc.messages.ResponseError(org.eclipse.lsp4j.jsonrpc.messages.ResponseErrorCode.InternalError, \"Invalid semantic token provider result\", null)));");
        w.dedent();
        w.line("}");
        w.dedent();
        w.line("}");
        w.dedent();
        w.line("}");
        w.blankLine();
    }

    /** WorkspaceService 内部クラスを出力する。 */
    static void emitWorkspaceService(IndentedWriter w, String serverClass) {
        w.line("static class " + serverClass + "WorkspaceService implements WorkspaceService {");
        w.blankLine();
        w.indent();
        w.line("@Override");
        w.line("public void didChangeConfiguration(org.eclipse.lsp4j.DidChangeConfigurationParams params) {}");
        w.blankLine();
        w.line("@Override");
        w.line("public void didChangeWatchedFiles(org.eclipse.lsp4j.DidChangeWatchedFilesParams params) {}");
        w.dedent();
        w.line("}");
    }

    /** カタログインターフェースと FileCatalogResolver を出力する。 */
    static void emitCatalogInterfaces(IndentedWriter w) {
        w.blankLine();
        w.line("public interface CatalogResolver {");
        w.indent();
        w.line("List<CatalogEntry> listAll();");
        w.line("CatalogEntry lookup(String name);");
        w.line("default boolean isEmpty() { return listAll().isEmpty(); }");
        w.dedent();
        w.line("}");
        w.blankLine();

        w.line("public record CatalogEntry(String name, String description, String context, String sourcePath) {}");
        w.blankLine();

        w.line("public static class FileCatalogResolver implements CatalogResolver {");
        w.indent();
        w.line("private final List<CatalogEntry> entries = new ArrayList<>();");
        w.blankLine();
        w.line("public FileCatalogResolver(String pathSpec) {");
        w.indent();
        w.line("for (String path : pathSpec.split(java.io.File.pathSeparator)) {");
        w.indent();
        w.line("java.io.File f = new java.io.File(path.trim());");
        w.line("if (!f.exists()) continue;");
        w.line("if (f.isDirectory()) {");
        w.indent();
        w.line("java.io.File[] files = f.listFiles(ff -> ff.getName().endsWith(\".tecatalog\"));");
        w.line("if (files != null) { Arrays.sort(files); for (java.io.File cf : files) loadFile(cf); }");
        w.dedent();
        w.line("} else {");
        w.indent();
        w.line("loadFile(f);");
        w.dedent();
        w.line("}");
        w.dedent();
        w.line("}");
        w.dedent();
        w.line("}");
        w.blankLine();
        w.line("private void loadFile(java.io.File f) {");
        w.indent();
        w.line("try (java.io.BufferedReader br = new java.io.BufferedReader(new java.io.FileReader(f, java.nio.charset.StandardCharsets.UTF_8))) {");
        w.indent();
        w.line("String line;");
        w.line("boolean canonical = false;");
        w.line("boolean firstLine = true;");
        w.line("while ((line = br.readLine()) != null) {");
        w.indent();
        w.line("if (firstLine) { firstLine = false; canonical = line.startsWith(\"tinyexpression-catalog-v\"); continue; }");
        w.line("if (line.isBlank() || line.startsWith(\"#\")) continue;");
        w.line("if (canonical) {");
        w.indent();
        w.line("String[] parts = line.split(\"\\\\|\", -1);");
        w.line("if (parts.length >= 3) {");
        w.indent();
        w.line("String name = parts.length > 1 ? parts[1].trim() : \"\";");
        w.line("String desc = parts.length > 2 ? parts[2].trim() : \"\";");
        w.line("String ctx  = parts.length > 3 ? parts[3].trim() : \"\";");
        w.line("entries.add(new CatalogEntry(name, desc, ctx, f.getPath()));");
        w.dedent();
        w.line("}");
        w.dedent();
        w.line("} else {");
        w.indent();
        w.line("String[] parts = line.split(\"\\\\|\", 2);");
        w.line("String name = parts[0].trim();");
        w.line("String desc = parts.length > 1 ? parts[1].trim() : \"\";");
        w.line("entries.add(new CatalogEntry(name, desc, \"\", f.getPath()));");
        w.dedent();
        w.line("}");
        w.dedent();
        w.line("}");
        w.dedent();
        w.line("} catch (java.io.IOException ignored) {}");
        w.dedent();
        w.line("}");
        w.blankLine();
        w.line("@Override public List<CatalogEntry> listAll() { return Collections.unmodifiableList(entries); }");
        w.line("@Override public CatalogEntry lookup(String name) {");
        w.indent();
        w.line("return entries.stream().filter(e -> e.name().equals(name)).findFirst().orElse(null);");
        w.dedent();
        w.line("}");
        w.dedent();
        w.line("}");
    }

    /** 文法からキーワードを収集する。 */
    static List<String> collectKeywords(GrammarDecl grammar) {
        Set<String> kw = new LinkedHashSet<>();
        kw.add("grammar");
        kw.add("token");
        kw.add("@root");
        kw.add("@mapping");
        kw.add("@whitespace");
        kw.add("@interleave");
        kw.add("@backref");
        kw.add("@typeof");
        kw.add("@scopeTree");
        kw.add("@leftAssoc");
        kw.add("@rightAssoc");
        kw.add("@longestChoice");
        kw.add("@predictiveChoice");
        kw.add("@precedence");
        kw.add("@declares");
        kw.add("@catalog");
        kw.add("params");
        kw.add("level");
        kw.add("profile");
        kw.add("name");
        kw.add("mode");
        kw.add("symbol");
        kw.add("context");
        kw.add("description");
        for (RuleDecl rule : grammar.rules()) {
            collectFromBody(rule.body(), kw);
        }
        return new ArrayList<>(kw);
    }

    private static void collectFromBody(RuleBody body, Set<String> acc) {
        if (body instanceof ChoiceBody cb) {
            for (var alt : cb.alternatives()) collectFromBody(alt, acc);
        } else if (body instanceof SequenceBody sb) {
            for (AnnotatedElement ae : sb.elements()) collectFromElement(ae.element(), acc);
        } else {
            throw new IllegalStateException("unhandled " + body);
        }
    }

    private static void collectFromElement(AtomicElement element, Set<String> acc) {
        if (element instanceof TerminalElement t) {
            // TerminalElement already contains the decoded literal, including genuine quotes.
            acc.add(t.value());
        } else if (element instanceof TransparentElement g) {
            collectFromBody(g.body(), acc);
        } else if (element instanceof OptionalElement o) {
            collectFromBody(o.body(), acc);
        } else if (element instanceof RepeatElement r) {
            collectFromBody(r.body(), acc);
        } else {

        }
    }
}
