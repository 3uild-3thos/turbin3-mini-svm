//! The student's mini-SVM.
//!
//! At M0 it is an empty stub: it runs nothing and says so, in the shape the harness expects.
//! From M1 on, this is the crate a student fills in, one stage at a time.
//!
//! This crate must not depend on LiteSVM, or on the harness that wraps it. The Solana data
//! types (transaction, message, account, address, hash, signature) are allowed.
//! `scripts/check-engine-deps.sh` checks the rule on every build.

use svm_lab_record::{Engine, EngineRun, Input, Outcome};

/// The engine under test.
#[derive(Default)]
pub struct StudentEngine;

impl Engine for StudentEngine {
    fn name(&self) -> &str {
        "student"
    }

    fn run(&mut self, input: &Input) -> EngineRun {
        EngineRun {
            result: Outcome::NotImplemented,
            error: Some("NotImplemented".into()),
            stage: None,
            fee_reported: 0,
            compute_units: 0,
            logs: vec![],
            return_data: None,
            // Nothing ran, so nothing changed.
            accounts_after: input.accounts_before(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use svm_lab_record::example_case;

    #[test]
    fn bytes_that_are_not_a_transaction_change_nothing_and_cost_nothing() {
        // True at every milestone, so it never has to be deleted: at M0 the stub runs nothing,
        // and from M1 these four bytes are rejected at S1, before any fee or any change.
        let case = example_case();
        let run = StudentEngine.run(&case.input());

        assert_ne!(run.result, Outcome::Ok);
        assert_eq!(run.fee_reported, 0);
        assert_eq!(run.accounts_after, case.accounts_before());
    }
}
