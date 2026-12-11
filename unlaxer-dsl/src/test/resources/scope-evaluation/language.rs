
use generated::ast::Ast;
use std::rc::Rc;
use unlaxer_runtime::environment::{Closure, Environment, Unbound};

fn serve() {
    match std::env::args().nth(1).as_deref() {
        Some("lsp") => std::process::exit(generated::lsp::serve_stdio_status().unwrap()),
        Some("dap") => unlaxer_dap::Server::new(Debugger(generated::dap::backend())).serve_stdio().unwrap(),
        _ => panic!("probe, lsp or dap"),
    }
}

struct Debugger(unlaxer_dap::ScopedBackend);
impl unlaxer_dap::Backend for Debugger {
    fn steps(&mut self, snapshot: &unlaxer_runtime::source::Snapshot, arguments: &Value) -> Result<Vec<unlaxer_dap::Step>, String> {
        self.0.steps(snapshot, arguments)
    }
    fn scopes(&mut self, snapshot: &unlaxer_runtime::source::Snapshot) -> Option<ScopeTree> {
        self.0.scopes(snapshot)
    }
    fn resolve_source(&mut self, _: &str, original: &str, arguments: &Value) -> Result<unlaxer_dap::DebugSource, String> {
        Ok(unlaxer_dap::DebugSource { text: original.into(), line_offset: arguments["lineOffset"].as_u64().unwrap() as usize })
    }
}

fn evaluate(tree: unlaxer_runtime::Tree, scopes: &ScopeTree, result: &mut Value) {
    let scoped = generated::mapper::map_scoped(&tree).unwrap();
    // The snapshot and the AST outlive the parse.
    drop(tree);
    assert_eq!(&scoped.scopes, scopes);
    result["ast"] = serde_json::from_str(&scoped.ast.canonical_json()).unwrap();
    let mut evaluator = Evaluator { scopes, output: vec![] };
    let root = Environment::new();
    if let Err(Unbound(name)) = evaluator.run(&scoped.ast, &root) {
        evaluator.output.push(format!("unbound name: {name}"));
    }
    root.clear();
    result["output"] = json!(evaluator.output);
}

#[derive(Clone)]
enum Item {
    Number(i32),
    Function(Rc<Closure<Item, Ast>>),
}

/// The scope mode of a function comes from the snapshot.
struct Evaluator<'a> {
    scopes: &'a ScopeTree,
    output: Vec<String>,
}

impl Evaluator<'_> {
    fn run(&mut self, node: &Ast, environment: &Environment<Item>) -> Result<(), Unbound> {
        match node {
            Ast::Program { statements, .. } => statements.iter().try_for_each(|child| self.run(child, environment)),
            Ast::Block { statements, .. } => {
                let inner = environment.child();
                statements.iter().try_for_each(|child| self.run(child, &inner))
            }
            Ast::LetIn { r#let, body, .. } => {
                self.run(r#let, environment)?;
                self.run(body, environment)
            }
            Ast::Let { r#let, .. } => self.run(r#let, environment),
            Ast::Decl { name, value, .. } => {
                let value = self.value(value, environment)?;
                environment.define(name.as_str(), value);
                Ok(())
            }
            Ast::Assign { name, value, .. } => {
                let value = self.value(value, environment)?;
                environment.assign(name, value)
            }
            Ast::Print { value, .. } => {
                let number = self.number(value, environment)?;
                self.output.push(number.to_string());
                Ok(())
            }
            other => panic!("{other:?}"),
        }
    }
    fn number(&mut self, node: &Ast, environment: &Environment<Item>) -> Result<i32, Unbound> {
        match self.value(node, environment)? {
            Item::Number(number) => Ok(number),
            Item::Function(_) => panic!("not a number: {node:?}"),
        }
    }
    fn value(&mut self, node: &Ast, environment: &Environment<Item>) -> Result<Item, Unbound> {
        Ok(match node {
            Ast::Num { text, .. } => Item::Number(*text),
            Ast::Name { name, .. } => environment.get(name)?,
            Ast::Add { left, right: None, .. } => self.value(left, environment)?,
            Ast::Add { left, right: Some(right), .. } => {
                Item::Number(self.number(left, environment)? + self.number(right, environment)?)
            }
            Ast::Fn { span, .. } | Ast::Dyn { span, .. } => {
                let rule = if matches!(node, Ast::Fn { .. }) { "Fn" } else { "Dyn" };
                let scope = self.scopes.opened_by(rule, *span).unwrap();
                let mode = self.scopes.scopes()[scope].mode.unwrap();
                Item::Function(Rc::new(environment.close(mode, node.clone())))
            }
            Ast::Call { callee, argument, .. } => {
                let Item::Function(closure) = self.value(callee, environment)? else { panic!("not a function: {callee:?}") };
                let argument = self.value(argument, environment)?;
                let (Ast::Fn { param, body, .. } | Ast::Dyn { param, body, .. }) = &closure.code else { unreachable!() };
                let Ast::Param { name, .. } = &**param else { unreachable!() };
                let frame = closure.frame(environment);
                frame.define(name.as_str(), argument);
                self.value(body, &frame)?
            }
            other => panic!("{other:?}"),
        })
    }
}
