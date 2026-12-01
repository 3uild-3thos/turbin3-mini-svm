# Mini-SVM

README.md has the task. You build the engine in crates/engine, one stage at a time.
This is not an Anchor program: the unit of work is a stage, its spec is a section of SPEC.md,
and the add-instruction skill does not apply.

## Commands
- Test `cargo test --workspace` · Lint `cargo clippy --workspace --all-targets -- -D warnings`
- Score `cargo run -p svm-lab-harness -- corpus/dev.jsonl --diffs`
- Rules `bash scripts/check-engine-deps.sh`

## Scope
- Change files only under crates/engine, plus SPEC.md, DIVERGENCE.md, TIMELOG.md and the
  student's own notes, and Cargo.lock when a crate is added to the engine.
- If a stage has no section in SPEC.md yet, change no code for it. Draft the section first (the
  checks in order, and the error each gives), show it, and wait for the student to approve it.
- Every disagreement you investigate gets a row in DIVERGENCE.md, with its cause.

## Rules
- Locked files are listed in .claude/locked: the harness, the record types, the corpus and the
  scripts. They are the judge. If one looks wrong, stop and say why.
- The engine must not depend on litesvm or on the harness, and must not open files, read the
  environment or start a process.
- Never make a case agree by special-casing it. The held-out corpus has different accounts,
  signatures and amounts.
- For a stage that is not built, return `Outcome::NotImplemented`. Never guess.
- Finish every task with: files changed, commands run, the score per stage before and after,
  and which cases still disagree.
