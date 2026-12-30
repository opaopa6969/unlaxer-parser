import * as path from "path";
import * as vscode from "vscode";
import { LanguageClient, LanguageClientOptions, ServerOptions } from "vscode-languageclient/node";
import { registerHelp } from "./help";
import { registerPlayground } from "./playground";

/** Until the server runs, only the message below is shown: a second one from the library hides which setting to check (#1116). */
class AuthoringClient extends LanguageClient {
  started = false;

  error(message: string, data?: unknown, showNotification?: boolean | "force"): void {
    super.error(message, data, this.started ? showNotification : false);
  }
}

let client: AuthoringClient | undefined;
let outputChannel: vscode.OutputChannel | undefined;

function getBundledJarPath(context: vscode.ExtensionContext): string {
  return context.asAbsolutePath(path.join("server-dist", "ubnf-lsp-server.jar"));
}

export async function activate(context: vscode.ExtensionContext): Promise<void> {
  registerHelp(context);
  const config: vscode.WorkspaceConfiguration =
    vscode.workspace.getConfiguration("ubnfLsp");

  const javaPath: string  = config.get<string>("server.javaPath", "java");
  const configuredJar: string = config.get<string>("server.jarPath", "");
  const jvmArgs: string[] = config.get<string[]>("server.jvmArgs", []) ?? [];

  const jarPath: string = configuredJar.trim().length > 0
    ? configuredJar
    : getBundledJarPath(context);

  outputChannel = vscode.window.createOutputChannel("UBNF LSP");
  outputChannel.appendLine(`[ubnf-lsp] java: ${javaPath}`);
  outputChannel.appendLine(`[ubnf-lsp] jar:  ${jarPath}`);
  registerPlayground(context, {javaPath, jarPath, jvmArgs, output: outputChannel});

  const backend = config.get<string>("server.backend", "java");
  const rustPath = config.get<string>("server.rustPath", "ubnf-language-server");
  outputChannel.appendLine(`[ubnf-lsp] backend: ${backend}`);
  const serverOptions: ServerOptions = backend === "rust" ? {
    command: rustPath, args: [], options: {}
  } : {
    command: javaPath,
    args: [...jvmArgs, "--enable-preview", "-jar", jarPath],
    options: {}
  };

  const clientOptions: LanguageClientOptions = {
    documentSelector: [{ scheme: "file", language: "ubnf" }],
    outputChannel
  };

  const starting = client = new AuthoringClient(
    "ubnfLanguageServer",
    "UBNF Language Server",
    serverOptions,
    clientOptions
  );

  context.subscriptions.push(
    vscode.commands.registerCommand("ubnfLsp.showServerOutput", () => {
      outputChannel?.show(true);
    })
  );

  context.subscriptions.push(vscode.workspace.registerTextDocumentContentProvider("ubnf-package", {
    async provideTextDocumentContent(uri: vscode.Uri): Promise<string> {
      const source = await client?.sendRequest<string | null>("ubnf/packageSource", {uri: uri.toString()});
      if (source == null) throw new Error("検証済み package source がありません。import 元の文法を開いてください。");
      return source;
    }
  }));

  starting.start().then(
    () => {
      starting.started = true;
      outputChannel?.appendLine("[ubnf-lsp] language server started");
    },
    (error: unknown) => {
      outputChannel?.appendLine(`[ubnf-lsp] failed to start: ${String(error)}`);
      client = undefined; // A client that never ran cannot be stopped.
      void vscode.window.showErrorMessage(
        `UBNF language server failed to start (${backend}). ` +
        (backend === "rust" ? "Check ubnfLsp.server.rustPath. " : "Java 21+ is required. ") +
        "See output channel 'UBNF LSP' for details.",
        "Go to output"
      ).then(choice => { if (choice) outputChannel?.show(true); });
    }
  );

  context.subscriptions.push({
    dispose: () => {
      void client?.stop();
    }
  });
}

export async function deactivate(): Promise<void> {
  if (client != null) {
    await client.stop();
  }
}
