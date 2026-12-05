package org.unlaxer.dsl.codegen;

import org.unlaxer.dsl.bootstrap.UBNFAST.GrammarDecl;
import org.unlaxer.dsl.bootstrap.UBNFAST.StringSettingValue;

/** Generates a lifecycle-aware launcher without exiting an embedding application. */
public class LSPLauncherGenerator implements CodeGenerator {
    @Override
    public GeneratedSource generate(GrammarDecl grammar) {
        org.unlaxer.dsl.bootstrap.RegexRetirement.requireValid(grammar);
        String packageName = grammar.settings().stream()
            .filter(s -> "package".equals(s.key()))
            .map(s -> s.value() instanceof StringSettingValue sv ? sv.value() : "")
            .findFirst().orElse("generated");
        String launcherClass = grammar.name() + "LspLauncher";
        String serverClass = grammar.name() + "LanguageServer";
        String body = """
            package %s;

            import java.io.IOException;
            import java.io.InputStream;
            import java.io.OutputStream;
            import java.util.concurrent.CompletableFuture;
            import java.util.concurrent.ExecutionException;
            import java.util.concurrent.Executors;
            import org.eclipse.lsp4j.launch.LSPLauncher;
            import org.eclipse.lsp4j.services.LanguageClient;
            import org.eclipse.lsp4j.jsonrpc.RemoteEndpoint;
            import org.eclipse.lsp4j.jsonrpc.json.MessageJsonHandler;
            import org.eclipse.lsp4j.jsonrpc.json.StreamMessageConsumer;

            %spublic abstract class %s {

                protected abstract %s createServer();

                /** Standalone entry point used by generated extension JAR manifests. */
                public static void main(String[] args) throws Exception {
                    var launcher = new %s() {
                        @Override protected %s createServer() { return new %s() {}; }
                    };
                    System.exit(launcher.launchStdio());
                }

                public void launch() throws IOException {
                    launch(System.in, System.out);
                }

                /** Stdio mains apply this status; library methods never call System.exit. */
                public int launchStdio() throws IOException {
                    try { return launch(System.in, System.out).get(); }
                    catch (InterruptedException error) { Thread.currentThread().interrupt(); throw new IOException(error); }
                    catch (ExecutionException error) { throw new IOException("LSP transport failed", error.getCause()); }
                }

                /** Owns its worker threads and closes input on exit; output remains caller-owned. */
                public CompletableFuture<Integer> launch(InputStream input, OutputStream output) throws IOException {
                    var server = createServer();
                    var executor = Executors.newCachedThreadPool();
                    var requests = Executors.newSingleThreadExecutor();
                    var pending = java.util.concurrent.ConcurrentHashMap.<CompletableFuture<?>>newKeySet();
                    try {
                        var builder = new LSPLauncher.Builder<LanguageClient>() {
                            @Override protected RemoteEndpoint createRemoteEndpoint(MessageJsonHandler handler) {
                                var writer = wrapMessageConsumer(new StreamMessageConsumer(output, handler));
                                var delegate = server.lifecycleEndpoint();
                                var dispatch = new org.eclipse.lsp4j.jsonrpc.Endpoint() {
                                    @Override public CompletableFuture<?> request(String method, Object params) {
                                        var result = new CompletableFuture<Object>();
                                        if (!java.util.Set.of("initialize", "shutdown", "unlaxer/configure").contains(method)) pending.add(result);
                                        result.whenComplete((value, error) -> pending.remove(result));
                                        requests.execute(() -> {
                                            if (result.isCancelled()) return;
                                            try (var scope = new org.unlaxer.context.ParseCancellation(result::isCancelled)) {
                                                var operation = delegate.request(method, params);
                                                result.whenComplete((value, error) -> { if (result.isCancelled()) operation.cancel(true); });
                                                operation.whenComplete((value, error) -> {
                                                    if (error == null) result.complete(value);
                                                    else result.completeExceptionally(error);
                                                });
                                            } catch (Throwable failure) { result.completeExceptionally(failure); }
                                        });
                                        return result;
                                    }
                                    @Override public void notify(String method, Object params) {
                                        if ("exit".equals(method)) {
                                            pending.forEach(future -> future.cancel(true));
                                            try { requests.submit(() -> delegate.notify(method, params)).get(); }
                                            catch (InterruptedException error) { Thread.currentThread().interrupt(); }
                                            catch (ExecutionException error) { throw new java.util.concurrent.CompletionException(error.getCause()); }
                                        } else requests.execute(() -> delegate.notify(method, params));
                                    }
                                };
                                var endpoint = new RemoteEndpoint(writer, dispatch);
                                handler.setMethodProvider(endpoint);
                                endpoint.setJsonHandler(handler);
                                return endpoint;
                            }
                        };
                        var launcher = builder.setLocalService(server).setRemoteInterface(LanguageClient.class)
                            .setInput(input).setOutput(output).setExecutorService(executor).create();
                        server.connect(launcher.getRemoteProxy());
                        var exit = server.exitStatus();
                        exit.thenRun(() -> { try { input.close(); } catch (IOException ignored) {} });
                        var listening = launcher.startListening();
                        var completion = new CompletableFuture<Integer>();
                        executor.execute(() -> {
                            int status = 1;
                            Throwable failure = null;
                            try {
                                listening.get();
                                status = exit.getNow(1);
                            } catch (InterruptedException error) {
                                Thread.currentThread().interrupt();
                                failure = error;
                            } catch (ExecutionException error) {
                                if (exit.isDone()) status = exit.join();
                                else failure = error.getCause();
                            } finally {
                                pending.forEach(future -> future.cancel(true));
                                requests.shutdown();
                                try { if (!requests.awaitTermination(5, java.util.concurrent.TimeUnit.SECONDS)) requests.shutdownNow(); }
                                catch (InterruptedException error) { requests.shutdownNow(); Thread.currentThread().interrupt(); }
                                executor.shutdown();
                            }
                            if (failure == null) completion.complete(status);
                            else completion.completeExceptionally(failure);
                        });
                        return completion;
                    } catch (RuntimeException | Error error) {
                        requests.shutdownNow();
                        executor.shutdownNow();
                        throw error;
                    }
                }
            }
            """.formatted(packageName, CodeGenerator.generatedAnnotation("org.unlaxer.dsl.codegen.LSPLauncherGenerator"), launcherClass, serverClass, launcherClass, serverClass, serverClass);
        return new GeneratedSource(packageName, launcherClass, body);
    }
}
