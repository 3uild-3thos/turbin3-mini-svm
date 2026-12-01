//! What a case is about: the addresses that enter its state hash, and its fee payer.
//!
//! The reference holds dozens of accounts a case never mentions (its built-in programs, its
//! sysvars, a random airdrop account). Comparing those would make two reference runs
//! disagree. So a case's scope is its setup accounts plus the account keys its transaction
//! marks writable, and nothing else.
//!
//! Read-only keys stay out on purpose. A transaction can't change an account it only reads,
//! and the read-only keys are mostly programs: the System program is an account inside the
//! reference, with contents a student's engine has no reason to copy.
//!
//! One more rule is applied when the reference sets a case up, because only the reference
//! can know it: an account the reference already holds, that the case never declared, stays
//! out even if the transaction lists it as writable. See `reference::prepare`.

use std::collections::BTreeSet;

use solana_transaction::Transaction;
use svm_lab_record::{Address, Bytes32, Case};

/// A record-side address from a Solana one.
pub fn to_record(address: &solana_address::Address) -> Address {
    Bytes32(address.to_bytes())
}

/// A Solana address from a record-side one.
pub fn to_solana(address: &Address) -> solana_address::Address {
    solana_address::Address::new_from_array(address.0)
}

/// Decodes a serialized legacy transaction. The bytes must be exactly one transaction: bytes
/// left over, or an encoding that does not write back the same, are rejected.
pub fn decode_tx(bytes: &[u8]) -> Result<Transaction, String> {
    let tx: Transaction =
        bincode::deserialize(bytes).map_err(|e| format!("not a legacy transaction: {e}"))?;
    let again = bincode::serialize(&tx).map_err(|e| e.to_string())?;
    if again != bytes {
        return Err("the transaction bytes do not write back the same".into());
    }
    Ok(tx)
}

/// Is the account key at `index` in a writable position? A legacy message orders its keys:
/// writable signers, read-only signers, writable non-signers, read-only non-signers, and the
/// header gives the size of each group. Only the position is used, so this also answers for a
/// message the reference will go on to reject.
fn writable_by_position(tx: &Transaction, index: usize) -> bool {
    let header = &tx.message.header;
    let signers = usize::from(header.num_required_signatures);
    let readonly_signers = usize::from(header.num_readonly_signed_accounts);
    let readonly_others = usize::from(header.num_readonly_unsigned_accounts);
    let keys = tx.message.account_keys.len();
    if index < signers {
        index < signers.saturating_sub(readonly_signers)
    } else {
        index < keys.saturating_sub(readonly_others)
    }
}

/// The account keys a transaction marks writable.
pub fn writable_keys(tx: &Transaction) -> Vec<Address> {
    tx.message
        .account_keys
        .iter()
        .enumerate()
        .filter(|(index, _)| writable_by_position(tx, *index))
        .map(|(_, key)| to_record(key))
        .collect()
}

/// The scope of one case.
#[derive(Debug, Clone)]
pub struct Scope {
    /// Every address that enters the state hash: the setup accounts and the writable keys.
    pub addresses: BTreeSet<Address>,
    /// The fee payer: the transaction's first account key, if it has one.
    pub payer: Option<Address>,
    /// The case's transaction, decoded.
    pub tx: Transaction,
}

impl Scope {
    pub fn of(case: &Case) -> Result<Scope, String> {
        let tx = decode_tx(&case.tx.0)?;
        let keys: Vec<Address> = tx.message.account_keys.iter().map(to_record).collect();
        let mut addresses: BTreeSet<Address> =
            case.setup.accounts.iter().map(|a| a.address).collect();
        addresses.extend(writable_keys(&tx));
        Ok(Scope {
            addresses,
            payer: keys.first().copied(),
            tx,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_that_are_not_a_transaction_are_rejected() {
        assert!(decode_tx(&[1, 2, 3, 4]).is_err());
    }

    #[test]
    fn bytes_left_over_after_a_transaction_are_rejected() {
        let mut bytes = bincode::serialize(&Transaction::default()).unwrap();
        assert!(decode_tx(&bytes).is_ok());
        bytes.push(0);
        assert!(decode_tx(&bytes).is_err());
    }

    #[test]
    fn addresses_convert_both_ways() {
        let address = Bytes32([42; 32]);
        assert_eq!(to_record(&to_solana(&address)), address);
    }
}
