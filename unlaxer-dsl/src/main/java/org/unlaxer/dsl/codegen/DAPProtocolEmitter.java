package org.unlaxer.dsl.codegen;

/**
 * DAP プロトコルメソッド（initialize, launch, configurationDone, setBreakpoints,
 * next, continue_, threads, stackTrace, scopes, variables, disconnect）の
 * コード生成を担当する。
 */
class DAPProtocolEmitter {

    private DAPProtocolEmitter() {}

    /** フィールド宣言と connect() を出力する。 */
    static void emitFieldsAndConnect(IndentedWriter w) {
        // fields
        w.line("protected IDebugProtocolClient client;");
        w.line("protected String pendingProgram;");
        w.line("protected String runtimeMode = \"token\";");
        w.line("protected String steppingMode = \"token\";");
        w.line("protected boolean stopOnEntry;");
        w.line("private boolean terminated;");
        w.line("private boolean configurationPending;");
        w.line("private int lineBase = 1, columnBase = 1;");
        w.line("protected Map<String, Object> launchArguments = Map.of();");
        w.line("protected String sourceContent = \"\";");
        w.line("protected int sourceLineOffset = 0;");
        w.line("protected List<Token> stepPoints = new ArrayList<>();");
        w.line("protected int stepIndex = 0;");
        w.line("private int astNodeCount = 0;");
        w.line("private List<String> astNodeTypes = new ArrayList<>();");
        w.line("private List<int[]> astNodeSpans = new ArrayList<>();");
        w.line("private String astStepError = \"\";");
        w.line("private Map<String, String> runtimeProbeVariables = new java.util.LinkedHashMap<>();");
        w.line("private Set<Integer> breakpointLines = new HashSet<>();");
        w.blankLine();

        // connect()
        w.line("public void connect(IDebugProtocolClient client) {");
        w.indent();
        w.line("this.client = client;");
        w.dedent();
        w.line("}");
        w.blankLine();
    }

    /** initialize() を出力する。 */
    static void emitInitialize(IndentedWriter w) {
        w.line("@Override");
        w.line("public CompletableFuture<Capabilities> initialize(InitializeRequestArguments args) {");
        w.indent();
        w.line("lineBase = args != null && Boolean.FALSE.equals(args.getLinesStartAt1()) ? 0 : 1;");
        w.line("columnBase = args != null && Boolean.FALSE.equals(args.getColumnsStartAt1()) ? 0 : 1;");
        w.line("Capabilities cap = new Capabilities();");
        w.line("cap.setSupportsConfigurationDoneRequest(true);");
        w.line("return CompletableFuture.completedFuture(cap);");
        w.dedent();
        w.line("}");
        w.blankLine();
    }

    /** launch() を出力する。 */
    static void emitLaunch(IndentedWriter w) {
        w.line("@Override");
        w.line("public CompletableFuture<Void> launch(Map<String, Object> args) {");
        w.indent();
        w.line("Map<String, Object> proposed = args == null ? Map.of() : new java.util.LinkedHashMap<>(args);");
        w.line("String program = firstNonBlankLaunchArgument(proposed, \"program\", \"formulaSource\");");
        w.line("String runtime = String.valueOf(proposed.getOrDefault(\"runtimeMode\", \"token\"));");
        w.line("String stepping = String.valueOf(proposed.getOrDefault(\"steppingMode\", inferSteppingMode(runtime)));");
        w.line("if (program.isBlank() || !(\"ast\".equalsIgnoreCase(stepping) || \"token\".equalsIgnoreCase(stepping))) return CompletableFuture.failedFuture(new IllegalArgumentException(\"invalid program or stepping mode\"));");
        w.line("if (!java.util.Objects.equals(normalizedDebugPath(pendingProgram), normalizedDebugPath(program))) breakpointLines.clear();");
        w.line("terminated = false;");
        w.line("stepPoints = List.of(); astNodeTypes = List.of(); astNodeSpans = List.of(); astNodeCount = 0; stepIndex = 0;");
        w.line("launchArguments = proposed; pendingProgram = program; runtimeMode = runtime; steppingMode = stepping;");
        w.line("stopOnEntry = Boolean.TRUE.equals(launchArguments.get(\"stopOnEntry\"));");
        w.line("configurationPending = true;");
        w.line("client.initialized();");
        w.line("return CompletableFuture.completedFuture(null);");
        w.dedent();
        w.line("}");
        w.blankLine();
    }

    /** configurationDone() を出力する。 */
    static void emitConfigurationDone(IndentedWriter w) {
        w.line("@Override");
        w.line("public CompletableFuture<Void> configurationDone(ConfigurationDoneArguments args) {");
        w.indent();
        w.line("if (!configurationPending) return CompletableFuture.failedFuture(new IllegalStateException(\"configurationDone requires a new launch\"));");
        w.line("configurationPending = false;");
        w.line("if (!parseAndCollectSteps()) {");
        w.indent();
        w.line("return CompletableFuture.completedFuture(null); // error already sent");
        w.dedent();
        w.line("}");
        w.line("if (stopOnEntry && !stepPoints.isEmpty()) {");
        w.indent();
        w.line("StoppedEventArguments stopped = new StoppedEventArguments();");
        w.line("stopped.setReason(\"entry\");");
        w.line("stopped.setThreadId(1);");
        w.line("stopped.setAllThreadsStopped(true);");
        w.line("client.stopped(stopped);");
        w.dedent();
        w.line("} else if (!breakpointLines.isEmpty()) {");
        w.indent();
        w.line("// run to first breakpoint");
        w.line("int bp = findBreakpointIndex(-1);");
        w.line("if (bp >= 0) {");
        w.indent();
        w.line("stepIndex = bp;");
        w.line("StoppedEventArguments stopped = new StoppedEventArguments();");
        w.line("stopped.setReason(\"breakpoint\");");
        w.line("stopped.setThreadId(1);");
        w.line("stopped.setAllThreadsStopped(true);");
        w.line("client.stopped(stopped);");
        w.dedent();
        w.line("} else {");
        w.indent();
        w.line("sendOutput(\"stdout\", \"Parsed successfully: \" + pendingProgram + \"\\n\");");
        w.line("sendTerminated();");
        w.dedent();
        w.line("}");
        w.dedent();
        w.line("} else {");
        w.indent();
        w.line("sendOutput(\"stdout\", \"Parsed successfully: \" + pendingProgram + \"\\n\");");
        w.line("sendTerminated();");
        w.dedent();
        w.line("}");
        w.line("return CompletableFuture.completedFuture(null);");
        w.dedent();
        w.line("}");
        w.blankLine();
    }

    /** setBreakpoints() を出力する。 */
    static void emitSetBreakpoints(IndentedWriter w) {
        w.line("@Override");
        w.line("public CompletableFuture<SetBreakpointsResponse> setBreakpoints(SetBreakpointsArguments args) {");
        w.indent();
        w.line("Path target = normalizedDebugPath(pendingProgram);");
        w.line("Path requestedPath = args.getSource() == null ? target : normalizedDebugPath(args.getSource().getPath());");
        w.line("boolean sameSource = target != null && target.equals(requestedPath);");
        w.line("Set<Integer> proposedLines = new HashSet<>();");
        w.line("SetBreakpointsResponse response = new SetBreakpointsResponse();");
        w.line("SourceBreakpoint[] requested = args.getBreakpoints();");
        w.line("int count = requested == null ? 0 : requested.length;");
        w.line("Breakpoint[] breakpoints = new Breakpoint[count];");
        w.line("for (int i = 0; i < count; i++) {");
        w.indent();
        w.line("int line = requested[i].getLine();");
        w.line("proposedLines.add(line);");
        w.line("Breakpoint bp = new Breakpoint();");
        w.line("bp.setVerified(sameSource);");
        w.line("if (!sameSource) bp.setMessage(\"source does not match launch program\");");
        w.line("bp.setLine(line);");
        w.line("breakpoints[i] = bp;");
        w.dedent();
        w.line("}");
        w.line("if (sameSource) { breakpointLines.clear(); breakpointLines.addAll(proposedLines); }");
        w.line("response.setBreakpoints(breakpoints);");
        w.line("return CompletableFuture.completedFuture(response);");
        w.dedent();
        w.line("}");
        w.blankLine();
        w.line("private static Path normalizedDebugPath(String path) {");
        w.indent();
        w.line("if (path == null || path.isBlank()) return null;");
        w.line("try { return Path.of(path).toAbsolutePath().normalize(); }");
        w.line("catch (java.nio.file.InvalidPathException | SecurityException error) { return null; }");
        w.dedent();
        w.line("}");
        w.blankLine();
    }

    /** next() を出力する。 */
    static void emitNext(IndentedWriter w) {
        w.line("@Override");
        w.line("public CompletableFuture<Void> next(NextArguments args) {");
        w.indent();
        w.line("if (args == null || args.getThreadId() != 1 || !hasCurrentStep()) return CompletableFuture.failedFuture(new IllegalArgumentException(\"invalid or unavailable debug request\"));");
        w.line("onBeforeStep(stepIndex + 1, currentStepLabel());");
        w.line("stepIndex++;");
        w.line("onAfterStep(stepIndex, currentStepLabel());");
        w.line("if (stepIndex >= stepLimit()) {");
        w.indent();
        w.line("sendOutput(\"stdout\", \"Completed: \" + pendingProgram + \"\\n\");");
        w.line("sendTerminated();");
        w.dedent();
        w.line("} else {");
        w.indent();
        w.line("StoppedEventArguments stopped = new StoppedEventArguments();");
        w.line("stopped.setReason(\"step\");");
        w.line("stopped.setThreadId(1);");
        w.line("stopped.setAllThreadsStopped(true);");
        w.line("client.stopped(stopped);");
        w.dedent();
        w.line("}");
        w.line("return CompletableFuture.completedFuture(null);");
        w.dedent();
        w.line("}");
        w.blankLine();
    }

    /** continue_() を出力する。 */
    static void emitContinue(IndentedWriter w) {
        w.line("@Override");
        w.line("public CompletableFuture<ContinueResponse> continue_(ContinueArguments args) {");
        w.indent();
        w.line("if (args == null || args.getThreadId() != 1 || !hasCurrentStep()) return CompletableFuture.failedFuture(new IllegalArgumentException(\"invalid or unavailable debug request\"));");
        w.line("ContinueResponse response = new ContinueResponse();");
        w.line("response.setAllThreadsContinued(true);");
        w.line("int bp = findBreakpointIndex(stepIndex);");
        w.line("if (bp >= 0) {");
        w.indent();
        w.line("stepIndex = bp;");
        w.line("StoppedEventArguments stopped = new StoppedEventArguments();");
        w.line("stopped.setReason(\"breakpoint\");");
        w.line("stopped.setThreadId(1);");
        w.line("stopped.setAllThreadsStopped(true);");
        w.line("client.stopped(stopped);");
        w.dedent();
        w.line("} else {");
        w.indent();
        w.line("sendOutput(\"stdout\", \"Completed: \" + pendingProgram + \"\\n\");");
        w.line("sendTerminated();");
        w.dedent();
        w.line("}");
        w.line("return CompletableFuture.completedFuture(response);");
        w.dedent();
        w.line("}");
        w.blankLine();
    }

    /** threads() を出力する。 */
    static void emitThreads(IndentedWriter w) {
        w.line("@Override");
        w.line("public CompletableFuture<ThreadsResponse> threads() {");
        w.indent();
        w.line("ThreadsResponse response = new ThreadsResponse();");
        w.line("org.eclipse.lsp4j.debug.Thread thread = new org.eclipse.lsp4j.debug.Thread();");
        w.line("thread.setId(1);");
        w.line("thread.setName(\"main\");");
        w.line("response.setThreads(new org.eclipse.lsp4j.debug.Thread[]{thread});");
        w.line("return CompletableFuture.completedFuture(response);");
        w.dedent();
        w.line("}");
        w.blankLine();
    }

    /** stackTrace() を出力する。 */
    static void emitStackTrace(IndentedWriter w) {
        w.line("@Override");
        w.line("public CompletableFuture<StackTraceResponse> stackTrace(StackTraceArguments args) {");
        w.indent();
        w.line("if (args == null || args.getThreadId() != 1) return CompletableFuture.failedFuture(new IllegalArgumentException(\"invalid or unavailable debug request\"));");
        w.line("StackTraceResponse response = new StackTraceResponse();");
        w.line("if (hasCurrentStep()) {");
        w.indent();
        w.line("Token current = currentStepToken();");
        w.line("if (current == null) {");
        w.indent();
        w.line("response.setStackFrames(new StackFrame[0]);");
        w.line("return CompletableFuture.completedFuture(response);");
        w.dedent();
        w.line("}");
        w.line("int[] tokenSpan = tokenSourceSpan(current);");
        w.line("int charOffset = tokenSpan[0], endOffset = tokenSpan[1];");
        w.line("if (isAstRuntimeMode()) {");
        w.indent();
        w.line("int[] span = currentAstSpan();");
        w.line("if (span != null) {");
        w.indent();
        w.line("charOffset = span[0]; endOffset = span[1];");
        w.dedent();
        w.line("}");
        w.dedent();
        w.line("}");
        w.line("var position = new org.unlaxer.source.DocumentSnapshot(\"dap:source\", 0, sourceContent).lsp(charOffset);");
        w.line("int line = position.line(), col = position.character();");
        w.line("StackFrame frame = new StackFrame();");
        w.line("frame.setId(0);");
        w.line("frame.setName(currentStepLabel() + \" (\" + (stepIndex + 1) + \"/\" + stepLimit() + \")\");");
        w.line("frame.setLine(line + sourceLineOffset + lineBase);");
        w.line("frame.setColumn(col + columnBase);");
        w.line("var endPosition = new org.unlaxer.source.DocumentSnapshot(\"dap:source\", 0, sourceContent).lsp(endOffset);");
        w.line("frame.setEndLine(endPosition.line() + sourceLineOffset + lineBase);");
        w.line("frame.setEndColumn(endPosition.character() + columnBase);");
        w.line("Source source = new Source();");
        w.line("source.setPath(pendingProgram);");
        w.line("source.setName(Path.of(pendingProgram).getFileName().toString());");
        w.line("frame.setSource(source);");
        w.line("response.setStackFrames(new StackFrame[]{frame});");
        w.dedent();
        w.line("} else if (!isAstRuntimeMode() && !terminated && pendingProgram != null && !pendingProgram.isEmpty()) {");
        w.indent();
        w.line("StackFrame frame = new StackFrame();");
        w.line("frame.setId(0);");
        w.line("frame.setName(\"<program>\");");
        w.line("frame.setLine(sourceLineOffset + lineBase);");
        w.line("frame.setColumn(columnBase);");
        w.line("Source source = new Source();");
        w.line("source.setPath(pendingProgram);");
        w.line("frame.setSource(source);");
        w.line("response.setStackFrames(new StackFrame[]{frame});");
        w.dedent();
        w.line("} else {");
        w.indent();
        w.line("response.setStackFrames(new StackFrame[0]);");
        w.dedent();
        w.line("}");
        w.line("return CompletableFuture.completedFuture(response);");
        w.dedent();
        w.line("}");
        w.blankLine();
    }

    /** scopes() を出力する。 */
    static void emitScopes(IndentedWriter w, boolean bindings) {
        w.line("@Override");
        w.line("public CompletableFuture<ScopesResponse> scopes(ScopesArguments args) {");
        w.indent();
        w.line("if (args == null || args.getFrameId() != 0) return CompletableFuture.failedFuture(new IllegalArgumentException(\"invalid or unavailable debug request\"));");
        w.line("ScopesResponse response = new ScopesResponse();");
        w.line("if (hasCurrentStep()) {");
        w.indent();
        w.line("Scope scope = new Scope();");
        w.line("scope.setName(isAstRuntimeMode() ? \"Current AST Node\" : \"Current Token\");");
        w.line("scope.setVariablesReference(1);");
        w.line("scope.setExpensive(false);");
        if (bindings) {
            w.line("Scope bindings = new Scope();");
            w.line("bindings.setName(\"Bindings\");");
            w.line("bindings.setVariablesReference(2);");
            w.line("bindings.setExpensive(false);");
            w.line("response.setScopes(new Scope[]{scope, bindings});");
        } else {
            w.line("response.setScopes(new Scope[]{scope});");
        }
        w.dedent();
        w.line("} else {");
        w.indent();
        w.line("response.setScopes(new Scope[0]);");
        w.dedent();
        w.line("}");
        w.line("return CompletableFuture.completedFuture(response);");
        w.dedent();
        w.line("}");
        w.blankLine();
    }

    /** variables() を出力する。 */
    static void emitVariables(IndentedWriter w, boolean bindings) {
        w.line("@Override");
        w.line("public CompletableFuture<VariablesResponse> variables(VariablesArguments args) {");
        w.indent();
        if (bindings) {
            w.line("if (args != null && args.getVariablesReference() == 2 && hasCurrentStep()) {");
            w.indent();
            w.line("VariablesResponse response = new VariablesResponse();");
            w.line("response.setVariables(scopeBindings());");
            w.line("return CompletableFuture.completedFuture(response);");
            w.dedent();
            w.line("}");
        }
        w.line("if (args == null || args.getVariablesReference() != 1) return CompletableFuture.failedFuture(new IllegalArgumentException(\"invalid or unavailable debug request\"));");
        w.line("VariablesResponse response = new VariablesResponse();");
        w.line("if (hasCurrentStep()) {");
        w.indent();
        w.line("Token current = currentStepToken();");
        w.line("if (current == null) {");
        w.indent();
        w.line("response.setVariables(new Variable[0]);");
        w.line("return CompletableFuture.completedFuture(response);");
        w.dedent();
        w.line("}");
        w.line("String text = current.source.sourceAsString().strip();");
        w.line("String parserName = current.getParser().getClass().getSimpleName();");
        w.line("if (isAstRuntimeMode() && !astNodeTypes.isEmpty()) {");
        w.indent();
        w.line("parserName = currentStepLabel();");
        w.line("text = currentAstSourceText();");
        w.dedent();
        w.line("}");
        w.line("Variable var = new Variable();");
        w.line("var.setName(parserName);");
        w.line("var.setValue(\"\\\"\" + text.replace(\"\\\"\", \"\\\\\\\"\") + \"\\\"\");");
        w.line("var.setType(isAstRuntimeMode() ? \"ASTNode\" : \"Token\");");
        w.line("var.setVariablesReference(0);");
        w.line("Variable mode = new Variable();");
        w.line("mode.setName(\"runtimeMode\");");
        w.line("mode.setValue(runtimeMode);");
        w.line("mode.setType(\"String\");");
        w.line("mode.setVariablesReference(0);");
        w.line("Variable astNodes = new Variable();");
        w.line("astNodes.setName(\"astNodeCount\");");
        w.line("astNodes.setValue(String.valueOf(astNodeCount));");
        w.line("astNodes.setType(\"int\");");
        w.line("astNodes.setVariablesReference(0);");
        w.line("Variable astCurrent = new Variable();");
        w.line("astCurrent.setName(\"astCurrentNode\");");
        w.line("String currentAst = astNodeTypes.isEmpty()");
        w.line("    ? \"\"");
        w.line("    : astNodeTypes.get(Math.min(stepIndex, astNodeTypes.size() - 1));");
        w.line("astCurrent.setValue(currentAst);");
        w.line("astCurrent.setType(\"String\");");
        w.line("astCurrent.setVariablesReference(0);");
        w.line("List<Variable> vars = new ArrayList<>();");
        w.line("vars.add(var);");
        w.line("vars.add(mode);");
        w.line("vars.add(astNodes);");
        w.line("vars.add(astCurrent);");
        w.line("for (Map.Entry<String, String> entry : runtimeProbeVariables.entrySet()) {");
        w.indent();
        w.line("if (\"runtimeMode\".equals(entry.getKey())) {");
        w.indent();
        w.line("continue;");
        w.dedent();
        w.line("}");
        w.line("Variable runtimeVar = new Variable();");
        w.line("runtimeVar.setName(entry.getKey());");
        w.line("runtimeVar.setValue(entry.getValue());");
        w.line("runtimeVar.setType(\"String\");");
        w.line("runtimeVar.setVariablesReference(0);");
        w.line("vars.add(runtimeVar);");
        w.dedent();
        w.line("}");
        w.line("java.util.List<Variable> extraVars = additionalVariables();");
        w.line("if (extraVars != null) { vars.addAll(extraVars); }");
        w.line("response.setVariables(vars.toArray(new Variable[0]));");
        w.dedent();
        w.line("} else {");
        w.indent();
        w.line("List<Variable> vars = new ArrayList<>();");
        w.line("for (Map.Entry<String, String> entry : runtimeProbeVariables.entrySet()) {");
        w.indent();
        w.line("Variable runtimeVar = new Variable();");
        w.line("runtimeVar.setName(entry.getKey());");
        w.line("runtimeVar.setValue(entry.getValue());");
        w.line("runtimeVar.setType(\"String\");");
        w.line("runtimeVar.setVariablesReference(0);");
        w.line("vars.add(runtimeVar);");
        w.dedent();
        w.line("}");
        w.line("java.util.List<Variable> extraVars = additionalVariables();");
        w.line("if (extraVars != null) { vars.addAll(extraVars); }");
        w.line("response.setVariables(vars.toArray(new Variable[0]));");
        w.dedent();
        w.line("}");
        w.line("return CompletableFuture.completedFuture(response);");
        w.dedent();
        w.line("}");
        w.blankLine();
    }

    /** The grammar's bindings in force where the current step starts. */
    static void emitBindings(IndentedWriter w) {
        for (String line : """
                private org.unlaxer.dsl.runtime.ScopeTree scopeTree;

                private Variable[] scopeBindings() {
                    Token current = currentStepToken();
                    int[] span = isAstRuntimeMode() ? currentAstSpan() : null;
                    if (span == null && current != null) span = tokenSourceSpan(current);
                    if (scopeTree == null || span == null) return new Variable[0];
                    var snapshot = new org.unlaxer.source.DocumentSnapshot("dap:source", 0, sourceContent);
                    List<Variable> variables = new ArrayList<>();
                    for (var binding : scopeTree.visibleAt(span[0])) {
                        var position = snapshot.lsp(binding.span().start());
                        Variable variable = new Variable();
                        variable.setName(binding.name());
                        variable.setValue((position.line() + sourceLineOffset + lineBase) + ":" + (position.character() + columnBase));
                        variable.setType("Binding");
                        variable.setVariablesReference(0);
                        variables.add(variable);
                    }
                    return variables.toArray(new Variable[0]);
                }
                """.split("\n", -1)) {
            w.line(line);
        }
    }

    /** disconnect() を出力する。 */
    static void emitDisconnect(IndentedWriter w) {
        w.line("@Override");
        w.line("public CompletableFuture<Void> disconnect(DisconnectArguments args) {");
        w.indent();
        w.line("configurationPending = false;");
        w.line("terminated = true; stepPoints = List.of(); astNodeTypes = List.of(); astNodeSpans = List.of(); runtimeProbeVariables = Map.of();");
        w.line("return CompletableFuture.completedFuture(null);");
        w.dedent();
        w.line("}");
        w.blankLine();
    }
}
