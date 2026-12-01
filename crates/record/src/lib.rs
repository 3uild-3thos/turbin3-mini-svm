//! The types both engines share: the corpus case, what an engine reports after a run, the
//! observation record the harness compares, and the state hash.
//!
//! Nothing here depends on Solana or on LiteSVM, so the student's engine can use this crate
//! without pulling the reference into its dependency tree.
//!
//! Two rules decide the shape of everything below:
//!
//! 1. An engine reports facts (the result, the stage, the accounts afterwards). The harness
//!    derives the compared fields from those facts, the same way for both engines. A student
//!    can't lose a case to a hashing detail that says nothing about how a transaction runs.
//! 2. A record must come out byte-identical for identical behaviour. So the state hash covers
//!    only the accounts a case names, in a fixed layout, and leaves out `rent_epoch`.

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    str::FromStr,
};

use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde::{de::Error as _, Deserialize, Deserializer, Serialize, Serializer};
use sha2::{Digest, Sha256};

// ---------------------------------------------------------------------------------------------
// Small value types
// ---------------------------------------------------------------------------------------------

/// 32 bytes, written as base58: an account address or a blockhash.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Bytes32(pub [u8; 32]);

pub type Address = Bytes32;
pub type Blockhash = Bytes32;

impl fmt::Display for Bytes32 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&bs58::encode(self.0).into_string())
    }
}

impl fmt::Debug for Bytes32 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl FromStr for Bytes32 {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let bytes = bs58::decode(s)
            .into_vec()
            .map_err(|e| format!("not base58: {e}"))?;
        let array: [u8; 32] = bytes
            .try_into()
            .map_err(|b: Vec<u8>| format!("expected 32 bytes, got {}", b.len()))?;
        Ok(Bytes32(array))
    }
}

impl Serialize for Bytes32 {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Bytes32 {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer)?
            .parse()
            .map_err(D::Error::custom)
    }
}

/// Bytes, written as base64: account data, a serialized transaction, return data.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct Blob(pub Vec<u8>);

impl fmt::Debug for Blob {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Blob({} bytes)", self.0.len())
    }
}

impl Serialize for Blob {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&STANDARD.encode(&self.0))
    }
}

impl<'de> Deserialize<'de> for Blob {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        STANDARD
            .decode(text)
            .map(Blob)
            .map_err(|e| D::Error::custom(format!("not base64: {e}")))
    }
}

/// A transaction signature: 64 bytes, written as base58.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Signature64(pub [u8; 64]);

impl fmt::Display for Signature64 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&bs58::encode(self.0).into_string())
    }
}

impl fmt::Debug for Signature64 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl FromStr for Signature64 {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let bytes = bs58::decode(s)
            .into_vec()
            .map_err(|e| format!("not base58: {e}"))?;
        let array: [u8; 64] = bytes
            .try_into()
            .map_err(|b: Vec<u8>| format!("expected 64 bytes, got {}", b.len()))?;
        Ok(Signature64(array))
    }
}

impl Serialize for Signature64 {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Signature64 {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer)?
            .parse()
            .map_err(D::Error::custom)
    }
}

/// The ten stages, in the order the reference runs them. The order of the variants is the
/// order of the pipeline, so `Stage::S5 < Stage::S6` means "S5 runs first".
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Stage {
    /// Sanitize: is the transaction well formed?
    S1,
    /// Signature verify.
    S1b,
    /// Freshness: is the blockhash recent?
    S2,
    /// Compute-budget parse.
    S3,
    /// Replay: was this signature seen before?
    S4,
    /// Load accounts and validate the fee payer.
    S5,
    /// Program checks: is every invoked program executable?
    S5b,
    /// Execute. From here on a failed transaction still pays its fee.
    S6,
    /// Rent check after execution.
    S7,
    /// Commit. A successful transaction ends here.
    S8,
}

impl Stage {
    pub const ALL: [Stage; 10] = [
        Stage::S1,
        Stage::S1b,
        Stage::S2,
        Stage::S3,
        Stage::S4,
        Stage::S5,
        Stage::S5b,
        Stage::S6,
        Stage::S7,
        Stage::S8,
    ];

    /// True from S6 onward: execution started, so the fee is charged and compute units count.
    pub fn executes(self) -> bool {
        self >= Stage::S6
    }
}

impl fmt::Display for Stage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self, f)
    }
}

/// How a run ended. `NotImplemented` is its own value, not a kind of error: an empty engine
/// must disagree with the reference on `result` itself, including on cases the reference
/// rejects.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Ok,
    Error,
    NotImplemented,
}

// ---------------------------------------------------------------------------------------------
// The corpus case
// ---------------------------------------------------------------------------------------------

/// What an account holds. `rent_epoch` is deliberately absent: loading an account rewrites it,
/// so it is not part of the behaviour a student's engine is checked on.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
#[serde(deny_unknown_fields)]
pub struct AccountState {
    pub lamports: u64,
    pub owner: Address,
    pub executable: bool,
    pub data: Blob,
}

/// One account in a case's starting state.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
#[serde(deny_unknown_fields)]
pub struct AccountSpec {
    pub address: Address,
    pub lamports: u64,
    pub owner: Address,
    pub executable: bool,
    pub data: Blob,
}

impl AccountSpec {
    pub fn state(&self) -> AccountState {
        AccountState {
            lamports: self.lamports,
            owner: self.owner,
            executable: self.executable,
            data: self.data.clone(),
        }
    }
}

/// A program a case needs loaded: its address and the path of its ELF, relative to the corpus
/// file.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
#[serde(deny_unknown_fields)]
pub struct ProgramSpec {
    pub address: Address,
    pub elf: String,
}

/// The state of the world at the moment a case's transaction arrives. It is complete: an
/// engine needs nothing that happened earlier.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
#[serde(deny_unknown_fields)]
pub struct Setup {
    pub accounts: Vec<AccountSpec>,
    pub programs: Vec<ProgramSpec>,
    pub clock_slot: u64,
    /// The blockhash the engine treats as recent when the case's transaction arrives.
    pub blockhash: Blockhash,
    /// Signatures the engine has already processed. A replay case lists its own first
    /// signature here, and `accounts` already holds whatever that earlier send did.
    ///
    /// This is a list of signatures, not of earlier transactions, on purpose: with earlier
    /// transactions, an engine could only get a replay case right once it could execute them,
    /// and the replay check (S4) comes four stages before execution (S6).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub processed_signatures: Vec<Signature64>,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Zoo,
    Mutation,
    Generated,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Split {
    Dev,
    Heldout,
}

/// What the reference did with the case. Always produced by running the reference, never
/// typed by hand.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
#[serde(deny_unknown_fields)]
pub struct Expected {
    pub result: Outcome,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Lamports the fee payer lost to the fee. An amount, not a yes or no, so a wrong fee is
    /// caught too.
    pub fee_withdrawn: u64,
    pub post_state_hash: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compute_units: Option<u64>,
}

/// One corpus case: one line of the corpus file.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
#[serde(deny_unknown_fields)]
pub struct Case {
    pub id: String,
    /// The stage the instructor says this case stops at. The reference returns an error, not
    /// a stage, and some errors come from more than one stage, so the stage is a label.
    pub expected_stage: Stage,
    pub source: Source,
    pub split: Split,
    /// How the case was built, in a sentence. For the person reading a diff; never compared.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    pub setup: Setup,
    /// The signed legacy transaction, serialized.
    pub tx: Blob,
    pub expected: Expected,
}

impl Case {
    /// Reads one corpus line. An unknown field, a bad stage, a bad address or bad base64 is an
    /// error, with the reason.
    pub fn parse_line(line: &str) -> Result<Case, String> {
        serde_json::from_str(line).map_err(|e| e.to_string())
    }

    /// Writes the case as one corpus line.
    pub fn to_line(&self) -> String {
        serde_json::to_string(self).expect("a case always serializes")
    }

    /// The starting accounts, by address.
    pub fn accounts_before(&self) -> BTreeMap<Address, AccountState> {
        self.setup.accounts_before()
    }

    /// What an engine is given: the setup and the transaction, and nothing else.
    pub fn input(&self) -> Input {
        Input {
            setup: self.setup.clone(),
            tx: self.tx.clone(),
        }
    }
}

impl Setup {
    /// The starting accounts, by address.
    pub fn accounts_before(&self) -> BTreeMap<Address, AccountState> {
        self.accounts
            .iter()
            .map(|a| (a.address, a.state()))
            .collect()
    }
}

/// Everything an engine is given about a case: the state of the world, and the transaction.
///
/// Not the case itself. A case also holds what the reference did with it and the stage it
/// stops at, and an engine handed those could score 100% by repeating them. The id and the
/// note stay out too, so that nothing but the transaction and the world can decide an
/// engine's answer.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Input {
    pub setup: Setup,
    /// The signed legacy transaction, serialized.
    pub tx: Blob,
}

impl Input {
    /// The starting accounts, by address.
    pub fn accounts_before(&self) -> BTreeMap<Address, AccountState> {
        self.setup.accounts_before()
    }
}

// ---------------------------------------------------------------------------------------------
// What an engine reports, and what the harness compares
// ---------------------------------------------------------------------------------------------

/// The facts an engine reports after running one case.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct EngineRun {
    pub result: Outcome,
    /// The error variant, with the instruction index and inner error for an S6 failure.
    pub error: Option<String>,
    /// The stage the engine stopped at: S8 for a success, `None` if it did not run the case.
    pub stage: Option<Stage>,
    /// The fee the engine says it charged. Used for a success, where the payer's balance also
    /// moves for other reasons; on an error the harness measures the balance instead.
    pub fee_reported: u64,
    pub compute_units: u64,
    pub logs: Vec<String>,
    pub return_data: Option<Blob>,
    /// Every account the engine holds after the transaction. An address that is missing is an
    /// account that does not exist.
    pub accounts_after: BTreeMap<Address, AccountState>,
}

/// An engine: the reference, or the student's mini-SVM.
pub trait Engine {
    fn name(&self) -> &str;

    /// Runs one transaction from a clean start. Nothing may carry over from an earlier one.
    fn run(&mut self, input: &Input) -> EngineRun;
}

/// An engine that runs nothing and says so. The harness's self-checks measure against this,
/// never against the student's engine: the student's engine starts as a copy of it, but stops
/// being empty at M1, and a locked test that needed it to stay empty would go red the moment
/// a student implemented their first stage.
#[derive(Default)]
pub struct EmptyEngine;

impl Engine for EmptyEngine {
    fn name(&self) -> &str {
        "empty"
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
            accounts_after: input.accounts_before(),
        }
    }
}

/// The notes taken about one run. Two engines agree on a case only if every compared field of
/// their two records matches.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
#[serde(deny_unknown_fields)]
pub struct Observation {
    /// Compared always.
    pub result: Outcome,
    /// Compared always.
    pub error: Option<String>,
    /// Compared always.
    pub stage: Option<Stage>,
    /// Compared always.
    pub fee_withdrawn: u64,
    /// Compared always. See [`state_hash`].
    pub post_state: String,
    /// Compared from S6 onward; `None` before that.
    pub compute_units: Option<u64>,
    /// Recorded, not scored.
    pub logs: Vec<String>,
    /// Recorded, not scored.
    pub return_data: Option<Blob>,
}

impl Observation {
    /// Derives the record from what an engine reported.
    ///
    /// - `scope` is the set of addresses the case is about: its setup accounts plus the
    ///   account keys its transaction marks writable. Only these enter the state hash.
    /// - `payer` is the transaction's fee payer, when the transaction could be read at all.
    /// - `before` is the starting state.
    pub fn from_run(
        run: &EngineRun,
        scope: &BTreeSet<Address>,
        payer: Option<Address>,
        before: &BTreeMap<Address, AccountState>,
    ) -> Observation {
        let lamports = |accounts: &BTreeMap<Address, AccountState>, address: &Address| {
            accounts.get(address).map_or(0, |a| a.lamports)
        };
        let fee_withdrawn = match run.result {
            // On a success the payer's balance also moves for transfers, so the fee can't be
            // read off it. The reported fee is used, and the state hash holds the engine to it.
            Outcome::Ok => run.fee_reported,
            // On an error nothing else may change, so whatever the payer lost is the fee.
            Outcome::Error => payer.map_or(0, |p| {
                lamports(before, &p).saturating_sub(lamports(&run.accounts_after, &p))
            }),
            Outcome::NotImplemented => 0,
        };
        Observation {
            result: run.result,
            error: run.error.clone(),
            stage: run.stage,
            fee_withdrawn,
            post_state: state_hash(scope.iter().map(|a| (*a, run.accounts_after.get(a)))),
            compute_units: run
                .stage
                .filter(|s| s.executes())
                .map(|_| run.compute_units),
            logs: run.logs.clone(),
            return_data: run.return_data.clone(),
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The state hash
// ---------------------------------------------------------------------------------------------

/// The domain tag. Change the layout below and this must change with it.
const STATE_HASH_TAG: &[u8] = b"turbin3-svm-lab/state/v1";

/// SHA-256 over a set of accounts, as lowercase hex.
///
/// The accounts are sorted by address first, so the order they are given in does not matter.
/// An account that is missing and an account with zero lamports hash the same: both mean "no
/// account here".
///
/// Layout, all integers little-endian:
///
/// ```text
/// tag | count u64 | for each account, by address:
///     address 32 | 0u8                                            (absent)
///     address 32 | 1u8 | lamports u64 | owner 32 | executable u8 | data_len u64 | data
/// ```
///
/// # Panics
///
/// If the same address is given twice: that is a bug in the caller, and picking one of the two
/// silently would hide it.
pub fn state_hash<'a>(
    accounts: impl IntoIterator<Item = (Address, Option<&'a AccountState>)>,
) -> String {
    let mut sorted: BTreeMap<Address, Option<&AccountState>> = BTreeMap::new();
    for (address, state) in accounts {
        let previous = sorted.insert(address, state);
        assert!(
            previous.is_none(),
            "state_hash: address {address} given twice"
        );
    }

    let mut hasher = Sha256::new();
    hasher.update(STATE_HASH_TAG);
    hasher.update((sorted.len() as u64).to_le_bytes());
    for (address, state) in sorted {
        hasher.update(address.0);
        match state.filter(|s| s.lamports > 0) {
            None => hasher.update([0u8]),
            Some(s) => {
                hasher.update([1u8]);
                hasher.update(s.lamports.to_le_bytes());
                hasher.update(s.owner.0);
                hasher.update([u8::from(s.executable)]);
                hasher.update((s.data.0.len() as u64).to_le_bytes());
                hasher.update(&s.data.0);
            }
        }
    }
    format!("{:x}", hasher.finalize())
}

// ---------------------------------------------------------------------------------------------
// An example case, for documentation and tests
// ---------------------------------------------------------------------------------------------

/// A small, well-formed case: one funded account, no programs, an opaque transaction. The
/// transaction bytes are not a real transaction; use this to exercise the schema, not an
/// engine.
pub fn example_case() -> Case {
    let payer = Bytes32([7; 32]);
    let system_program = Bytes32([0; 32]);
    let accounts = vec![AccountSpec {
        address: payer,
        lamports: 1_000_000,
        owner: system_program,
        executable: false,
        data: Blob(vec![]),
    }];
    // The case stops before execution, so nothing changes: the state after is the state before.
    let before: Vec<(Address, AccountState)> =
        accounts.iter().map(|a| (a.address, a.state())).collect();
    let post_state_hash = state_hash(before.iter().map(|(k, v)| (*k, Some(v))));
    Case {
        id: "S2-0001".into(),
        expected_stage: Stage::S2,
        source: Source::Zoo,
        split: Split::Dev,
        note: "A valid transaction, sent after its blockhash expired".into(),
        setup: Setup {
            accounts,
            programs: vec![],
            clock_slot: 0,
            blockhash: Bytes32([9; 32]),
            processed_signatures: vec![],
        },
        tx: Blob(vec![1, 2, 3, 4]),
        expected: Expected {
            result: Outcome::Error,
            error: Some("BlockhashNotFound".into()),
            fee_withdrawn: 0,
            post_state_hash,
            compute_units: None,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account(lamports: u64, owner: u8, executable: bool, data: &[u8]) -> AccountState {
        AccountState {
            lamports,
            owner: Bytes32([owner; 32]),
            executable,
            data: Blob(data.to_vec()),
        }
    }

    // --- the case schema -----------------------------------------------------------------

    #[test]
    fn a_case_round_trips_through_json_unchanged() {
        let mut case = example_case();
        case.setup.processed_signatures = vec![Signature64([3; 64])];
        case.expected.compute_units = Some(150);

        let line = case.to_line();
        let back = Case::parse_line(&line).expect("the line we wrote parses");

        assert_eq!(back, case);
        assert_eq!(back.to_line(), line, "writing it again gives the same line");
        assert!(!line.contains('\n'), "one case is one line");
    }

    #[test]
    fn a_line_with_an_unknown_field_is_rejected() {
        let mut value: serde_json::Value = serde_json::from_str(&example_case().to_line()).unwrap();
        value["surprise"] = serde_json::json!(1);
        let error = Case::parse_line(&value.to_string()).unwrap_err();
        assert!(
            error.contains("surprise"),
            "the message names the field: {error}"
        );

        let mut value: serde_json::Value = serde_json::from_str(&example_case().to_line()).unwrap();
        value["setup"]["accounts"][0]["rent_epoch"] = serde_json::json!(0);
        let error = Case::parse_line(&value.to_string()).unwrap_err();
        assert!(error.contains("rent_epoch"), "nested fields too: {error}");
    }

    #[test]
    fn a_malformed_line_is_rejected_with_the_reason() {
        let good: serde_json::Value = serde_json::from_str(&example_case().to_line()).unwrap();

        let mut bad_stage = good.clone();
        bad_stage["expected_stage"] = serde_json::json!("S9");
        assert!(Case::parse_line(&bad_stage.to_string())
            .unwrap_err()
            .contains("S9"));

        let mut bad_base64 = good.clone();
        bad_base64["tx"] = serde_json::json!("not base64!");
        assert!(Case::parse_line(&bad_base64.to_string())
            .unwrap_err()
            .contains("not base64"));

        let mut short_address = good.clone();
        short_address["setup"]["blockhash"] = serde_json::json!("abc");
        assert!(Case::parse_line(&short_address.to_string())
            .unwrap_err()
            .contains("expected 32 bytes"));

        let mut missing = good.clone();
        missing.as_object_mut().unwrap().remove("expected");
        assert!(Case::parse_line(&missing.to_string())
            .unwrap_err()
            .contains("expected"));

        assert!(Case::parse_line("{not json").is_err());
    }

    #[test]
    fn optional_fields_are_left_out_when_empty_and_still_load() {
        let mut case = example_case();
        case.note = String::new();
        let line = case.to_line();
        assert!(!line.contains("note"));
        assert!(!line.contains("processed_signatures"));
        assert_eq!(Case::parse_line(&line).unwrap(), case);

        let mut value: serde_json::Value = serde_json::from_str(&line).unwrap();
        value["setup"]["processed_signatures"] = serde_json::json!(["abc"]);
        assert!(Case::parse_line(&value.to_string())
            .unwrap_err()
            .contains("expected 64 bytes"));
    }

    #[test]
    fn an_engine_is_given_the_setup_and_the_transaction_and_nothing_else() {
        // Two cases that differ in everything an engine must not see: the id, the label, the
        // note, and what the reference did. Their inputs are the same.
        let first = example_case();
        let mut second = first.clone();
        second.id = "another".into();
        second.expected_stage = Stage::S8;
        second.note = "a different story".into();
        second.expected.result = Outcome::Ok;
        second.expected.error = None;
        second.expected.post_state_hash = "0".repeat(64);

        assert_ne!(first, second);
        assert_eq!(first.input(), second.input());
    }

    #[test]
    fn stages_serialize_as_their_labels_and_sort_in_pipeline_order() {
        let labels: Vec<String> = Stage::ALL
            .iter()
            .map(|s| serde_json::to_string(s).unwrap())
            .collect();
        assert_eq!(
            labels.join(" "),
            r#""S1" "S1b" "S2" "S3" "S4" "S5" "S5b" "S6" "S7" "S8""#
        );
        assert!(Stage::ALL.windows(2).all(|w| w[0] < w[1]));
        let executing: Vec<Stage> = Stage::ALL.into_iter().filter(|s| s.executes()).collect();
        assert_eq!(executing, [Stage::S6, Stage::S7, Stage::S8]);
    }

    #[test]
    fn not_implemented_is_its_own_result() {
        assert_eq!(
            serde_json::to_string(&Outcome::NotImplemented).unwrap(),
            r#""not_implemented""#
        );
        assert_ne!(Outcome::NotImplemented, Outcome::Error);
    }

    // --- the state hash ------------------------------------------------------------------

    #[test]
    fn the_state_hash_does_not_depend_on_the_order_given() {
        let a = (Bytes32([1; 32]), account(10, 0, false, b"a"));
        let b = (Bytes32([2; 32]), account(20, 0, false, b"b"));
        let c = (Bytes32([3; 32]), account(30, 5, true, b""));

        let forward = state_hash([&a, &b, &c].map(|(k, v)| (*k, Some(v))));
        let backward = state_hash([&c, &b, &a].map(|(k, v)| (*k, Some(v))));
        let shuffled = state_hash([&b, &c, &a].map(|(k, v)| (*k, Some(v))));

        assert_eq!(forward, backward);
        assert_eq!(forward, shuffled);
        assert_eq!(forward.len(), 64);
    }

    #[test]
    fn the_state_hash_changes_when_any_single_thing_changes() {
        let address = Bytes32([1; 32]);
        let other = Bytes32([2; 32]);
        let base = account(1_000, 3, false, b"hello");
        let hash = |addr: Address, state: &AccountState| state_hash([(addr, Some(state))]);

        let variants = [
            ("base", hash(address, &base)),
            (
                "lamports",
                hash(address, &account(1_001, 3, false, b"hello")),
            ),
            ("owner", hash(address, &account(1_000, 4, false, b"hello"))),
            (
                "executable",
                hash(address, &account(1_000, 3, true, b"hello")),
            ),
            (
                "one data byte",
                hash(address, &account(1_000, 3, false, b"hellp")),
            ),
            (
                "data length",
                hash(address, &account(1_000, 3, false, b"hello\0")),
            ),
            ("address", hash(other, &base)),
            (
                "one more account",
                state_hash([(address, Some(&base)), (other, None)]),
            ),
        ];

        let distinct: BTreeSet<&String> = variants.iter().map(|(_, h)| h).collect();
        assert_eq!(
            distinct.len(),
            variants.len(),
            "two variants hashed the same: {variants:#?}"
        );
    }

    #[test]
    fn a_missing_account_and_a_zero_lamport_account_hash_the_same() {
        let address = Bytes32([1; 32]);
        let empty = account(0, 9, true, b"leftover");
        assert_eq!(
            state_hash([(address, None)]),
            state_hash([(address, Some(&empty))])
        );
    }

    #[test]
    fn data_cannot_be_shifted_between_two_accounts_unnoticed() {
        // Without the length prefix, "ab" + "c" and "a" + "bc" would feed the same bytes.
        let (x, y) = (Bytes32([1; 32]), Bytes32([2; 32]));
        let left = state_hash([
            (x, Some(&account(1, 0, false, b"ab"))),
            (y, Some(&account(1, 0, false, b"c"))),
        ]);
        let right = state_hash([
            (x, Some(&account(1, 0, false, b"a"))),
            (y, Some(&account(1, 0, false, b"bc"))),
        ]);
        assert_ne!(left, right);
    }

    #[test]
    #[should_panic(expected = "given twice")]
    fn the_same_address_twice_is_a_bug_not_a_choice() {
        let address = Bytes32([1; 32]);
        let state = account(1, 0, false, b"");
        state_hash([(address, Some(&state)), (address, None)]);
    }

    // --- deriving the record -------------------------------------------------------------

    fn run(result: Outcome, stage: Option<Stage>) -> EngineRun {
        EngineRun {
            result,
            error: None,
            stage,
            fee_reported: 5_000,
            compute_units: 150,
            logs: vec![],
            return_data: None,
            accounts_after: BTreeMap::new(),
        }
    }

    #[test]
    fn on_an_error_the_fee_is_what_the_payer_lost_not_what_the_engine_says() {
        let payer = Bytes32([7; 32]);
        let before = BTreeMap::from([(payer, account(100_000, 0, false, b""))]);
        let scope = BTreeSet::from([payer]);

        // The engine says 5 000, but the payer's balance did not move: nothing was withdrawn.
        let mut unchanged = run(Outcome::Error, Some(Stage::S5b));
        unchanged.accounts_after = before.clone();
        let record = Observation::from_run(&unchanged, &scope, Some(payer), &before);
        assert_eq!(record.fee_withdrawn, 0);

        // The payer lost 5 000: that is the fee.
        let mut charged = run(Outcome::Error, Some(Stage::S6));
        charged.accounts_after = BTreeMap::from([(payer, account(95_000, 0, false, b""))]);
        let record = Observation::from_run(&charged, &scope, Some(payer), &before);
        assert_eq!(record.fee_withdrawn, 5_000);
    }

    #[test]
    fn on_a_success_the_reported_fee_is_used() {
        let payer = Bytes32([7; 32]);
        let before = BTreeMap::from([(payer, account(100_000, 0, false, b""))]);
        // The payer also sent 20 000 away, so its balance alone can't give the fee.
        let mut ok = run(Outcome::Ok, Some(Stage::S8));
        ok.accounts_after = BTreeMap::from([(payer, account(75_000, 0, false, b""))]);
        let record = Observation::from_run(&ok, &BTreeSet::from([payer]), Some(payer), &before);
        assert_eq!(record.fee_withdrawn, 5_000);
    }

    #[test]
    fn compute_units_are_recorded_only_from_s6_onward() {
        let none = BTreeMap::new();
        let scope = BTreeSet::new();
        for stage in Stage::ALL {
            let record =
                Observation::from_run(&run(Outcome::Error, Some(stage)), &scope, None, &none);
            let expected = stage.executes().then_some(150);
            assert_eq!(record.compute_units, expected, "at {stage}");
        }
        let unrun = Observation::from_run(&run(Outcome::NotImplemented, None), &scope, None, &none);
        assert_eq!(unrun.compute_units, None);
        assert_eq!(unrun.fee_withdrawn, 0);
    }

    #[test]
    fn only_accounts_in_scope_enter_the_state_hash() {
        let (mine, noise) = (Bytes32([1; 32]), Bytes32([200; 32]));
        let scope = BTreeSet::from([mine]);
        let none = BTreeMap::new();

        let mut quiet = run(Outcome::Ok, Some(Stage::S8));
        quiet.accounts_after = BTreeMap::from([(mine, account(5, 0, false, b""))]);
        // The same run, but the engine also holds an account the case never mentions, the way
        // the reference holds its preloaded programs.
        let mut noisy = quiet.clone();
        noisy
            .accounts_after
            .insert(noise, account(999, 1, true, b"elf"));

        assert_eq!(
            Observation::from_run(&quiet, &scope, None, &none).post_state,
            Observation::from_run(&noisy, &scope, None, &none).post_state
        );
    }
}
