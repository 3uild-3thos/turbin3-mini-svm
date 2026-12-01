//! `svm-lab <corpus.jsonl> [--engine <name>] [--diffs]`
//!
//! The engine is `student` (the default) or `reference`.
//!
//! Loads a corpus, runs every case on the reference and on the chosen engine, and prints the
//! per-stage report. Exits 1 if the corpus does not load or holds a bug.

use std::{env, path::PathBuf, process::ExitCode};

use svm_lab_engine::StudentEngine;
use svm_lab_harness::{loader::load_corpus, reference::ReferenceEngine, report};
use svm_lab_record::Engine;

const USAGE: &str = "usage: svm-lab <corpus.jsonl> [--engine student|reference] [--diffs]";

fn main() -> ExitCode {
    let mut path: Option<PathBuf> = None;
    let mut engine = "student".to_string();
    let mut diffs = false;

    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--engine" => match args.next() {
                Some(name) => engine = name,
                None => return usage("--engine needs a name"),
            },
            "--diffs" => diffs = true,
            "-h" | "--help" => {
                println!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            other if other.starts_with('-') => return usage(&format!("unknown option {other}")),
            other => path = Some(PathBuf::from(other)),
        }
    }
    let Some(path) = path else {
        return usage("no corpus file given");
    };

    let corpus = match load_corpus(&path) {
        Ok(corpus) => corpus,
        Err(errors) => {
            eprintln!("{} does not load:", path.display());
            for error in errors {
                eprintln!("  {error}");
            }
            return ExitCode::FAILURE;
        }
    };
    println!("Corpus: {}", path.display());
    println!("Cases:  {}\n", corpus.counts_line());

    let mut candidate: Box<dyn Engine> = match engine.as_str() {
        "student" => Box::new(StudentEngine),
        "reference" => Box::new(ReferenceEngine::new(corpus.dir.clone())),
        other => return usage(&format!("unknown engine {other}")),
    };

    let report = report::run(&corpus, candidate.as_mut());
    print!("{report}");

    if diffs {
        println!();
        for verdict in report.verdicts.iter().filter(|v| !v.agrees()) {
            let fields: Vec<&str> = verdict.mismatches.iter().map(|f| f.name()).collect();
            println!("{}: {}", verdict.id, fields.join(", "));
        }
    }

    if report.corpus_bugs.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn usage(problem: &str) -> ExitCode {
    eprintln!("{problem}\n{USAGE}");
    ExitCode::FAILURE
}
