# Quantulate-X QCI

QCI is the canonical, language-neutral quantum circuit intermediate representation for Quantulate-X. It defines circuit structure and operation semantics without implementing execution, simulation backends, backend capability negotiation, or general-purpose serialization adapters.

## Responsibilities

- Versioned circuit and operation types for schema 1.0.
- Gate set: I, X, Y, Z, H, S, Sdg, T, Tdg, Rx, Ry, Rz, Cz, and Swap.
- Ordered targets, positive and negative controls, typed parameters, and operation identifiers.
- Structural validation of IR version, indices, arity, parameter counts and finiteness, duplicate operands, and duplicate operation IDs.
- Conservative Clifford classification for fixed gates, parameterized quarter-turn rotations, and controlled Pauli operations.

QCI does not execute circuits. State-vector reference execution, seeded trajectory execution, backend capability declarations, and backend preflight belong to QSim or to the relevant execution backend.

## Data representation

The Rust API is the in-process representation. Components in the same process pass typed `Circuit` and `Operation` values, references, and owned buffers directly; they do not serialize the IR just to call another component.

The optional `archive` feature implements the pinned rkyv 0.8.18 archive profile v1 for compatible Rust process-boundary exchange. It provides validated zero-copy views and owned decoding. This feature is disabled by default. The initial QCI 1.0 Cap'n Proto schema is in `schemas/qci.capnp` and is compiled in CI. Generated Rust/BEAM bindings and cross-language conformance fixtures remain pending.

JSON serialization and compatibility are intentionally not provided.

## Conventions

- Qubit 0 is the least-significant state-vector bit.
- targets[0] is the least-significant bit in the gate-local basis.
- Operations execute in array order.
- Rotation parameters use the explicit angle.f64.rad type and finite binary64 radians.
- Controlled-X is X with a positive control.

## Development

Run `cargo test`, `cargo test --all-features`, `cargo fmt --check`, and `cargo clippy --all-targets --all-features -- -D warnings`. Enable `archive` when using `to_archive`, `archive_view`, or `from_archive`.

See the QCI specification in the Quantulate-X docs repository for the normative contract.
