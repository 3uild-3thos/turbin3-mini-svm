//! Step 5: compare two observation records, field by field.
//!
//! One mismatched field makes the whole case a disagreement. There is no partial credit, so
//! an engine can't score by getting the error right for the wrong reason.

use std::fmt;

use svm_lab_record::Observation;

/// A compared field of the observation record. `logs` and `return_data` are recorded but not
/// compared, so they are not here.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Field {
    Result,
    Error,
    Stage,
    FeeWithdrawn,
    PostState,
    ComputeUnits,
}

impl Field {
    pub const ALL: [Field; 6] = [
        Field::Result,
        Field::Error,
        Field::Stage,
        Field::FeeWithdrawn,
        Field::PostState,
        Field::ComputeUnits,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Field::Result => "result",
            Field::Error => "error",
            Field::Stage => "stage",
            Field::FeeWithdrawn => "fee_withdrawn",
            Field::PostState => "post_state",
            Field::ComputeUnits => "compute_units",
        }
    }
}

impl fmt::Display for Field {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// Every compared field on which the two records differ, in field order. Empty means the
/// engines agree on the case.
///
/// `compute_units` is compared only from S6 onward. Before that both records hold `None`, so
/// the plain comparison already does the right thing.
pub fn mismatches(reference: &Observation, candidate: &Observation) -> Vec<Field> {
    Field::ALL
        .into_iter()
        .filter(|field| match field {
            Field::Result => reference.result != candidate.result,
            Field::Error => reference.error != candidate.error,
            Field::Stage => reference.stage != candidate.stage,
            Field::FeeWithdrawn => reference.fee_withdrawn != candidate.fee_withdrawn,
            Field::PostState => reference.post_state != candidate.post_state,
            Field::ComputeUnits => reference.compute_units != candidate.compute_units,
        })
        .collect()
}
