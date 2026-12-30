#[path = "../src/lexical.rs"]
mod lexical;
use std::time::{Duration, Instant};
use unlaxer_codegen::lexical::{LexicalExpression as Syntax, Op, Text};
use unlaxer_runtime::lexical::{LexicalExpression as Runtime, Op as RuntimeOp};

// 共通文法のコンパイル結果を実行する。計測対象の演算以外は受け付けない。
fn runtime(e: &Syntax) -> Runtime {
    let op = match e.op {
        Op::LITERAL => RuntimeOp::LITERAL,
        Op::XID_IDENTIFIER => RuntimeOp::XID_IDENTIFIER,
        Op::XID_CONTINUE => RuntimeOp::XID_CONTINUE,
        Op::NOT => RuntimeOp::NOT,
        Op::SEQUENCE => RuntimeOp::SEQUENCE,
        Op::CHOICE => RuntimeOp::CHOICE,
        Op::REPEAT => RuntimeOp::REPEAT,
        Op::RANGE => RuntimeOp::RANGE,
        Op::SCOPE => RuntimeOp::SCOPE,
        _ => panic!("計測文法に未対応の演算: {:?}", e.op),
    };
    Runtime {
        op,
        text: Box::leak(
            match &e.text {
                Text::Scalar(text) => text.clone(),
                Text::Utf16(_) => panic!("計測文法は scalar のみ"),
            }
            .into_boxed_str(),
        ),
        min: e.min,
        max: e.max,
        children: e.children.iter().map(runtime).collect(),
    }
}
fn sample(word: &Runtime, input: &str) -> f64 {
    let start = Instant::now();
    let mut count = 0;
    loop {
        assert_eq!(
            word.match_at(std::hint::black_box(input), 0),
            Some(input.len())
        );
        count += 1;
        let elapsed = start.elapsed();
        if elapsed >= Duration::from_millis(100) {
            return elapsed.as_nanos() as f64 / count as f64;
        }
    }
}
fn main() {
    let source = include_str!("../../../spec-corpus/xid-identifier/boundary-scaling.ubnf");
    let inputs = ["if".repeat(3999) + "ab", "if".repeat(7999) + "ab"];
    println!("境界\t8000字_ns\t16000字_ns\t比");
    for boundary in ["XID_IDENTIFIER", "XID_CONTINUE"] {
        let file = unlaxer_ubnf::parse(&source.replace("XID_CONTINUE", boundary)).unwrap();
        let compiled = lexical::compile(&file.grammars[0]).unwrap();
        let word = runtime(&compiled["WORD"]);
        for input in &inputs {
            sample(&word, input);
        }
        let mut samples = [Vec::with_capacity(9), Vec::with_capacity(9)];
        for sample_index in 0..9 {
            for turn in 0..2 {
                let size = (sample_index + turn) % 2;
                samples[size].push(sample(&word, &inputs[size]));
            }
        }
        samples[0].sort_by(f64::total_cmp);
        samples[1].sort_by(f64::total_cmp);
        let ratio = samples[1][4] / samples[0][4];
        println!("{boundary}\t{}\t{}\t{ratio}", samples[0][4], samples[1][4]);
        if boundary == "XID_CONTINUE" {
            assert!(ratio <= 3.0, "8000→16000字の比: {ratio}");
        }
    }
}
