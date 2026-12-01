//! What the harness assumes about the pinned reference, as tests.
//!
//! Each of these was first read off the LiteSVM 0.18.2 source. A design that rests on a
//! reading is a guess, so each one runs here. If LiteSVM is ever re-pinned, these say what
//! moved.

use {
    litesvm::LiteSVM,
    solana_account::Account,
    solana_address::Address,
    solana_instruction::Instruction,
    solana_keypair::Keypair,
    solana_message::Message,
    solana_signer::Signer,
    solana_system_interface::{instruction::transfer, program::ID as SYSTEM_PROGRAM},
    solana_transaction::Transaction,
    solana_transaction_error::TransactionError,
    svm_lab_harness::reference::{
        fresh_reference, new_reference, HISTORY_CAPACITY, LITESVM_VERSION,
    },
};

const FEE: u64 = 5_000;
const START: u64 = 1_000_000_000;

/// A keypair from a fixed seed: the same address on every run.
fn keypair(seed: u8) -> Keypair {
    Keypair::new_from_array([seed; 32])
}

/// Funds an address directly. No airdrop: the airdrop account is random per instance.
fn fund(svm: &mut LiteSVM, address: Address, lamports: u64) {
    let account = Account {
        lamports,
        data: vec![],
        owner: SYSTEM_PROGRAM,
        executable: false,
        rent_epoch: 0,
    };
    svm.set_account(address, account).unwrap();
}

fn transfer_tx(svm: &LiteSVM, payer: &Keypair, to: Address, lamports: u64) -> Transaction {
    let instruction = transfer(&payer.pubkey(), &to, lamports);
    let message = Message::new(&[instruction], Some(&payer.pubkey()));
    Transaction::new(&[payer], message, svm.latest_blockhash())
}

#[test]
fn the_lockfile_pins_the_reference_version() {
    let lockfile = include_str!("../../../Cargo.lock");
    let pinned = format!("name = \"litesvm\"\nversion = \"{LITESVM_VERSION}\"");
    assert!(
        lockfile.contains(&pinned),
        "Cargo.lock does not hold litesvm {LITESVM_VERSION}"
    );
}

#[test]
fn two_fresh_references_start_from_the_same_blockhash() {
    let (a, b) = (new_reference(), new_reference());
    assert_eq!(a.latest_blockhash(), b.latest_blockhash());
    assert!(a.get_sigverify(), "new() turns the signature check on");
}

#[test]
fn expiring_the_blockhash_is_deterministic() {
    // The corpus names a blockhash; the harness reaches it by expiring a fresh instance a
    // known number of times. That only works if the chain of hashes is the same every time.
    let (mut a, mut b) = (new_reference(), new_reference());
    let genesis = a.latest_blockhash();
    a.expire_blockhash();
    b.expire_blockhash();
    assert_ne!(a.latest_blockhash(), genesis);
    assert_eq!(a.latest_blockhash(), b.latest_blockhash());
}

#[test]
fn a_replayed_transaction_is_rejected_with_the_pinned_history() {
    let mut svm = new_reference();
    let payer = keypair(1);
    fund(&mut svm, payer.pubkey(), START);
    let tx = transfer_tx(&svm, &payer, keypair(2).pubkey(), START / 2);

    svm.send_transaction(tx.clone())
        .expect("the first send succeeds");
    let second = svm
        .send_transaction(tx)
        .expect_err("the second send is a replay");

    assert_eq!(second.err, TransactionError::AlreadyProcessed);
}

#[test]
fn a_small_history_capacity_silently_switches_the_replay_check_off() {
    // The trap HISTORY_CAPACITY avoids. 16 is below what a fresh instance holds, so the
    // history shrinks to nothing and the same transaction goes through twice.
    const { assert!(HISTORY_CAPACITY > 16) };
    let mut svm = LiteSVM::new().with_transaction_history(16);
    let payer = keypair(1);
    fund(&mut svm, payer.pubkey(), START);
    let tx = transfer_tx(&svm, &payer, keypair(2).pubkey(), 1_000_000);

    svm.send_transaction(tx.clone())
        .expect("the first send succeeds");
    svm.send_transaction(tx)
        .expect("with a capacity of 16 the replay is not caught");
}

#[test]
fn a_failure_before_execution_reports_a_fee_it_never_withdrew() {
    // S5b: the fee payer is fine, but the invoked address is not a program. The metadata
    // carries the calculated fee, and the payer's balance does not move. So the harness
    // measures the balance and never reads `meta.fee` for a failed transaction.
    let mut svm = new_reference();
    let payer = keypair(1);
    fund(&mut svm, payer.pubkey(), START);
    let not_a_program = keypair(3).pubkey();
    let instruction = Instruction::new_with_bytes(not_a_program, &[], vec![]);
    let message = Message::new(&[instruction], Some(&payer.pubkey()));
    let tx = Transaction::new(&[&payer], message, svm.latest_blockhash());

    let failed = svm.send_transaction(tx).expect_err("not a program");

    assert_eq!(failed.err, TransactionError::InvalidProgramForExecution);
    assert_eq!(
        failed.meta.fee, FEE,
        "the metadata reports the calculated fee"
    );
    assert_eq!(
        svm.get_balance(&payer.pubkey()),
        Some(START),
        "but nothing was withdrawn"
    );
    assert_eq!(failed.meta.compute_units_consumed, 0);
}

#[test]
fn a_failure_during_execution_pays_the_fee_and_changes_nothing_else() {
    // S6: a transfer of more than the payer holds. The fee is withdrawn, the transfer is not.
    let mut svm = new_reference();
    let payer = keypair(1);
    let recipient = keypair(2).pubkey();
    fund(&mut svm, payer.pubkey(), START);
    let tx = transfer_tx(&svm, &payer, recipient, START * 2);

    let failed = svm.send_transaction(tx).expect_err("not enough lamports");

    assert!(matches!(
        failed.err,
        TransactionError::InstructionError(0, _)
    ));
    assert_eq!(svm.get_balance(&payer.pubkey()), Some(START - FEE));
    assert_eq!(svm.get_balance(&recipient), None);
    assert!(failed.meta.compute_units_consumed > 0);
}

#[test]
fn nothing_leaks_from_one_reference_copy_to_the_next() {
    // Each case runs on a copy of one pristine instance. This makes a mess on one copy (a
    // funded account, a spent fee, a remembered signature) and looks for it on the next.
    let payer = keypair(1);
    let recipient = keypair(2).pubkey();

    let mut first = new_reference();
    fund(&mut first, payer.pubkey(), START);
    let tx = transfer_tx(&first, &payer, recipient, START * 2);
    let signature = tx.signatures[0];
    first
        .send_transaction(tx.clone())
        .expect_err("it fails, and is remembered");
    first.expire_blockhash();
    assert!(first.get_transaction(&signature).is_some());

    let mut second = new_reference();
    assert_eq!(
        second.get_balance(&payer.pubkey()),
        None,
        "the account leaked"
    );
    assert!(
        second.get_transaction(&signature).is_none(),
        "the history leaked"
    );
    assert_eq!(
        second.latest_blockhash(),
        fresh_reference().latest_blockhash(),
        "the blockhash leaked"
    );

    // And the copy behaves as a freshly built instance does.
    let mut fresh = fresh_reference();
    for svm in [&mut second, &mut fresh] {
        fund(svm, payer.pubkey(), START);
    }
    let on_copy = second
        .send_transaction(tx.clone())
        .expect_err("fails on the copy");
    let on_fresh = fresh
        .send_transaction(tx)
        .expect_err("fails on a fresh build");
    assert_eq!(on_copy, on_fresh);
}

#[test]
fn a_bare_copy_of_a_reference_has_its_replay_check_switched_off() {
    // The trap `new_reference` avoids by setting the capacity on every copy. A copy of an
    // instance that has processed nothing lets the same transaction through twice.
    let mut copy = fresh_reference().clone();
    let payer = keypair(1);
    fund(&mut copy, payer.pubkey(), START);
    let tx = transfer_tx(&copy, &payer, keypair(2).pubkey(), 1_000_000);

    copy.send_transaction(tx.clone())
        .expect("the first send succeeds");
    copy.send_transaction(tx)
        .expect("on a bare copy the replay is not caught");
}
