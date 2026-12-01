# Engine spec

One section per stage, written **before** the code for that stage, by you, from what you learned
about the reference: the corpus notes, the reference's errors, and your own experiments.
If your agent drafts it, read every line before you approve it, and the code follows the spec.

Each section has three parts:

- **Checks, in order.** Number them. Each one is a sentence a test could check.
- **The error each check gives**, written the way the harness prints it.
- **Out of scope**, and why. A case you leave disagreeing for a scope reason goes in
  `DIVERGENCE.md` too.

Example of the shape, not of the answer:

## S2 Freshness

Checks, in order:

1. The message's recent blockhash is the current blockhash in the setup. Otherwise
   `BlockhashNotFound`.

Out of scope: durable nonces.

---

## S1 Sanitize

## S1b Signatures

## S2 Freshness

## S3 Budget parse

## S4 Replay

## S5 Load and fee payer

## S5b Program checks
