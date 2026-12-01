# Mini-SVM: build a small Solana virtual machine

You build a small Solana virtual machine in `crates/engine`. It takes one legacy transaction
and the state of the world, and decides what happens to it, stage by stage, the way a real SVM
does. A **differential harness** runs every test transaction through your engine and through
LiteSVM 0.18.2, the reference, and reports where the two disagree.

Your score is agreement with LiteSVM 0.18.2 under `LiteSVM::new()` defaults. It is not a
measure of validator correctness.

## Start here

```bash
cargo test --workspace
cargo run -p svm-lab-harness -- corpus/dev.jsonl --diffs
```

The second command scores your engine. Today it is an empty stub, so every stage reads 0%:

```text
Stage  Cases Agree  Share  Top mismatching field
S1        37     0     0%  result
...
Total    290     0     0%
```

`--diffs` lists, for every case you got wrong, the fields that differed. To see what the
reference itself does, run it against itself: `--engine reference`.

The toolchain comes from `rust-toolchain.toml` (rustc 1.97.1, which LiteSVM 0.18.2 needs).

## The stages

Ten stages, in the order the reference runs them. Before S6 a rejected transaction costs
nothing. From S6 on it pays the fee even if nothing else is saved.

| Stage | Question | Errors |
|---|---|---|
| S1 Sanitize | Is the transaction well formed? | `SanitizeFailure`, `AccountLoadedTwice`, `TooManyAccountLocks` |
| S1b Signatures | Did the signers sign this message? | `SignatureFailure` |
| S2 Freshness | Is the blockhash the current one? | `BlockhashNotFound` |
| S3 Budget parse | Are the compute-budget instructions valid? | `DuplicateInstruction`, `InstructionError(i, InvalidInstructionData)`, `InvalidLoadedAccountsDataSizeLimit` |
| S4 Replay | Was this signature processed already? | `AlreadyProcessed` |
| S5 Load and fee payer | Can the accounts be loaded, and can the payer pay? | `AccountNotFound`, `InvalidAccountForFee`, `InsufficientFundsForFee`, `InsufficientFundsForRent`, `MaxLoadedAccountsDataSizeExceeded` |
| S5b Program checks | Is every invoked program a program? | `InvalidProgramForExecution` |
| S6 Execute | Run the instructions | `InstructionError(index, inner)` |
| S7 Rent check | Is every account still rent-safe? | `InsufficientFundsForRent` |
| S8 Commit | Save the new state | none |

## Milestones

| M | Builds | Done when |
|---|---|---|
| M0 | Run the harness, read the report | Your stub scores 0% and the reference scores 100% against itself |
| M1 | S1, S1b, S2, S3, S4 | Agreement on the S1 to S4 dev cases meets the threshold |
| M2 | S5 and S5b, including the fee | Agreement on the S5 and S5b dev cases meets the threshold |
| M3 | S6 with the System program | Agreement on the S6 cases meets the threshold |
| M4 | S7 and S8 | Agreement on the S7 and S8 cases meets the threshold |
| M5 (stretch) | One SBF program on an embedded VM | It runs inside your engine and agrees with the reference |

Thresholds are set by the instructors from the pilot. The dev corpus has cases for S1 to S5b
today; cases for S6 to S8 arrive with those milestones.

## Rules

- **Your engine must not call LiteSVM**, or the harness that wraps it.
  `scripts/check-engine-deps.sh` fails the build if its dependency tree contains either. The
  Solana data types (transaction, message, account, address, hash, signature) are allowed, and
  `crates/engine/Cargo.toml` already declares them at the versions the reference uses. If you
  add another crate, commit the `Cargo.lock` that cargo updates. The reference's version is
  pinned in the root `Cargo.toml`, which you don't change.
- **Using an agent is allowed and expected.** Every disagreement you investigate goes in
  `DIVERGENCE.md`, classified as your bug, an agent error, a scope difference, or a corpus
  problem. A high score with an empty log is flagged for review.
- **There is no partial credit per case.** A case agrees only if every compared field matches,
  so the right error at the wrong stage is a disagreement.

## What your engine reports

`Engine::run` gets an `Input` and returns an `EngineRun`: the result, the error, the stage it
stopped at, the fee it charged, the compute units, and every account afterwards. Run each
transaction from a clean start: nothing may carry over from the one before.

- **The input** is the setup and the transaction bytes, and nothing else. Your engine never
  sees a case's expected result, its stage, its id or its note.
- **Your engine decides from its input alone.** It must not open files, read the environment
  or start a process; `scripts/check-engine-deps.sh` checks the source for that too.
- **The error** is written the way Rust's `Debug` prints Solana's `TransactionError`, for
  example `BlockhashNotFound` or `InstructionError(0, Custom(1))`.
- **For a stage you have not built**, return `Outcome::NotImplemented` with no stage. Never
  guess.
- **The world.** A case's `setup` is the whole state when the transaction arrives: the current
  blockhash, the signatures already processed, and every account the transaction names that
  exists. That includes the reference's own accounts where a transaction names them: the
  System program, the Compute Budget program, a sysvar. An address that is not listed is an
  account that does not exist. You need no table of built-in accounts.

The harness turns what you report into an observation record, the same way for both engines:

| Field | Compared |
|---|---|
| `result` (`ok`, `error`, `not_implemented`) | always |
| `error` | always |
| `stage` | always |
| `fee_withdrawn`, in lamports | always |
| `post_state`, a hash of the accounts afterwards | always |
| `compute_units` | from S6 onward |
| `logs`, `return_data` | recorded, not scored |

On a failed transaction the fee is measured from the payer's balance, not from what you say
you charged. The state hash covers the case's own accounts and the keys its transaction marks
writable.

## Handing in a milestone

Your repository is your own: created from the template in your GitHub account, public. For each
milestone, tag the commit you hand in and send the link:

```bash
git tag m1 && git push origin m1
# send: https://github.com/<you>/<your repo>/tree/m1
```

The tag is what gets scored, so later commits don't change it. Only `crates/engine` is
scored, on the dev corpus and on the held-out corpus. Your teacher also reads `SPEC.md`,
`DIVERGENCE.md` and `TIMELOG.md` at that tag.

## When your teacher announces an update

New test cases or a fix to the checker don't reach your repository on their own: a repository
made from a template never hears from it again. Run this, read the commit it makes, then push:

```bash
bash scripts/update-starter.sh
```

It replaces only what the template owns (the checker, the test cases, the scripts, CI, the
agent's rules). `crates/engine`, `SPEC.md`, `DIVERGENCE.md` and `TIMELOG.md` are never touched.

## What you submit

0. `TIMELOG.md`, filled in as you go. The day budgets for this project come from it.
1. This repository, with `SPEC.md`: a section for each stage, written before its code.
2. The conformance table by stage, with the case count beside every number.
3. `DIVERGENCE.md`, the divergence log.
4. The week-2 program running inside your engine (M5), or where the build stopped and why.
5. Before and after numbers that include correctness.
6. Your calibration score and harness delta, as in every project of the course.

## The corpus

`corpus/dev.jsonl` is yours to read: every case, every expected result, and a note on how each
case was built. It is a teaching aid, not the exam. Your final score also uses a held-out
corpus you never see, with different accounts, signatures and amounts throughout, and for that
you get only the share per stage. An engine that has learned the dev cases, not the rules,
does well on one and badly on the other.
