//! Steps 4 to 6: run a corpus through the reference and a candidate engine, and count
//! agreement per stage.

use std::{collections::BTreeMap, fmt};

use svm_lab_record::{Engine, Observation, Outcome, Stage};

use crate::{
    compare::{mismatches, Field},
    loader::Corpus,
    reference::{check_expected, run_case, CorpusBug},
};

/// What happened with one case.
#[derive(Debug, Clone)]
pub struct Verdict {
    pub id: String,
    pub stage: Stage,
    /// The fields that differed. Empty means the engines agree.
    pub mismatches: Vec<Field>,
    pub reference: Observation,
    pub candidate: Observation,
}

impl Verdict {
    pub fn agrees(&self) -> bool {
        self.mismatches.is_empty()
    }
}

/// One row of the per-stage report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StageRow {
    pub stage: Stage,
    pub cases: usize,
    pub agree: usize,
    /// The field that differed in the most cases of this stage, and in how many.
    pub top_mismatch: Option<(Field, usize)>,
}

/// The result of running one corpus against one candidate engine.
#[derive(Debug)]
pub struct Report {
    pub candidate: String,
    pub verdicts: Vec<Verdict>,
    /// Cases the reference itself could not run as labelled. They are not scored.
    pub corpus_bugs: Vec<CorpusBug>,
}

/// Runs every case on a fresh reference and on the candidate, and compares the two records.
pub fn run(corpus: &Corpus, candidate: &mut dyn Engine) -> Report {
    let mut verdicts = Vec::new();
    let mut corpus_bugs = Vec::new();

    for case in &corpus.cases {
        let reference = match run_case(case, &corpus.dir) {
            Ok(reference) => reference,
            Err(bug) => {
                corpus_bugs.push(bug);
                continue;
            }
        };
        let reference_record = reference.observation();
        if let Err(bug) = check_expected(case, &reference_record) {
            corpus_bugs.push(bug);
            continue;
        }

        // The candidate's record is derived exactly as the reference's was: same scope, same
        // payer, same starting state.
        let candidate_record = Observation::from_run(
            &candidate.run(&case.input()),
            &reference.scope.addresses,
            reference.scope.payer,
            &reference.before,
        );
        verdicts.push(Verdict {
            id: case.id.clone(),
            stage: case.expected_stage,
            mismatches: mismatches(&reference_record, &candidate_record),
            reference: reference_record,
            candidate: candidate_record,
        });
    }

    Report {
        candidate: candidate.name().to_string(),
        verdicts,
        corpus_bugs,
    }
}

/// A share as a whole percentage, or a dash when there are no cases to take a share of.
fn share(agree: usize, cases: usize) -> String {
    if cases == 0 {
        "-".into()
    } else {
        format!("{:.0}%", 100.0 * agree as f64 / cases as f64)
    }
}

impl Report {
    /// One row per stage that has cases, in pipeline order.
    pub fn rows(&self) -> Vec<StageRow> {
        Stage::ALL
            .into_iter()
            .filter_map(|stage| {
                let verdicts: Vec<&Verdict> =
                    self.verdicts.iter().filter(|v| v.stage == stage).collect();
                if verdicts.is_empty() {
                    return None;
                }
                let mut by_field: BTreeMap<Field, usize> = BTreeMap::new();
                for field in verdicts.iter().flat_map(|v| &v.mismatches) {
                    *by_field.entry(*field).or_default() += 1;
                }
                // The most frequent field; on a tie, the one that comes first in the record.
                let top_mismatch = by_field
                    .into_iter()
                    .max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(&a.0)));
                Some(StageRow {
                    stage,
                    cases: verdicts.len(),
                    agree: verdicts.iter().filter(|v| v.agrees()).count(),
                    top_mismatch,
                })
            })
            .collect()
    }

    pub fn cases(&self) -> usize {
        self.verdicts.len()
    }

    pub fn agree(&self) -> usize {
        self.verdicts.iter().filter(|v| v.agrees()).count()
    }

    /// Cases this engine rejected at an earlier stage than the reference stopped at, counted by
    /// the stage where this engine rejected them. A rule that is too strict shows up here: the
    /// case it loses belongs to a later stage, so its own stage's row looks perfect.
    pub fn rejected_too_early(&self) -> BTreeMap<Stage, usize> {
        let mut out = BTreeMap::new();
        for v in &self.verdicts {
            if v.candidate.result == Outcome::Error {
                if let Some(at) = v.candidate.stage {
                    if at < v.stage {
                        *out.entry(at).or_insert(0) += 1;
                    }
                }
            }
        }
        out
    }

    /// Agreement over the whole corpus, from 0.0 to 1.0. `None` when nothing was scored.
    pub fn agreement(&self) -> Option<f64> {
        (self.cases() > 0).then(|| self.agree() as f64 / self.cases() as f64)
    }
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "Engine: {}", self.candidate)?;
        writeln!(
            f,
            "{:<6} {:>5} {:>5} {:>6}  Top mismatching field",
            "Stage", "Cases", "Agree", "Share"
        )?;
        for row in self.rows() {
            let top = row
                .top_mismatch
                .map_or("-".to_string(), |(field, _)| field.to_string());
            writeln!(
                f,
                "{:<6} {:>5} {:>5} {:>6}  {}",
                row.stage.to_string(),
                row.cases,
                row.agree,
                share(row.agree, row.cases),
                top
            )?;
        }
        writeln!(
            f,
            "{:<6} {:>5} {:>5} {:>6}",
            "Total",
            self.cases(),
            self.agree(),
            share(self.agree(), self.cases())
        )?;
        let early = self.rejected_too_early();
        if !early.is_empty() {
            let total: usize = early.values().sum();
            let by_stage: Vec<String> = early.iter().map(|(s, n)| format!("{s} {n}")).collect();
            writeln!(
                f,
                "Rejected too early: {total} case(s) the reference took further, rejected at {} \
                 (a rule there is too strict)",
                by_stage.join(", ")
            )?;
        }
        if !self.corpus_bugs.is_empty() {
            writeln!(f, "\nCorpus bugs (not scored): {}", self.corpus_bugs.len())?;
            for bug in &self.corpus_bugs {
                writeln!(f, "  {bug}")?;
            }
        }
        Ok(())
    }
}
