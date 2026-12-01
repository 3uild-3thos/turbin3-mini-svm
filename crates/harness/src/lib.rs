//! The differential harness: runs each corpus case on the reference and on the student's
//! engine, and reports where they differ.
//!
//! This is the only crate that may call LiteSVM.
//!
//! One case goes through these steps:
//!
//! 1. [`loader`] reads the corpus file and rejects a malformed line.
//! 2. [`reference`] builds the starting state on a fresh LiteSVM, runs the case, and checks
//!    the case's stage label against what the reference did.
//! 3. The candidate engine runs the same case.
//! 4. Both runs become an observation record, derived the same way.
//! 5. [`compare`] says which fields differ, and [`report`] counts agreement per stage.

pub mod compare;
pub mod loader;
pub mod reference;
pub mod report;
pub mod scope;
