//! Steps 2 and 3: build a case's starting state on a fresh LiteSVM, run the case, and write
//! down what happened.
//!
//! The reference returns an error, not a stage, and some errors come from more than one stage.
//! So the stage in the reference's record is the case's own label, and [`check_label`] makes
//! sure the label fits what the reference did. A case that does not fit is a bug in the
//! corpus, never a student's mistake.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt, fs,
    path::{Path, PathBuf},
};

use indexmap::IndexMap;
use litesvm::{
    types::{TransactionMetadata, TransactionResult},
    LiteSVM,
};
use solana_account::Account;
use solana_signature::Signature;
use solana_transaction::Transaction;
use solana_transaction_error::TransactionError;
use svm_lab_record::{
    state_hash, AccountSpec, AccountState, Address, Blob, Case, Engine, EngineRun, Expected, Input,
    Observation, Outcome, Source, Split, Stage,
};

use crate::scope::{to_record, to_solana, writable_keys, Scope};

/// The reference version. `Cargo.toml` pins it with `=`, and a test checks the lockfile.
pub const LITESVM_VERSION: &str = "0.18.2";

/// How many signatures the reference remembers for the replay check (S4).
///
/// Set explicitly, and well above the default. In LiteSVM 0.18.2 asking for a capacity at or
/// below what a fresh instance already has shrinks an empty history to nothing, which switches
/// the replay check off without a word. `tests/reference_pin.rs` shows both.
pub const HISTORY_CAPACITY: usize = 1024;

/// A case names the blockhash it runs under. The reference reaches it by expiring a fresh
/// instance this many times at most.
pub const MAX_EXPIRIES: u32 = 8;

/// A reference engine built from scratch: `LiteSVM::new()` defaults (signature check,
/// blockhash check and the built-in programs on), with the history capacity pinned.
///
/// Building one loads every built-in program and takes about a tenth of a second.
pub fn fresh_reference() -> LiteSVM {
    LiteSVM::new().with_transaction_history(HISTORY_CAPACITY)
}

thread_local! {
    static TEMPLATE: LiteSVM = fresh_reference();
}

/// A reference engine for one case: a copy of a pristine one.
///
/// Every case gets its own. A transaction that fails during execution stays in the history,
/// so a shared instance would let one case change the next. A copy is as isolated as a
/// fresh build and far cheaper; `tests/reference_pin.rs` checks that nothing leaks from one
/// copy to the next.
///
/// The history capacity is set again on every copy. Copying an empty history drops its
/// capacity to zero, and in LiteSVM 0.18.2 a capacity of zero means the replay check is off.
pub fn new_reference() -> LiteSVM {
    TEMPLATE
        .with(LiteSVM::clone)
        .with_transaction_history(HISTORY_CAPACITY)
}

/// Something wrong with a corpus case, found while running it on the reference.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CorpusBug {
    pub case_id: String,
    pub reason: String,
}

impl fmt::Display for CorpusBug {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.case_id, self.reason)
    }
}

/// A case set up and ready to run.
pub struct Prepared {
    svm: LiteSVM,
    pub scope: Scope,
    /// The scoped accounts just before the case's transaction.
    pub before: BTreeMap<Address, AccountState>,
}

impl Prepared {
    /// The hash of the starting state. Setting the same case up twice must give this twice.
    pub fn starting_state_hash(&self) -> String {
        state_hash(
            self.scope
                .addresses
                .iter()
                .map(|a| (*a, self.before.get(a))),
        )
    }
}

/// One account as the reference holds it right now.
fn account_state(svm: &LiteSVM, address: &Address) -> Option<AccountState> {
    let account = svm.get_account(&to_solana(address))?;
    Some(AccountState {
        lamports: account.lamports,
        owner: to_record(&account.owner),
        executable: account.executable,
        data: Blob(account.data),
    })
}

/// The scoped accounts the reference holds right now.
fn snapshot(svm: &LiteSVM, addresses: &BTreeSet<Address>) -> BTreeMap<Address, AccountState> {
    addresses
        .iter()
        .filter_map(|address| Some((*address, account_state(svm, address)?)))
        .collect()
}

/// The reference's own accounts that a transaction can see.
///
/// The reference holds accounts no case sets up: its built-in programs, its sysvars. A
/// transaction that names one sees it: its size counts towards the loaded-data limit, and
/// whether it is executable decides whether it can be invoked. So a case must declare them,
/// or an engine would have to carry a private copy of the reference's furniture.
///
/// Returns, for each account key the reference holds and `declared` lacks, that account;
/// and the owner of each such account where the reference holds that too, since a program's
/// loader is looked up by address without being named.
pub fn ambient_accounts(tx: &Transaction, declared: &[AccountSpec]) -> Vec<AccountSpec> {
    let svm = new_reference();
    let mut known: BTreeSet<Address> = declared.iter().map(|a| a.address).collect();
    let mut ambient = Vec::new();
    let mut add = |address: Address, ambient: &mut Vec<AccountSpec>| -> Option<Address> {
        if !known.insert(address) {
            return None;
        }
        let state = account_state(&svm, &address)?;
        let owner = state.owner;
        ambient.push(AccountSpec {
            address,
            lamports: state.lamports,
            owner: state.owner,
            executable: state.executable,
            data: state.data,
        });
        Some(owner)
    };
    for key in &tx.message.account_keys {
        if let Some(owner) = add(to_record(key), &mut ambient) {
            add(owner, &mut ambient);
        }
    }
    ambient
}

/// Step 2: the starting state. The clock, the blockhash, the accounts, the programs and the
/// already-processed signatures a case describes, on a fresh instance.
///
/// Accounts are written directly, never through an airdrop: the airdrop account is random.
pub fn prepare(case: &Case, corpus_dir: &Path) -> Result<Prepared, CorpusBug> {
    let bug = |reason: String| CorpusBug {
        case_id: case.id.clone(),
        reason,
    };
    let mut scope = Scope::of(case).map_err(&bug)?;
    let mut svm = new_reference();
    // An account the reference already holds, that the case never declared, is the
    // reference's own furniture: a built-in program, a sysvar. It stays out of scope whatever
    // position the transaction lists it in. A student's engine has no reason to hold a copy.
    let declared: BTreeSet<Address> = case.setup.accounts.iter().map(|a| a.address).collect();
    scope
        .addresses
        .retain(|a| declared.contains(a) || svm.get_account(&to_solana(a)).is_none());

    svm.warp_to_slot(case.setup.clock_slot);

    let mut expiries = 0;
    while svm.latest_blockhash().to_bytes() != case.setup.blockhash.0 {
        if expiries == MAX_EXPIRIES {
            return Err(bug(format!(
                "blockhash {} is not one of the first {MAX_EXPIRIES} the reference produces",
                case.setup.blockhash
            )));
        }
        svm.expire_blockhash();
        expiries += 1;
    }

    for spec in &case.setup.accounts {
        // A case lists the reference's own accounts too, where its transaction names them
        // (see `ambient_accounts`). Those are already here, and are left alone.
        if account_state(&svm, &spec.address).as_ref() == Some(&spec.state()) {
            continue;
        }
        let account = Account {
            lamports: spec.lamports,
            data: spec.data.0.clone(),
            owner: to_solana(&spec.owner),
            executable: spec.executable,
            rent_epoch: 0,
        };
        svm.set_account(to_solana(&spec.address), account)
            .map_err(|e| bug(format!("can't set account {}: {e:?}", spec.address)))?;
    }

    for program in &case.setup.programs {
        let path = corpus_dir.join(&program.elf);
        let elf = fs::read(&path)
            .map_err(|e| bug(format!("can't read program {}: {e}", path.display())))?;
        svm.add_program(to_solana(&program.address), &elf)
            .map_err(|e| bug(format!("can't load program {}: {e:?}", program.address)))?;
    }

    if !case.setup.processed_signatures.is_empty() {
        // The replay check only asks whether a signature is known, so what is stored against
        // each one does not matter.
        let entries: IndexMap<Signature, TransactionResult> = case
            .setup
            .processed_signatures
            .iter()
            .map(|s| (Signature::from(s.0), Ok(TransactionMetadata::default())))
            .collect();
        svm.restore_transaction_history(entries, HISTORY_CAPACITY);
    }

    let before = snapshot(&svm, &scope.addresses);
    Ok(Prepared { svm, scope, before })
}

/// The world after some earlier transactions have run, for building a replay case.
///
/// Runs `earlier`, in order, on a fresh reference holding `accounts`. Returns the accounts as
/// they stand afterwards, and for each transaction whether the reference now remembers its
/// signature. A transaction rejected before execution is not remembered, so a case that
/// "replays" one is not a replay at all.
pub fn world_after(
    accounts: &[AccountSpec],
    earlier: &[Transaction],
) -> Result<(Vec<AccountSpec>, Vec<bool>), String> {
    let mut svm = new_reference();
    let mut addresses: BTreeSet<Address> = accounts.iter().map(|a| a.address).collect();
    for spec in accounts {
        let account = Account {
            lamports: spec.lamports,
            data: spec.data.0.clone(),
            owner: to_solana(&spec.owner),
            executable: spec.executable,
            rent_epoch: 0,
        };
        svm.set_account(to_solana(&spec.address), account)
            .map_err(|e| format!("can't set account {}: {e:?}", spec.address))?;
    }

    let mut remembered = Vec::new();
    for tx in earlier {
        // The reference's own accounts are left out, as in `prepare`.
        let mine: Vec<Address> = writable_keys(tx)
            .into_iter()
            .filter(|a| addresses.contains(a) || svm.get_account(&to_solana(a)).is_none())
            .collect();
        addresses.extend(mine);
        let signature = tx.signatures.first().copied();
        let _ = svm.send_transaction(tx.clone());
        // A transaction with no signature is rejected at S1 and can't be remembered.
        remembered.push(signature.is_some_and(|s| svm.get_transaction(&s).is_some()));
    }

    let after = snapshot(&svm, &addresses)
        .into_iter()
        .filter(|(_, state)| state.lamports > 0)
        .map(|(address, state)| AccountSpec {
            address,
            lamports: state.lamports,
            owner: state.owner,
            executable: state.executable,
            data: state.data,
        })
        .collect();
    Ok((after, remembered))
}

/// What the reference did with a case, with the typed error kept for [`check_label`].
pub struct ReferenceRun {
    pub run: EngineRun,
    pub error: Option<TransactionError>,
    pub scope: Scope,
    pub before: BTreeMap<Address, AccountState>,
}

impl ReferenceRun {
    /// The reference's observation record for this case.
    pub fn observation(&self) -> Observation {
        Observation::from_run(
            &self.run,
            &self.scope.addresses,
            self.scope.payer,
            &self.before,
        )
    }
}

/// Step 3: run a prepared case on the reference.
fn execute(mut prepared: Prepared, case: &Case) -> ReferenceRun {
    let outcome = prepared.svm.send_transaction(prepared.scope.tx.clone());
    let (result, error, stage, meta) = match outcome {
        Ok(meta) => (Outcome::Ok, None, Stage::S8, meta),
        // The reference can't say which stage rejected the transaction. The case can.
        Err(failed) => (
            Outcome::Error,
            Some(failed.err),
            case.expected_stage,
            failed.meta,
        ),
    };
    let run = EngineRun {
        result,
        // The error is recorded as the Debug form of `TransactionError`, for example
        // `BlockhashNotFound` or `InstructionError(0, Custom(1))`.
        error: error.as_ref().map(|e| format!("{e:?}")),
        stage: Some(stage),
        fee_reported: meta.fee,
        compute_units: meta.compute_units_consumed,
        logs: meta.logs,
        return_data: Some(meta.return_data.data)
            .filter(|data| !data.is_empty())
            .map(Blob),
        accounts_after: snapshot(&prepared.svm, &prepared.scope.addresses),
    };
    ReferenceRun {
        run,
        error,
        scope: prepared.scope,
        before: prepared.before,
    }
}

/// The errors each stage can produce. Read off the LiteSVM 0.18.2 source, then held to the
/// seed corpus: a case whose error is not listed for its label fails [`check_label`].
fn error_fits(stage: Stage, error: &TransactionError) -> bool {
    use TransactionError as E;
    match stage {
        Stage::S1 => matches!(
            error,
            E::SanitizeFailure | E::AccountLoadedTwice | E::TooManyAccountLocks
        ),
        Stage::S1b => matches!(error, E::SignatureFailure),
        Stage::S2 => matches!(error, E::BlockhashNotFound),
        Stage::S3 => matches!(
            error,
            E::DuplicateInstruction(_)
                | E::InstructionError(..)
                | E::InvalidLoadedAccountsDataSizeLimit
        ),
        Stage::S4 => matches!(error, E::AlreadyProcessed),
        Stage::S5 => matches!(
            error,
            E::AccountNotFound
                | E::InvalidAccountForFee
                | E::InsufficientFundsForFee
                | E::InsufficientFundsForRent { .. }
                | E::MaxLoadedAccountsDataSizeExceeded
        ),
        Stage::S5b => matches!(
            error,
            E::InvalidProgramForExecution | E::ProgramAccountNotFound
        ),
        Stage::S6 => matches!(error, E::InstructionError(..)),
        Stage::S7 => matches!(error, E::InsufficientFundsForRent { .. }),
        Stage::S8 => false,
    }
}

/// Does the case's stage label fit what the reference did?
///
/// - A success must be labelled S8, and only a success may be.
/// - The error must be one the labelled stage can produce.
/// - Before S6 nothing executed: no compute units, and the payer lost nothing.
/// - At S6 and S7 execution ran: the payer lost the fee.
///
/// The last two are what tell an S3 instruction error from an S6 one, and an S5 rent error
/// from an S7 one.
pub fn check_label(case: &Case, reference: &ReferenceRun) -> Result<(), CorpusBug> {
    let stage = case.expected_stage;
    let fail = |reason: String| {
        Err(CorpusBug {
            case_id: case.id.clone(),
            reason: format!("labelled {stage}, but {reason}"),
        })
    };

    let Some(error) = &reference.error else {
        return match stage {
            Stage::S8 => Ok(()),
            _ => fail("the reference accepted the transaction".into()),
        };
    };
    if stage == Stage::S8 {
        return fail(format!("the reference rejected it with {error:?}"));
    }
    if !error_fits(stage, error) {
        return fail(format!("{error:?} is not an error that stage produces"));
    }

    let lamports = |accounts: &BTreeMap<Address, AccountState>| {
        reference
            .scope
            .payer
            .and_then(|p| accounts.get(&p))
            .map_or(0, |a| a.lamports)
    };
    let payer_lost =
        lamports(&reference.before).saturating_sub(lamports(&reference.run.accounts_after));

    if stage.executes() {
        if payer_lost == 0 {
            return fail("the payer was not charged, so nothing executed".into());
        }
    } else {
        if payer_lost != 0 {
            return fail(format!(
                "the payer lost {payer_lost} lamports, so execution ran"
            ));
        }
        if reference.run.compute_units != 0 {
            return fail(format!(
                "{} compute units were used, so execution ran",
                reference.run.compute_units
            ));
        }
    }
    Ok(())
}

/// How many lamports the fee payer lost over the run.
fn payer_lost(reference: &ReferenceRun) -> u64 {
    let lamports = |accounts: &BTreeMap<Address, AccountState>| {
        reference
            .scope
            .payer
            .and_then(|p| accounts.get(&p))
            .map_or(0, |a| a.lamports)
    };
    lamports(&reference.before).saturating_sub(lamports(&reference.run.accounts_after))
}

/// Runs one case on a fresh reference without checking its label. For a case that has no
/// label yet: see [`infer_stage`].
pub fn run_unchecked(case: &Case, corpus_dir: &Path) -> Result<ReferenceRun, CorpusBug> {
    Ok(execute(prepare(case, corpus_dir)?, case))
}

/// The stage the reference stopped at, read off what it did: its error, and whether
/// execution ran (the payer was charged, or compute units were used).
///
/// The reference never names a stage, but the two together pin one down for every error the
/// corpus has met. `None` means an error this table has not met: something to look at, not
/// something to guess.
pub fn infer_stage(reference: &ReferenceRun) -> Option<Stage> {
    use TransactionError as E;
    let Some(error) = &reference.error else {
        return Some(Stage::S8);
    };
    let executed = payer_lost(reference) > 0 || reference.run.compute_units > 0;
    let stage = match error {
        E::InstructionError(..) if executed => Stage::S6,
        E::InsufficientFundsForRent { .. } if executed => Stage::S7,
        _ if executed => return None,
        E::SanitizeFailure | E::AccountLoadedTwice | E::TooManyAccountLocks => Stage::S1,
        E::SignatureFailure => Stage::S1b,
        E::BlockhashNotFound => Stage::S2,
        E::DuplicateInstruction(_)
        | E::InstructionError(..)
        | E::InvalidLoadedAccountsDataSizeLimit => Stage::S3,
        E::AlreadyProcessed => Stage::S4,
        E::AccountNotFound
        | E::InvalidAccountForFee
        | E::InsufficientFundsForFee
        | E::InsufficientFundsForRent { .. }
        | E::MaxLoadedAccountsDataSizeExceeded => Stage::S5,
        E::InvalidProgramForExecution | E::ProgramAccountNotFound => Stage::S5b,
        _ => return None,
    };
    Some(stage)
}

/// Runs one case on a fresh reference, and checks its label.
pub fn run_case(case: &Case, corpus_dir: &Path) -> Result<ReferenceRun, CorpusBug> {
    let reference = execute(prepare(case, corpus_dir)?, case);
    check_label(case, &reference)?;
    Ok(reference)
}

/// Does the corpus line's `expected` still match what the pinned reference does?
pub fn check_expected(case: &Case, observed: &Observation) -> Result<(), CorpusBug> {
    let expected = &case.expected;
    let differences: Vec<&str> = [
        (expected.result != observed.result, "result"),
        (expected.error != observed.error, "error"),
        (
            expected.fee_withdrawn != observed.fee_withdrawn,
            "fee_withdrawn",
        ),
        (
            expected.post_state_hash != observed.post_state,
            "post_state_hash",
        ),
        (
            expected.compute_units != observed.compute_units,
            "compute_units",
        ),
    ]
    .into_iter()
    .filter_map(|(differs, name)| differs.then_some(name))
    .collect();

    if differences.is_empty() {
        Ok(())
    } else {
        Err(CorpusBug {
            case_id: case.id.clone(),
            reason: format!(
                "`expected` no longer matches the reference on: {}",
                differences.join(", ")
            ),
        })
    }
}

/// The reference as an [`Engine`], so it can sit on the candidate's side too. That is the
/// first self-check: the reference against itself.
pub struct ReferenceEngine {
    corpus_dir: PathBuf,
}

impl ReferenceEngine {
    pub fn new(corpus_dir: impl Into<PathBuf>) -> Self {
        ReferenceEngine {
            corpus_dir: corpus_dir.into(),
        }
    }
}

impl Engine for ReferenceEngine {
    fn name(&self) -> &str {
        "reference"
    }

    /// Like any engine, the reference here sees only the setup and the transaction. It has
    /// no label to borrow, so the stage it reports is the one its own behaviour implies.
    ///
    /// # Panics
    ///
    /// On a setup or transaction the reference can't run at all. The harness runs the
    /// reference side first and never hands a broken case to a candidate, so reaching this
    /// means the engine was called on its own.
    fn run(&mut self, input: &Input) -> EngineRun {
        let case = Case {
            id: "candidate".into(),
            expected_stage: Stage::S8,
            source: Source::Generated,
            split: Split::Dev,
            note: String::new(),
            setup: input.setup.clone(),
            tx: input.tx.clone(),
            expected: Expected {
                result: Outcome::NotImplemented,
                error: None,
                fee_withdrawn: 0,
                post_state_hash: String::new(),
                compute_units: None,
            },
        };
        match run_unchecked(&case, &self.corpus_dir) {
            Ok(mut reference) => {
                reference.run.stage = infer_stage(&reference);
                reference.run
            }
            Err(bug) => panic!("corpus bug: {bug}"),
        }
    }
}
