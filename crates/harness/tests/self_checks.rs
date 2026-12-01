//! M0 is done when these pass.
//!
//! The harness produces a score. These tests are what make the score mean something:
//!
//! 1. The reference against itself scores 100%.
//! 2. The reference against an empty engine scores 0%. (`EmptyEngine`, never the student's:
//!    theirs stops being empty at M1.)
//! 3. Change one field of a record by hand, and the harness reports a mismatch on exactly
//!    that field. Once for each of the six compared fields.
//!
//! The third is not optional. A comparator that only looked at `error` would pass the first
//! two.

use std::path::Path;

use svm_lab_harness::{
    compare::{mismatches, Field},
    loader::{load_corpus, Corpus},
    reference::{check_expected, prepare, run_case, ReferenceEngine},
    report,
};
use svm_lab_record::{Blob, EmptyEngine, Observation, Outcome, Stage};

fn seed() -> Corpus {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../corpus/seed.jsonl");
    load_corpus(Path::new(path)).unwrap_or_else(|errors| panic!("{path}: {errors:?}"))
}

/// The reference's record for one seed case.
fn reference_record(corpus: &Corpus, id: &str) -> Observation {
    let case = corpus
        .cases
        .iter()
        .find(|c| c.id == id)
        .unwrap_or_else(|| panic!("no case {id} in the seed corpus"));
    run_case(case, &corpus.dir).unwrap().observation()
}

// --- the corpus and the reference ----------------------------------------------------------

#[test]
fn the_seed_corpus_has_a_case_for_every_stage() {
    let corpus = seed();
    for (stage, count) in corpus.count_per_stage() {
        assert!(count > 0, "no case for {stage}: {}", corpus.counts_line());
    }
}

#[test]
fn the_same_case_set_up_twice_gives_the_same_starting_state() {
    let corpus = seed();
    for case in &corpus.cases {
        let first = prepare(case, &corpus.dir).unwrap().starting_state_hash();
        let second = prepare(case, &corpus.dir).unwrap().starting_state_hash();
        assert_eq!(first, second, "{}", case.id);
    }
}

#[test]
fn the_reference_fills_a_record_for_every_case_and_every_label_fits() {
    let corpus = seed();
    for case in &corpus.cases {
        let reference = run_case(case, &corpus.dir).unwrap_or_else(|bug| panic!("{bug}"));
        let record = reference.observation();
        check_expected(case, &record).unwrap_or_else(|bug| panic!("{bug}"));

        assert_eq!(record.stage, Some(case.expected_stage), "{}", case.id);
        assert_eq!(record.post_state.len(), 64, "{}", case.id);
        // Compute units are recorded from S6 onward, and only then.
        assert_eq!(
            record.compute_units.is_some(),
            case.expected_stage.executes(),
            "{}",
            case.id
        );
        // Before S6 a failed transaction costs nothing. From S6 on it pays the fee.
        assert_eq!(
            record.fee_withdrawn > 0,
            case.expected_stage.executes(),
            "{}",
            case.id
        );
    }
}

#[test]
fn a_case_declares_every_account_its_transaction_can_see() {
    // A case's setup is the whole state of the world. If its transaction names an account
    // the reference holds on its own (a built-in program, a sysvar), the case must list it,
    // or an engine would need a private copy of the reference's furniture.
    use svm_lab_harness::{reference::ambient_accounts, scope::decode_tx};

    let corpus = seed();
    for case in &corpus.cases {
        let tx = decode_tx(&case.tx.0).unwrap();
        let missing = ambient_accounts(&tx, &case.setup.accounts);
        assert!(
            missing.is_empty(),
            "{} does not declare {:?}",
            case.id,
            missing.iter().map(|a| a.address).collect::<Vec<_>>()
        );
    }
}

// --- self-check 1 ----------------------------------------------------------------------------

#[test]
fn self_check_1_the_reference_against_itself_scores_100_percent() {
    let corpus = seed();
    // Two independent runs per case, each on a fresh instance. Comparing a record with itself
    // would prove nothing.
    let mut candidate = ReferenceEngine::new(corpus.dir.clone());
    let report = report::run(&corpus, &mut candidate);

    assert!(report.corpus_bugs.is_empty(), "{:?}", report.corpus_bugs);
    assert_eq!(report.cases(), corpus.cases.len());
    assert_eq!(report.agree(), report.cases(), "\n{report}");
    assert_eq!(report.agreement(), Some(1.0));
}

// --- self-check 2 ----------------------------------------------------------------------------

#[test]
fn self_check_2_the_reference_against_the_empty_stub_scores_0_percent() {
    let corpus = seed();
    let report = report::run(&corpus, &mut EmptyEngine);

    assert!(report.corpus_bugs.is_empty(), "{:?}", report.corpus_bugs);
    assert_eq!(report.cases(), corpus.cases.len());
    assert_eq!(
        report.agree(),
        0,
        "a case agreed with an empty engine:\n{report}"
    );
    assert_eq!(report.agreement(), Some(0.0));

    // The stub disagrees on `result` itself, on every case, including the ones the reference
    // rejects. That is why `not_implemented` is its own result and not a kind of error.
    for verdict in &report.verdicts {
        assert!(
            verdict.mismatches.contains(&Field::Result),
            "{}: {:?}",
            verdict.id,
            verdict.mismatches
        );
    }
    for row in report.rows() {
        assert_eq!(row.agree, 0, "{}", row.stage);
        assert_eq!(
            row.top_mismatch.map(|(field, _)| field),
            Some(Field::Result)
        );
    }
}

#[test]
fn before_execution_the_stub_matches_on_state_and_fee_and_still_disagrees() {
    // The stub changes nothing, and neither does a transaction rejected before S6. So their
    // state hashes and fees are equal. The case is still a disagreement: one field is enough.
    let corpus = seed();
    let report = report::run(&corpus, &mut EmptyEngine);
    let verdict = report.verdicts.iter().find(|v| v.id == "S2-Z2").unwrap();

    assert_eq!(
        verdict.mismatches,
        [Field::Result, Field::Error, Field::Stage]
    );
    assert_eq!(verdict.reference.post_state, verdict.candidate.post_state);
}

// --- self-check 3 ----------------------------------------------------------------------------

#[test]
fn self_check_3_changing_one_field_is_reported_on_exactly_that_field() {
    // An S6 case: it has an error, a fee and compute units, so every field holds something.
    let base = reference_record(&seed(), "S6-Z6a");
    assert!(base.error.is_some() && base.fee_withdrawn > 0 && base.compute_units.is_some());

    for field in Field::ALL {
        let mut changed = base.clone();
        match field {
            Field::Result => changed.result = Outcome::Ok,
            Field::Error => changed.error = Some("SomethingElse".into()),
            Field::Stage => changed.stage = Some(Stage::S7),
            Field::FeeWithdrawn => changed.fee_withdrawn += 1,
            Field::PostState => changed.post_state = "0".repeat(64),
            Field::ComputeUnits => changed.compute_units = base.compute_units.map(|cu| cu + 1),
        }
        assert_ne!(changed, base, "the test did not change {field}");
        assert_eq!(mismatches(&base, &changed), [field], "changing {field}");
        assert_eq!(
            mismatches(&changed, &base),
            [field],
            "and the other way round"
        );
    }
}

#[test]
fn two_identical_records_have_no_mismatch() {
    let record = reference_record(&seed(), "S8-Z8");
    assert!(mismatches(&record, &record.clone()).is_empty());
}

#[test]
fn logs_and_return_data_are_recorded_but_not_compared() {
    let base = reference_record(&seed(), "S8-Z8");
    assert!(
        !base.logs.is_empty(),
        "a successful transfer logs something"
    );

    let mut changed = base.clone();
    changed.logs = vec!["something else entirely".into()];
    changed.return_data = Some(Blob(vec![1, 2, 3]));

    assert_ne!(changed, base);
    assert!(mismatches(&base, &changed).is_empty());
}

// --- a bad corpus is a corpus bug, never a score ---------------------------------------------

#[test]
fn a_label_the_reference_cannot_explain_is_a_corpus_bug() {
    let corpus = seed();
    let relabel = |id: &str, stage: Stage| {
        let mut case = corpus.cases.iter().find(|c| c.id == id).unwrap().clone();
        case.expected_stage = stage;
        run_case(&case, &corpus.dir).err().map(|bug| bug.reason)
    };

    // The wrong error for the stage.
    let reason = relabel("S2-Z2", Stage::S4).expect("BlockhashNotFound is not a replay");
    assert!(
        reason.contains("is not an error that stage produces"),
        "{reason}"
    );

    // The right kind of error, but the fee shows execution ran: S6, not S3.
    let reason = relabel("S6-Z6a", Stage::S3).expect("the payer was charged");
    assert!(reason.contains("so execution ran"), "{reason}");

    // A rent error with the fee charged is S7, not the S5 rent error.
    let reason = relabel("S7-Z7", Stage::S5).expect("the payer was charged");
    assert!(reason.contains("so execution ran"), "{reason}");

    // A success is S8 and nothing else.
    let reason = relabel("S8-Z8", Stage::S6).expect("it succeeded");
    assert!(reason.contains("accepted the transaction"), "{reason}");
    let reason = relabel("S6-Z6a", Stage::S8).expect("it failed");
    assert!(reason.contains("rejected it"), "{reason}");
}

#[test]
fn a_broken_case_is_reported_and_left_out_of_the_score() {
    let mut corpus = seed();
    let total = corpus.cases.len();
    // A typed-in `expected` that the reference does not produce.
    corpus.cases[0].expected.fee_withdrawn += 1;
    // A label that does not fit.
    corpus.cases[1].expected_stage = Stage::S8;

    let report = report::run(&corpus, &mut ReferenceEngine::new(corpus.dir.clone()));

    assert_eq!(report.corpus_bugs.len(), 2, "{:?}", report.corpus_bugs);
    assert!(report.corpus_bugs[0].reason.contains("fee_withdrawn"));
    assert_eq!(report.cases(), total - 2, "broken cases are not scored");
    assert_eq!(report.agree(), total - 2);
}

// --- the report --------------------------------------------------------------------------------

#[test]
fn the_report_prints_cases_agreement_and_share_for_each_stage() {
    let corpus = seed();
    let against_stub = report::run(&corpus, &mut EmptyEngine).to_string();
    let against_itself =
        report::run(&corpus, &mut ReferenceEngine::new(corpus.dir.clone())).to_string();

    assert!(against_stub.contains("Stage  Cases Agree  Share  Top mismatching field"));
    for stage in Stage::ALL {
        let row = |text: &str| {
            text.lines()
                .find(|line| line.split_whitespace().next() == Some(&stage.to_string()))
                .map(str::to_string)
                .unwrap_or_else(|| panic!("no row for {stage} in:\n{text}"))
        };
        assert!(
            row(&against_stub).ends_with("0%  result"),
            "{}",
            row(&against_stub)
        );
        assert!(
            row(&against_itself).ends_with("100%  -"),
            "{}",
            row(&against_itself)
        );
    }
    assert!(against_stub
        .lines()
        .any(|l| l.starts_with("Total") && l.ends_with("0%")));
    assert!(against_itself
        .lines()
        .any(|l| l.starts_with("Total") && l.ends_with("100%")));
}
