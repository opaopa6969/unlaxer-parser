/// Extra Java provider classes for the authoring diagnostics; see docs/ubnf-authoring-lsp.md.
const JAVA_CLASS_INDEX: &str = "UNLAXER_JAVA_CLASS_INDEX";

fn main() {
    if let Some(path) = std::env::var_os(JAVA_CLASS_INDEX).filter(|path| !path.is_empty()) {
        let mut classes = unlaxer_generator::validation::JavaClasses::bundled();
        let loaded = std::fs::read_to_string(&path)
            .map_err(|error| error.to_string())
            .and_then(|index| classes.add_provider(&index));
        match loaded {
            Ok(()) => classes.install(),
            // The editor still works with the bundled classes.
            Err(error) => eprintln!("UBNF LSP: {JAVA_CLASS_INDEX}: {error}"),
        }
    }
    let status = unlaxer_ubnf_lsp::Server::default()
        .serve(&mut std::io::stdin().lock(), &mut std::io::stdout().lock())
        .unwrap_or_else(|error| {
            eprintln!("UBNF LSP: {error}");
            1
        });
    std::process::exit(status);
}
