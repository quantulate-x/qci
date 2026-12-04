# Quantulate-X QCI

Rust implementation of the Quantulate-X Circuit Intermediate Representation.

QCI is Quantulate-X's canonical language-neutral representation for quantum circuits. It defines circuit structure and execution semantics independently of frontend languages and simulation backends.

## Initial implementation scope

- Versioned circuit and operation types for schema 1.0.
- Gate set: I, X, Y, Z, H, S, Sdg, T, Tdg, Rx, Ry, Rz, Cz, and Swap.
- Ordered targets and positive or negative controls serialized with the `required_value` field.
- Validation of indices, arity, parameter counts and finiteness, duplicate operands, and duplicate operation IDs.
- Optional Pretty-JSON serialization and validated round-trip parsing (`json` feature).
- Exact state-vector reference runner for unitary gates and barriers.
- Seeded single-trajectory execution with Z-basis measurement, classical-bit overwrite, and reset.
- Backend capability declarations and preflight validation for gate sets, arity, controls, measurement, reset, and required features.
- Conservative Clifford classification for fixed gates, parameterized quarter-turn rotations, and controlled Pauli operations.

The trajectory runner uses a SplitMix64 stream seeded by a caller-supplied `u64`. Replays are deterministic for the same implementation version and seed; cross-version and cross-backend bit-for-bit compatibility is not promised. Dynamic if operations, symbolic parameters, and Cap'n Proto interchange are not implemented yet. The optional rkyv archive profile v1 is implemented for compatible Rust process boundaries.

## Serialization status

The optional `json` feature provides Serde/JSON support for readable fixtures, debugging, and validated round-trip tests; it is disabled by default. The optional `archive` feature provides the pinned rkyv 0.8.18 archive profile v1, validated zero-copy views, and owned round-trip decoding. Archive encoding serializes the borrowed circuit directly and does not clone the QCI object graph; it is also disabled by default. The core QCI types and validation do not depend on Serde, and the QSim dependency therefore does not need to compile or invoke JSON support. Components within one process pass `Circuit` and `Operation` values/references directly; the simulation path does not JSON-encode or decode circuits. Serde derives do not serialize anything unless a serializer is explicitly invoked. The platform architecture selects rkyv for Rust process-boundary exchange and Cap'n Proto for cross-language interchange; those formats are architectural targets and are not implemented by this crate yet. JSON is not intended to remain the high-throughput internal transport.

## Conventions

- Qubit 0 is the least-significant state-vector bit.
- targets[0] is the least-significant bit in the gate-local basis.
- Operations execute in array order.
- Rotation parameters use the explicit angle.f64.rad type and finite binary64 radians.
- Controlled-X is X with a positive control.

## Development

Run `cargo test`, `cargo test --all-features`, `cargo fmt --check`, and `cargo clippy --all-targets --all-features -- -D warnings`. Enable JSON explicitly with `--features json` when using `to_json` or `from_json`; enable `archive` when using `to_archive`, `archive_view`, or `from_archive`.

See the QCI specification in the Quantulate-X docs repository for the normative contract.
