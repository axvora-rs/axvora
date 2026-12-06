# ADR 0014: Durable key-reference store

- **Status:** Accepted
- **Date:** 2026-12-06

## Context

The KMS deletion contract must prevent key removal while ciphertext still
depends on the key. An in-memory reference set cannot protect against process
restart, concurrent workers, or cancellation after a remote delete may have
succeeded.

## Decision

Provide an optional SQLx-backed adapter over AXVORA's native SQLite and
PostgreSQL pools. Store globally unique ciphertext reference identifiers and a
per-key state row (`active`, `pending`, or `deleted`). Reference mutations and
deletion acquisition lock the same per-key state in a transaction. Reassigning
a reference locks both keys in stable identifier order.

Reference registration, removal, and reassignment use the caller's existing
data transaction so ciphertext and its key dependency commit or roll back
together. `DatabaseHandle::begin_transaction` attaches an opaque handle identity;
the adapter rejects transactions from another database even when it uses the
same SQL driver.

Acquiring deletion checks references and persists `pending` atomically. Dropping
the lease leaves that state untouched. A confirmed provider failure may release
the state to `active`; confirmed deletion records a terminal `deleted` state.
Only explicit reconciliation after an authoritative confirmation that the key
still exists may clear `pending`. Database errors are mapped to a typed store
failure without exposing SQL or connection details.

## Consequences

- SQLite and PostgreSQL are opt-in through separate crypto facade features;
  the adapter reuses the configured native pool.
- SQLite file tests verify persistence, idempotent schema creation, concurrent
  reference/deletion serialization, reassignment, incompatible schema
  rejection, cross-pool transaction rejection, and fence recovery after pool
  recreation.
- PostgreSQL compiles through its feature but requires a real server test before
  claiming provider verification.
- The schema is additive and idempotent. No existing table is dropped, and the
  adapter does not migrate ciphertext or KMS keys.
- A schema version marker is checked, and incompatible existing table shapes
  are rejected before migration succeeds.
- Applications must register a reference in the same transaction that commits
  ciphertext depending on the key and remove it in the transaction that retires
  that ciphertext.

## Verification

`cargo test -p axvora-crypto --features key-reference-sqlite` passes against
temporary SQLite database files. `cargo check -p axvora-crypto --features
key-reference-postgres` passes; live PostgreSQL behavior remains unverified.
