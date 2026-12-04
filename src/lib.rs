use num_complex::Complex64;
#[cfg(feature = "json")]
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use thiserror::Error;

pub const IR_VERSION: &str = "1.0";

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "archive", derive(rkyv::Archive, rkyv::Serialize, rkyv::Deserialize))]
#[cfg_attr(feature = "json", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "json", serde(deny_unknown_fields))]
pub struct Circuit {
    pub ir_version: String,
    pub num_qubits: u32,
    #[cfg_attr(feature = "json", serde(default))]
    pub num_clbits: u32,
    #[cfg_attr(feature = "json", serde(default, skip_serializing_if = "Vec::is_empty"))]
    pub required_features: Vec<String>,
    #[cfg_attr(feature = "json", serde(default, skip_serializing_if = "Vec::is_empty"))]
    pub optional_features: Vec<String>,
    pub operations: Vec<Operation>,
}

impl Circuit {
    pub fn new(num_qubits: u32) -> Self {
        Self { ir_version: IR_VERSION.into(), num_qubits, num_clbits: 0,
            required_features: vec![], optional_features: vec![], operations: vec![] }
    }

    pub fn validate(&self) -> Result<(), ValidationError> {
        self.validate_with_features(&["dynamic.measurement", "dynamic.reset"])
    }

    fn validate_with_features(&self, supported_features: &[&str]) -> Result<(), ValidationError> {
        if self.ir_version != IR_VERSION {
            return Err(ValidationError::InvalidVersion(self.ir_version.clone()));
        }
        for feature in &self.required_features {
            if !supported_features.contains(&feature.as_str()) {
                return Err(ValidationError::UnsupportedFeature(feature.clone()));
            }
        }
        let mut ids = HashSet::new();
        for (index, op) in self.operations.iter().enumerate() {
            if let Some(id) = op.op_id() {
                if !ids.insert(id) { return Err(ValidationError::DuplicateOperationId(id.into())); }
            }
            match op {
                Operation::Gate(g) => g.validate(self.num_qubits, index)?,
                Operation::Barrier { qubits, .. } => {
                    let mut seen = HashSet::new();
                    for &q in qubits {
                        check_qubit(q, self.num_qubits, index)?;
                        if !seen.insert(q) { return Err(ValidationError::DuplicateOperand { operation: index, qubit: q }); }
                    }
                }
                Operation::Measure { qubit, target, .. } => {
                    check_qubit(*qubit, self.num_qubits, index)?;
                    if *target >= self.num_clbits {
                        return Err(ValidationError::ClassicalBitOutOfRange { operation: index, bit: *target, count: self.num_clbits });
                    }
                }
                Operation::Reset { qubit, .. } => check_qubit(*qubit, self.num_qubits, index)?,
            }
        }
        Ok(())
    }

    /// Validates the circuit against a backend's declared capabilities.
    /// This is a preflight check; it does not allocate state or begin execution.
    pub fn validate_for_backend(&self, capabilities: &BackendCapabilities) -> Result<(), ValidationError> {
        let supported_features: Vec<&str> = capabilities.supported_features.iter().map(String::as_str).collect();
        self.validate_with_features(&supported_features)?;
        for (operation, op) in self.operations.iter().enumerate() {
            match op {
                Operation::Gate(gate) => {
                    if !capabilities.supported_gates.contains(&gate.gate) {
                        return Err(ValidationError::BackendUnsupportedGate { operation, gate: gate.gate });
                    }
                    let arity = gate.gate.arity();
                    if arity > capabilities.max_gate_arity {
                        return Err(ValidationError::BackendGateArityExceeded {
                            operation, maximum: capabilities.max_gate_arity, actual: arity,
                        });
                    }
                    if !gate.controls.is_empty() && !capabilities.supports_controls {
                        return Err(ValidationError::BackendControlsUnsupported(operation));
                    }
                    if gate.controls.iter().any(|control| !control.value)
                        && !capabilities.supports_negative_controls {
                        return Err(ValidationError::BackendNegativeControlsUnsupported(operation));
                    }
                }
                Operation::Measure { .. } if !capabilities.supports_measurement => {
                    return Err(ValidationError::BackendMeasurementUnsupported(operation));
                }
                Operation::Reset { .. } if !capabilities.supports_reset => {
                    return Err(ValidationError::BackendResetUnsupported(operation));
                }
                _ => {}
            }
        }
        Ok(())
    }

    #[cfg(feature = "json")]
    pub fn to_json(&self) -> Result<String, serde_json::Error> { serde_json::to_string_pretty(self) }

    #[cfg(feature = "json")]
    pub fn from_json(input: &str) -> Result<Self, DecodeError> {
        let circuit: Self = serde_json::from_str(input)?;
        circuit.validate()?;
        Ok(circuit)
    }
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "archive", derive(rkyv::Archive, rkyv::Serialize, rkyv::Deserialize))]
#[cfg_attr(feature = "json", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "json", serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields))]
pub enum Operation {
    Gate(GateOperation),
    Measure { qubit: u32, target: u32, #[cfg_attr(feature = "json", serde(default, skip_serializing_if = "Option::is_none"))] op_id: Option<String> },
    Reset { qubit: u32, #[cfg_attr(feature = "json", serde(default, skip_serializing_if = "Option::is_none"))] op_id: Option<String> },
    Barrier { #[cfg_attr(feature = "json", serde(default))] qubits: Vec<u32>, #[cfg_attr(feature = "json", serde(default, skip_serializing_if = "Option::is_none"))] op_id: Option<String> },
}

impl Operation {
    pub fn op_id(&self) -> Option<&str> {
        match self {
            Self::Gate(g) => g.op_id.as_deref(),
            Self::Measure { op_id, .. } | Self::Reset { op_id, .. } | Self::Barrier { op_id, .. } => op_id.as_deref(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "archive", derive(rkyv::Archive, rkyv::Serialize, rkyv::Deserialize))]
#[cfg_attr(feature = "json", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "json", serde(deny_unknown_fields))]
pub struct GateOperation {
    pub gate: Gate,
    pub targets: Vec<u32>,
    #[cfg_attr(feature = "json", serde(default, skip_serializing_if = "Vec::is_empty"))]
    pub params: Vec<Parameter>,
    #[cfg_attr(feature = "json", serde(default, skip_serializing_if = "Vec::is_empty"))]
    pub controls: Vec<Control>,
    #[cfg_attr(feature = "json", serde(default, skip_serializing_if = "Option::is_none"))]
    pub op_id: Option<String>,
}

impl GateOperation {
    pub fn new(gate: Gate, targets: Vec<u32>) -> Self {
        Self { gate, targets, params: vec![], controls: vec![], op_id: None }
    }

    /// Conservatively classifies this operation as Clifford.
    ///
    /// Controlled Pauli operations with at most one control are Clifford.
    /// Controlled non-Pauli gates and multi-controlled operations are not
    /// classified as Clifford by this initial classifier.
    pub fn is_clifford(&self) -> bool {
        if self.controls.is_empty() {
            return match self.gate {
                Gate::Rx | Gate::Ry | Gate::Rz => {
                    let Some(parameter) = self.params.first() else { return false };
                    let quarter_turns = parameter.value / std::f64::consts::FRAC_PI_2;
                    (quarter_turns - quarter_turns.round()).abs()
                        <= 16.0 * f64::EPSILON * quarter_turns.abs().max(1.0)
                }
                gate => gate.is_clifford(),
            };
        }
        self.controls.len() == 1 && matches!(self.gate, Gate::I | Gate::X | Gate::Y | Gate::Z)
    }

    fn validate(&self, count: u32, operation: usize) -> Result<(), ValidationError> {
        if self.targets.len() != self.gate.arity() {
            return Err(ValidationError::InvalidGateArity { operation, gate: self.gate, expected: self.gate.arity(), actual: self.targets.len() });
        }
        if self.params.len() != self.gate.parameter_count() {
            return Err(ValidationError::InvalidParameterCount { operation, gate: self.gate, expected: self.gate.parameter_count(), actual: self.params.len() });
        }
        if self.params.iter().any(|p| !p.value.is_finite() || p.parameter_type != ParameterType::AngleF64Rad) {
            return Err(ValidationError::NonFiniteParameter { operation, gate: self.gate });
        }
        let mut seen = HashSet::new();
        for &q in &self.targets {
            check_qubit(q, count, operation)?;
            if !seen.insert(q) { return Err(ValidationError::DuplicateOperand { operation, qubit: q }); }
        }
        for control in &self.controls {
            check_qubit(control.qubit, count, operation)?;
            if !seen.insert(control.qubit) { return Err(ValidationError::DuplicateOperand { operation, qubit: control.qubit }); }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "archive", derive(rkyv::Archive, rkyv::Serialize, rkyv::Deserialize))]
#[cfg_attr(feature = "json", derive(Serialize, Deserialize))]
pub enum Gate {
    I, X, Y, Z, H, S,
    #[cfg_attr(feature = "json", serde(rename = "Sdg"))] Sdg,
    T,
    #[cfg_attr(feature = "json", serde(rename = "Tdg"))] Tdg,
    #[cfg_attr(feature = "json", serde(rename = "RX"))] Rx,
    #[cfg_attr(feature = "json", serde(rename = "RY"))] Ry,
    #[cfg_attr(feature = "json", serde(rename = "RZ"))] Rz,
    #[cfg_attr(feature = "json", serde(rename = "CZ"))] Cz,
    #[cfg_attr(feature = "json", serde(rename = "SWAP"))] Swap,
}

impl Gate {
    pub fn arity(self) -> usize { match self { Self::Cz | Self::Swap => 2, _ => 1 } }
    pub fn parameter_count(self) -> usize { match self { Self::Rx | Self::Ry | Self::Rz => 1, _ => 0 } }

    /// Returns whether the gate is Clifford for every valid parameter value.
    /// Parameterized rotations are handled by GateOperation::is_clifford.
    pub fn is_clifford(self) -> bool {
        matches!(self, Self::I | Self::X | Self::Y | Self::Z | Self::H |
            Self::S | Self::Sdg | Self::Cz | Self::Swap)
    }
}

/// Declares the semantic capabilities of a backend before circuit dispatch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackendCapabilities {
    pub supported_gates: Vec<Gate>,
    pub max_gate_arity: usize,
    pub supports_controls: bool,
    pub supports_negative_controls: bool,
    pub supports_measurement: bool,
    pub supports_reset: bool,
    pub supported_features: Vec<String>,
}

impl BackendCapabilities {
    /// A small exact state-vector profile matching the reference runner.
    pub fn statevector_reference() -> Self {
        Self {
            supported_gates: vec![
                Gate::I, Gate::X, Gate::Y, Gate::Z, Gate::H, Gate::S, Gate::Sdg,
                Gate::T, Gate::Tdg, Gate::Rx, Gate::Ry, Gate::Rz, Gate::Cz, Gate::Swap,
            ],
            max_gate_arity: 2,
            supports_controls: true,
            supports_negative_controls: true,
            supports_measurement: false,
            supports_reset: false,
            supported_features: vec![],
        }
    }

    /// A trajectory-capable profile matching the initial Rust runner.
    pub fn trajectory_reference() -> Self {
        Self {
            supports_measurement: true,
            supports_reset: true,
            supported_features: vec!["dynamic.measurement".into(), "dynamic.reset".into()],
            ..Self::statevector_reference()
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "archive", derive(rkyv::Archive, rkyv::Serialize, rkyv::Deserialize))]
#[cfg_attr(feature = "json", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "json", serde(deny_unknown_fields))]
pub struct Control { pub qubit: u32, #[cfg_attr(feature = "json", serde(rename = "required_value"))] pub value: bool }

#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(feature = "archive", derive(rkyv::Archive, rkyv::Serialize, rkyv::Deserialize))]
#[cfg_attr(feature = "json", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "json", serde(deny_unknown_fields))]
pub struct Parameter {
    #[cfg_attr(feature = "json", serde(rename = "type"))]
    pub parameter_type: ParameterType,
    pub value: f64,
}

impl Parameter {
    pub fn angle_radians(value: f64) -> Self {
        Self { parameter_type: ParameterType::AngleF64Rad, value }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "archive", derive(rkyv::Archive, rkyv::Serialize, rkyv::Deserialize))]
#[cfg_attr(feature = "json", derive(Serialize, Deserialize))]
pub enum ParameterType {
    #[cfg_attr(feature = "json", serde(rename = "angle.f64.rad"))]
    AngleF64Rad,
}

#[derive(Debug, Error, Clone, PartialEq)]
pub enum ValidationError {
    #[error("unsupported IR version: {0}")] InvalidVersion(String),
    #[error("unsupported required feature: {0}")] UnsupportedFeature(String),
    #[error("operation {operation}: qubit {qubit} outside 0..{count}")] QubitOutOfRange { operation: usize, qubit: u32, count: u32 },
    #[error("operation {operation}: classical bit {bit} outside 0..{count}")] ClassicalBitOutOfRange { operation: usize, bit: u32, count: u32 },
    #[error("operation {operation}: duplicate qubit operand {qubit}")] DuplicateOperand { operation: usize, qubit: u32 },
    #[error("operation {operation}: {gate:?} expects {expected} targets, got {actual}")] InvalidGateArity { operation: usize, gate: Gate, expected: usize, actual: usize },
    #[error("operation {operation}: {gate:?} expects {expected} parameters, got {actual}")] InvalidParameterCount { operation: usize, gate: Gate, expected: usize, actual: usize },
    #[error("operation {operation}: {gate:?} has a non-finite parameter")] NonFiniteParameter { operation: usize, gate: Gate },
    #[error("duplicate operation id: {0}")] DuplicateOperationId(String),
    #[error("backend does not support gate {gate:?} at operation {operation}")]
    BackendUnsupportedGate { operation: usize, gate: Gate },
    #[error("backend maximum gate arity is {maximum}, but operation {operation} requires {actual}")]
    BackendGateArityExceeded { operation: usize, maximum: usize, actual: usize },
    #[error("backend does not support controls at operation {0}")]
    BackendControlsUnsupported(usize),
    #[error("backend does not support negative controls at operation {0}")]
    BackendNegativeControlsUnsupported(usize),
    #[error("backend does not support measurement at operation {0}")]
    BackendMeasurementUnsupported(usize),
    #[error("backend does not support reset at operation {0}")]
    BackendResetUnsupported(usize),
}

#[cfg(feature = "json")]
#[derive(Debug, Error)]
pub enum DecodeError {
    #[error("invalid QCI JSON: {0}")] Json(#[from] serde_json::Error),
    #[error("invalid QCI circuit: {0}")] Validation(#[from] ValidationError),
}


/// QCI rkyv archive profile version 1.
///
/// The 16-byte header is followed by an aligned rkyv payload. This profile is
/// intended only for compatible Rust process boundaries, never in-process calls.
#[cfg(feature = "archive")]
pub const ARCHIVE_PROFILE_VERSION: u32 = 1;

#[cfg(feature = "archive")]
const ARCHIVE_MAGIC: [u8; 8] = *b"QCIARCH1";
#[cfg(feature = "archive")]
const ARCHIVE_PROFILE_TAG: [u8; 4] = *b"0001";
#[cfg(feature = "archive")]
const ARCHIVE_HEADER_LEN: usize = 16;

/// Errors raised while producing or reading a QCI archive.
#[cfg(feature = "archive")]
#[derive(Debug, Error)]
pub enum ArchiveError {
    #[error("failed to encode QCI archive: {0}")]
    Encode(String),
    #[error("invalid QCI archive: {0}")]
    InvalidArchive(String),
    #[error("unsupported QCI archive profile")]
    UnsupportedProfile,
    #[error("invalid circuit in QCI archive: {0}")]
    InvalidCircuit(#[from] ValidationError),
    #[error("failed to materialize QCI archive: {0}")]
    Decode(String),
}

/// A validated, zero-copy view into an archive.
///
/// The view borrows the backing byte buffer. It must not outlive that buffer.
/// Access validates rkyv's structural invariants; call `Circuit::from_archive`
/// when semantic QCI validation and an owned Circuit are required.
#[cfg(feature = "archive")]
pub struct CircuitArchiveView<'a> {
    archive: &'a rkyv::Archived<Circuit>,
}

#[cfg(feature = "archive")]
impl<'a> CircuitArchiveView<'a> {
    /// Returns the archived circuit without allocating or materializing it.
    pub fn circuit(&self) -> &rkyv::Archived<Circuit> {
        self.archive
    }

    /// Returns the archive profile version.
    pub fn profile_version(&self) -> u32 {
        ARCHIVE_PROFILE_VERSION
    }
}

#[cfg(feature = "archive")]
impl Circuit {
    /// Encodes a semantically valid circuit using the pinned QCI archive profile.
    ///
    /// The returned aligned buffer owns all bytes. The circuit is serialized
    /// directly without cloning the full QCI object graph.
    pub fn to_archive(&self) -> Result<rkyv::util::AlignedVec<16>, ArchiveError> {
        self.validate()?;
        let payload = rkyv::to_bytes::<rkyv::rancor::Error>(self)
            .map_err(|error| ArchiveError::Encode(format!("{error:?}")))?;

        let mut bytes = rkyv::util::AlignedVec::<16>::with_capacity(
            ARCHIVE_HEADER_LEN + payload.len(),
        );
        bytes.extend_from_slice(&ARCHIVE_MAGIC);
        bytes.extend_from_slice(&ARCHIVE_PROFILE_TAG);
        bytes.extend_from_slice(&[0_u8; 4]);
        bytes.extend_from_slice(payload.as_slice());
        Ok(bytes)
    }

    /// Validates the archive header and structure, then returns a borrowed view.
    ///
    /// The fixed 16-byte header preserves the payload's 16-byte alignment.
    /// This is the zero-copy API and does not allocate an owned Circuit.
    pub fn archive_view(bytes: &[u8]) -> Result<CircuitArchiveView<'_>, ArchiveError> {
        if bytes.len() < ARCHIVE_HEADER_LEN {
            return Err(ArchiveError::InvalidArchive("truncated archive header".into()));
        }
        if bytes[..8] != ARCHIVE_MAGIC {
            return Err(ArchiveError::InvalidArchive("bad archive magic".into()));
        }
        if bytes[8..12] != ARCHIVE_PROFILE_TAG {
            return Err(ArchiveError::UnsupportedProfile);
        }
        if bytes[12..ARCHIVE_HEADER_LEN] != [0_u8; 4] {
            return Err(ArchiveError::InvalidArchive("reserved header bytes must be zero".into()));
        }

        let archive = rkyv::access::<rkyv::Archived<Circuit>, rkyv::rancor::Error>(
            &bytes[ARCHIVE_HEADER_LEN..],
        )
        .map_err(|error| ArchiveError::InvalidArchive(format!("{error:?}")))?;
        Ok(CircuitArchiveView { archive })
    }

    /// Reads an archive, validates its structure and QCI semantics, and returns
    /// an owned Circuit. Use `archive_view` for zero-copy inspection.
    pub fn from_archive(bytes: &[u8]) -> Result<Self, ArchiveError> {
        let view = Self::archive_view(bytes)?;
        let circuit = rkyv::deserialize::<Circuit, rkyv::rancor::Error>(view.archive)
            .map_err(|error| ArchiveError::Decode(format!("{error:?}")))?;
        circuit.validate()?;
        Ok(circuit)
    }
}

fn check_qubit(q: u32, count: u32, operation: usize) -> Result<(), ValidationError> {
    if q >= count { Err(ValidationError::QubitOutOfRange { operation, qubit: q, count }) } else { Ok(()) }
}

#[derive(Debug, Error)]
pub enum ExecutionError {
    #[error("cannot allocate state vector for {0} qubits")] TooManyQubits(u32),
    #[error("state-vector allocation failed: {0}")] AllocationFailed(String),
    #[error("invalid circuit: {0}")] InvalidCircuit(#[from] ValidationError),
    #[error("operation {0}: measurement/reset is not supported by the IR-0 reference runner")] UnsupportedOperation(usize),
    #[error("invalid quantum state encountered during trajectory execution")]
    InvalidState,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MeasurementResult {
    pub operation_index: usize,
    pub qubit: u32,
    pub target: u32,
    pub value: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TrajectoryResult {
    pub state: Vec<Complex64>,
    pub classical_bits: Vec<bool>,
    pub measurements: Vec<MeasurementResult>,
}

struct SplitMix64 { state: u64 }

impl SplitMix64 {
    fn new(seed: u64) -> Self { Self { state: seed } }
    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E3779B97F4A7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
        z ^ (z >> 31)
    }
    fn next_f64(&mut self) -> f64 {
        ((self.next_u64() >> 11) as f64) * (1.0 / 9007199254740992.0)
    }
}

/// Executes a single deterministic trajectory. The seed initializes the
/// reference runner's SplitMix64 stream; the circuit itself stores no RNG state.
pub fn run_trajectory(circuit: &Circuit, seed: u64) -> Result<TrajectoryResult, ExecutionError> {
    circuit.validate_with_features(&["dynamic.measurement", "dynamic.reset"])
        .map_err(ExecutionError::InvalidCircuit)?;
    if circuit.num_qubits >= usize::BITS {
        return Err(ExecutionError::TooManyQubits(circuit.num_qubits));
    }
    let dimension = 1usize.checked_shl(circuit.num_qubits)
        .ok_or(ExecutionError::TooManyQubits(circuit.num_qubits))?;
    let mut state = Vec::new();
    state.try_reserve_exact(dimension)
        .map_err(|e| ExecutionError::AllocationFailed(e.to_string()))?;
    state.resize(dimension, Complex64::new(0.0, 0.0));
    state[0] = Complex64::new(1.0, 0.0);

    let mut classical_bits = Vec::new();
    classical_bits.try_reserve_exact(circuit.num_clbits as usize)
        .map_err(|e| ExecutionError::AllocationFailed(e.to_string()))?;
    classical_bits.resize(circuit.num_clbits as usize, false);

    let mut rng = SplitMix64::new(seed);
    let mut measurements = Vec::new();
    for (operation_index, operation) in circuit.operations.iter().enumerate() {
        match operation {
            Operation::Gate(gate) => apply_gate(&mut state, gate),
            Operation::Barrier { .. } => {}
            Operation::Measure { qubit, target, .. } => {
                let value = sample_and_collapse(&mut state, *qubit, &mut rng)?;
                classical_bits[*target as usize] = value;
                measurements.push(MeasurementResult {
                    operation_index, qubit: *qubit, target: *target, value,
                });
            }
            Operation::Reset { qubit, .. } => {
                if sample_and_collapse(&mut state, *qubit, &mut rng)? {
                    apply_gate(&mut state, &GateOperation::new(Gate::X, vec![*qubit]));
                }
            }
        }
    }
    Ok(TrajectoryResult { state, classical_bits, measurements })
}

fn sample_and_collapse(
    state: &mut [Complex64],
    qubit: u32,
    rng: &mut SplitMix64,
) -> Result<bool, ExecutionError> {
    let mask = 1usize << qubit;
    let total: f64 = state.iter().map(|a| a.norm_sqr()).sum();
    if !total.is_finite() || total <= 0.0 { return Err(ExecutionError::InvalidState); }
    let one: f64 = state.iter().enumerate()
        .filter(|(index, _)| index & mask != 0)
        .map(|(_, amplitude)| amplitude.norm_sqr())
        .sum();
    let probability_one = (one / total).clamp(0.0, 1.0);
    let outcome = rng.next_f64() < probability_one;
    let branch_probability = if outcome { probability_one } else { 1.0 - probability_one };
    if branch_probability <= 0.0 { return Err(ExecutionError::InvalidState); }
    let normalization = (total * branch_probability).sqrt();
    for (index, amplitude) in state.iter_mut().enumerate() {
        if ((index & mask) != 0) == outcome {
            *amplitude /= normalization;
        } else {
            *amplitude = Complex64::new(0.0, 0.0);
        }
    }
    Ok(outcome)
}

/// Exact small state-vector reference runner. Qubit 0 is the least-significant bit.
pub fn run_statevector(circuit: &Circuit) -> Result<Vec<Complex64>, ExecutionError> {
    circuit.validate_with_features(&[]).map_err(ExecutionError::InvalidCircuit)?;
    if circuit.num_qubits >= usize::BITS { return Err(ExecutionError::TooManyQubits(circuit.num_qubits)); }
    if let Some((index, _)) = circuit.operations.iter().enumerate().find(|(_, op)| {
        matches!(op, Operation::Measure { .. } | Operation::Reset { .. })
    }) {
        return Err(ExecutionError::UnsupportedOperation(index));
    }
    let size = 1usize.checked_shl(circuit.num_qubits).ok_or(ExecutionError::TooManyQubits(circuit.num_qubits))?;
    let mut state = Vec::new();
    state.try_reserve_exact(size).map_err(|e| ExecutionError::AllocationFailed(e.to_string()))?;
    state.resize(size, Complex64::new(0.0, 0.0));
    state[0] = Complex64::new(1.0, 0.0);
    for (index, op) in circuit.operations.iter().enumerate() {
        match op {
            Operation::Gate(g) => apply_gate(&mut state, g),
            Operation::Barrier { .. } => {},
            Operation::Measure { .. } | Operation::Reset { .. } => return Err(ExecutionError::UnsupportedOperation(index)),
        }
    }
    Ok(state)
}

fn controls_match(index: usize, controls: &[Control]) -> bool {
    controls.iter().all(|c| (((index >> c.qubit) & 1) != 0) == c.value)
}

fn apply_gate(state: &mut [Complex64], op: &GateOperation) {
    let a = op.targets[0] as usize;
    match op.gate {
        Gate::Cz => {
            let b = op.targets[1] as usize;
            for (i, amplitude) in state.iter_mut().enumerate() {
                if ((i >> a) & 1) == 1 && ((i >> b) & 1) == 1 && controls_match(i, &op.controls) { *amplitude = -*amplitude; }
            }
        }
        Gate::Swap => {
            let b = op.targets[1] as usize;
            for i in 0..state.len() {
                if ((i >> a) & 1) == 0 && ((i >> b) & 1) == 1 && controls_match(i, &op.controls) {
                    state.swap(i, i ^ (1usize << a) ^ (1usize << b));
                }
            }
        }
        gate => {
            let m = matrix(gate, op.params.first().map(|p| p.value).unwrap_or(0.0));
            let mask = 1usize << a;
            for base in 0..state.len() {
                if base & mask == 0 && controls_match(base, &op.controls) {
                    let i0 = base; let i1 = base | mask;
                    let v0 = state[i0]; let v1 = state[i1];
                    state[i0] = m[0][0] * v0 + m[0][1] * v1;
                    state[i1] = m[1][0] * v0 + m[1][1] * v1;
                }
            }
        }
    }
}

fn matrix(g: Gate, theta: f64) -> [[Complex64; 2]; 2] {
    let z = Complex64::new(0.0, 0.0); let o = Complex64::new(1.0, 0.0);
    let i = Complex64::new(0.0, 1.0); let mi = -i;
    match g {
        Gate::I => [[o,z],[z,o]], Gate::X => [[z,o],[o,z]], Gate::Y => [[z,mi],[i,z]],
        Gate::Z => [[o,z],[z,-o]],
        Gate::H => { let h = Complex64::new(std::f64::consts::FRAC_1_SQRT_2,0.0); [[h,h],[h,-h]] },
        Gate::S => [[o,z],[z,i]], Gate::Sdg => [[o,z],[z,-i]],
        Gate::T => [[o,z],[z,Complex64::from_polar(1.0,std::f64::consts::FRAC_PI_4)]],
        Gate::Tdg => [[o,z],[z,Complex64::from_polar(1.0,-std::f64::consts::FRAC_PI_4)]],
        Gate::Rx => { let c=(theta/2.0).cos(); let s=(theta/2.0).sin(); let a=Complex64::new(c,0.0); let b=Complex64::new(0.0,-s); [[a,b],[b,a]] },
        Gate::Ry => { let c=(theta/2.0).cos(); let s=(theta/2.0).sin(); [[Complex64::new(c,0.0),Complex64::new(-s,0.0)],[Complex64::new(s,0.0),Complex64::new(c,0.0)]] },
        Gate::Rz => [[Complex64::from_polar(1.0,-theta/2.0),z],[z,Complex64::from_polar(1.0,theta/2.0)]],
        Gate::Cz | Gate::Swap => unreachable!(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn close(a: Complex64, b: Complex64) { assert!((a-b).norm() < 1e-12, "{a:?} != {b:?}"); }

    #[test] fn q0_is_lsb() {
        let mut c=Circuit::new(2); c.operations.push(Operation::Gate(GateOperation::new(Gate::X,vec![0])));
        let s=run_statevector(&c).unwrap(); close(s[1],Complex64::new(1.0,0.0)); close(s[0],Complex64::new(0.0,0.0));
    }
    #[test] fn controlled_x_respects_control() {
        let mut c=Circuit::new(2); c.operations.push(Operation::Gate(GateOperation::new(Gate::X,vec![0])));
        let mut x=GateOperation::new(Gate::X,vec![1]); x.controls.push(Control{qubit:0,value:true});
        c.operations.push(Operation::Gate(x)); let s=run_statevector(&c).unwrap(); close(s[3],Complex64::new(1.0,0.0));
    }
    #[cfg(feature = "json")]
    #[test] fn json_round_trip_preserves_operation_and_target_order() {
        let mut c=Circuit::new(3); c.operations.push(Operation::Gate(GateOperation::new(Gate::Swap,vec![2,0])));
        let json=c.to_json().unwrap(); let decoded=Circuit::from_json(&json).unwrap(); assert_eq!(decoded,c);
        assert!(json.find("[\n        2,\n        0").is_some());
    }
    #[test] fn rejects_bad_arity_duplicates_ranges_and_parameters() {
        let mut c=Circuit::new(2); c.operations.push(Operation::Gate(GateOperation::new(Gate::Cz,vec![0])));
        assert!(matches!(c.validate(),Err(ValidationError::InvalidGateArity{..})));
        let mut c=Circuit::new(2); c.operations.push(Operation::Gate(GateOperation::new(Gate::Swap,vec![0,0])));
        assert!(matches!(c.validate(),Err(ValidationError::DuplicateOperand{..})));
        let mut c=Circuit::new(1); let mut rx=GateOperation::new(Gate::Rx,vec![0]); rx.params.push(Parameter::angle_radians(f64::NAN));
        c.operations.push(Operation::Gate(rx)); assert!(matches!(c.validate(),Err(ValidationError::NonFiniteParameter{..})));
        let mut c=Circuit::new(1); c.operations.push(Operation::Gate(GateOperation::new(Gate::X,vec![1])));
        assert!(matches!(c.validate(),Err(ValidationError::QubitOutOfRange{..})));
    }
    #[test] fn rejects_duplicate_controls_and_op_ids() {
        let mut c=Circuit::new(2); let mut x=GateOperation::new(Gate::X,vec![0]); x.controls.push(Control{qubit:0,value:true});
        c.operations.push(Operation::Gate(x)); assert!(matches!(c.validate(),Err(ValidationError::DuplicateOperand{..})));
        let mut c=Circuit::new(1); let mut a=GateOperation::new(Gate::X,vec![0]); a.op_id=Some("dup".into());
        let mut b=GateOperation::new(Gate::H,vec![0]); b.op_id=Some("dup".into());
        c.operations=vec![Operation::Gate(a),Operation::Gate(b)]; assert!(matches!(c.validate(),Err(ValidationError::DuplicateOperationId(_))));
    }
    #[test] fn negative_control_matches_zero() {
        let mut c = Circuit::new(2);
        let mut x = GateOperation::new(Gate::X, vec![1]);
        x.controls.push(Control { qubit: 0, value: false });
        c.operations.push(Operation::Gate(x));
        let state = run_statevector(&c).unwrap();
        close(state[2], Complex64::new(1.0, 0.0));
        close(state[0], Complex64::new(0.0, 0.0));
    }

    #[test] fn all_supported_gates_preserve_state_norm() {
        let gates = [
            (Gate::I, vec![]), (Gate::X, vec![]), (Gate::Y, vec![]),
            (Gate::Z, vec![]), (Gate::H, vec![]), (Gate::S, vec![]),
            (Gate::Sdg, vec![]), (Gate::T, vec![]), (Gate::Tdg, vec![]),
            (Gate::Rx, vec![Parameter::angle_radians(0.731)]),
            (Gate::Ry, vec![Parameter::angle_radians(-1.217)]),
            (Gate::Rz, vec![Parameter::angle_radians(2.413)]),
        ];
        for (gate, params) in gates {
            let mut c = Circuit::new(1);
            c.operations.push(Operation::Gate(GateOperation {
                gate, targets: vec![0], params, controls: vec![], op_id: None,
            }));
            let state = run_statevector(&c).unwrap();
            let norm: f64 = state.iter().map(|a| a.norm_sqr()).sum();
            assert!((norm - 1.0).abs() < 1.0e-12, "{gate:?} changed norm to {norm}");
        }
    }

    #[test] fn cz_and_swap_preserve_norm_and_apply_expected_action() {
        let mut cz = Circuit::new(2);
        cz.operations.push(Operation::Gate(GateOperation::new(Gate::X, vec![1])));
        cz.operations.push(Operation::Gate(GateOperation::new(Gate::H, vec![0])));
        cz.operations.push(Operation::Gate(GateOperation::new(Gate::Cz, vec![0, 1])));
        let state = run_statevector(&cz).unwrap();
        close(state[2], Complex64::new(1.0 / 2.0_f64.sqrt(), 0.0));
        close(state[3], Complex64::new(-1.0 / 2.0_f64.sqrt(), 0.0));

        let mut swap = Circuit::new(2);
        swap.operations.push(Operation::Gate(GateOperation::new(Gate::X, vec![0])));
        swap.operations.push(Operation::Gate(GateOperation::new(Gate::Swap, vec![0, 1])));
        let state = run_statevector(&swap).unwrap();
        close(state[2], Complex64::new(1.0, 0.0));
    }

    #[cfg(feature = "json")]
    #[test] fn json_round_trip_preserves_binary64_parameter_bits() {
        let values = [0.0, -0.0, std::f64::consts::PI, f64::MIN_POSITIVE, 1.2345678901234567];
        for value in values {
            let mut c = Circuit::new(1);
            let mut rx = GateOperation::new(Gate::Rx, vec![0]);
            rx.params.push(Parameter::angle_radians(value));
            c.operations.push(Operation::Gate(rx));
            let decoded = Circuit::from_json(&c.to_json().unwrap()).unwrap();
            let Operation::Gate(g) = &decoded.operations[0] else { panic!("gate expected") };
            assert_eq!(g.params[0].value.to_bits(), value.to_bits());
        }
    }

    #[test] fn seeded_measurement_collapses_and_replays() {
        let mut c = Circuit::new(1);
        c.num_clbits = 1;
        c.required_features.push("dynamic.measurement".into());
        c.operations.push(Operation::Gate(GateOperation::new(Gate::H, vec![0])));
        c.operations.push(Operation::Measure { qubit: 0, target: 0, op_id: None });
        let first = run_trajectory(&c, 0x1234).unwrap();
        let second = run_trajectory(&c, 0x1234).unwrap();
        assert_eq!(first, second);
        assert_eq!(first.measurements.len(), 1);
        assert_eq!(first.classical_bits[0], first.measurements[0].value);
        let occupied: Vec<_> = first.state.iter().enumerate()
            .filter(|(_, amplitude)| amplitude.norm() > 1.0e-12)
            .map(|(index, _)| index)
            .collect();
        assert_eq!(occupied, vec![if first.measurements[0].value { 1 } else { 0 }]);
    }

    #[test] fn hadamard_measurement_matches_half_probability() {
        let mut ones = 0usize;
        const SHOTS: usize = 4096;
        for seed in 0..SHOTS {
            let mut c = Circuit::new(1);
            c.num_clbits = 1;
            c.operations.push(Operation::Gate(GateOperation::new(Gate::H, vec![0])));
            c.operations.push(Operation::Measure { qubit: 0, target: 0, op_id: None });
            if run_trajectory(&c, seed as u64).unwrap().classical_bits[0] { ones += 1; }
        }
        assert!((1900..=2196).contains(&ones), "observed {ones} ones in {SHOTS} shots");
    }

    #[test] fn repeated_measurement_overwrites_classical_target() {
        let mut c = Circuit::new(1);
        c.num_clbits = 1;
        c.operations.push(Operation::Gate(GateOperation::new(Gate::H, vec![0])));
        c.operations.push(Operation::Measure { qubit: 0, target: 0, op_id: None });
        c.operations.push(Operation::Gate(GateOperation::new(Gate::X, vec![0])));
        c.operations.push(Operation::Measure { qubit: 0, target: 0, op_id: None });
        let result = run_trajectory(&c, 7).unwrap();
        assert_eq!(result.measurements.len(), 2);
        assert_ne!(result.measurements[0].value, result.measurements[1].value);
        assert_eq!(result.classical_bits[0], result.measurements[1].value);
    }

    #[test] fn reset_prepares_target_zero_without_classical_write() {
        let mut c = Circuit::new(2);
        c.operations.push(Operation::Gate(GateOperation::new(Gate::H, vec![0])));
        let mut cx = GateOperation::new(Gate::X, vec![1]);
        cx.controls.push(Control { qubit: 0, value: true });
        c.operations.push(Operation::Gate(cx));
        c.operations.push(Operation::Reset { qubit: 0, op_id: None });
        let result = run_trajectory(&c, 99).unwrap();
        assert!(result.measurements.is_empty());
        assert!(result.classical_bits.is_empty());
        for (index, amplitude) in result.state.iter().enumerate() {
            if index & 1 != 0 { assert!(amplitude.norm() < 1.0e-12); }
        }
        let norm: f64 = result.state.iter().map(|a| a.norm_sqr()).sum();
        assert!((norm - 1.0).abs() < 1.0e-12);
    }

    #[test] fn trajectory_rejects_unknown_required_features() {
        let mut c = Circuit::new(1);
        c.required_features.push("dynamic.classical_if".into());
        assert!(matches!(run_trajectory(&c, 1), Err(ExecutionError::InvalidCircuit(ValidationError::UnsupportedFeature(_)))));
    }

    #[test]
    fn clifford_classifier_handles_fixed_gates_rotations_and_controls() {
        for gate in [Gate::I, Gate::X, Gate::Y, Gate::Z, Gate::H, Gate::S, Gate::Sdg, Gate::Cz, Gate::Swap] {
            assert!(GateOperation::new(gate, vec![0; gate.arity()]).is_clifford(), "{gate:?}");
        }
        assert!(!Gate::T.is_clifford());
        assert!(!Gate::Tdg.is_clifford());

        let mut rx = GateOperation::new(Gate::Rx, vec![0]);
        rx.params.push(Parameter::angle_radians(std::f64::consts::FRAC_PI_2));
        assert!(rx.is_clifford());
        rx.params[0].value = 0.37;
        assert!(!rx.is_clifford());

        let mut cx = GateOperation::new(Gate::X, vec![1]);
        cx.controls.push(Control { qubit: 0, value: true });
        assert!(cx.is_clifford());
        let mut ccx = cx.clone();
        ccx.controls.push(Control { qubit: 2, value: true });
        assert!(!ccx.is_clifford());
        let mut controlled_h = GateOperation::new(Gate::H, vec![1]);
        controlled_h.controls.push(Control { qubit: 0, value: true });
        assert!(!controlled_h.is_clifford());
    }

    #[test]
    fn backend_capabilities_reject_unsupported_operations_before_execution() {
        let mut circuit = Circuit::new(2);
        circuit.num_clbits = 1;
        circuit.operations.push(Operation::Gate(GateOperation::new(Gate::H, vec![0])));
        circuit.operations.push(Operation::Measure { qubit: 0, target: 0, op_id: None });
        assert!(matches!(
            circuit.validate_for_backend(&BackendCapabilities::statevector_reference()),
            Err(ValidationError::BackendMeasurementUnsupported(1))
        ));
        assert!(circuit.validate_for_backend(&BackendCapabilities::trajectory_reference()).is_ok());

        let mut unsupported = Circuit::new(1);
        unsupported.operations.push(Operation::Gate(GateOperation::new(Gate::T, vec![0])));
        let mut profile = BackendCapabilities::statevector_reference();
        profile.supported_gates.retain(|gate| *gate != Gate::T);
        assert!(matches!(
            unsupported.validate_for_backend(&profile),
            Err(ValidationError::BackendUnsupportedGate { gate: Gate::T, .. })
        ));

        let mut negative = Circuit::new(2);
        let mut x = GateOperation::new(Gate::X, vec![1]);
        x.controls.push(Control { qubit: 0, value: false });
        negative.operations.push(Operation::Gate(x));
        let mut profile = BackendCapabilities::statevector_reference();
        profile.supports_negative_controls = false;
        assert!(matches!(
            negative.validate_for_backend(&profile),
            Err(ValidationError::BackendNegativeControlsUnsupported(0))
        ));
    }

    #[cfg(feature = "json")]
    #[test] fn control_json_uses_specification_field_name() {
        let mut c = Circuit::new(2);
        let mut x = GateOperation::new(Gate::X, vec![1]);
        x.controls.push(Control { qubit: 0, value: false });
        c.operations.push(Operation::Gate(x));
        let json = c.to_json().unwrap();
        assert!(json.contains("\"required_value\": false"));
        assert!(!json.contains("\"value\": false"));
        assert_eq!(Circuit::from_json(&json).unwrap(), c);
    }

    #[test] fn rejects_unknown_fields_and_required_features() {
        #[cfg(feature = "json")]
        assert!(Circuit::from_json(r#"{"ir_version":"1.0","num_qubits":1,"operations":[],"unknown":true}"#).is_err());
        let mut c = Circuit::new(1);
        c.required_features.push("dynamic.classical_if".into());
        assert!(matches!(c.validate(), Err(ValidationError::UnsupportedFeature(_))));
    }

    #[test] fn runner_preflights_non_unitary_operations() {
        let mut c = Circuit::new(1);
        c.num_clbits = 1;
        c.operations.push(Operation::Gate(GateOperation::new(Gate::X, vec![0])));
        c.operations.push(Operation::Measure { qubit: 0, target: 0, op_id: None });
        assert!(matches!(run_statevector(&c), Err(ExecutionError::UnsupportedOperation(1))));
    }

    #[test] fn barrier_is_noop_and_measurement_is_not_executed() {
        let mut c=Circuit::new(1); c.operations.push(Operation::Barrier{qubits:vec![],op_id:None});
        c.operations.push(Operation::Gate(GateOperation::new(Gate::X,vec![0])));
        close(run_statevector(&c).unwrap()[1],Complex64::new(1.0,0.0));
        let mut m=Circuit::new(1); m.num_clbits=1; m.operations.push(Operation::Measure{qubit:0,target:0,op_id:None});
        assert!(matches!(run_statevector(&m),Err(ExecutionError::UnsupportedOperation(0))));
    }

    #[cfg(feature = "archive")]
    #[test]
    fn archive_round_trip_preserves_qci_semantics() {
        let mut circuit = Circuit::new(3);
        circuit.num_clbits = 2;
        circuit.required_features.push("dynamic.measurement".into());

        let mut rotation = GateOperation::new(Gate::Rz, vec![2]);
        rotation.params.push(Parameter::angle_radians(-0.7312345678901234));
        rotation.controls.push(Control { qubit: 0, value: false });
        rotation.op_id = Some("rotation-1".into());
        circuit.operations.push(Operation::Gate(rotation));
        circuit.operations.push(Operation::Barrier {
            qubits: vec![2, 0, 1],
            op_id: Some("barrier-1".into()),
        });
        circuit.operations.push(Operation::Measure {
            qubit: 2,
            target: 1,
            op_id: Some("measure-1".into()),
        });
        circuit.operations.push(Operation::Reset { qubit: 1, op_id: None });

        let bytes = circuit.to_archive().unwrap();
        let view = Circuit::archive_view(&bytes).unwrap();
        assert_eq!(view.profile_version(), ARCHIVE_PROFILE_VERSION);
        assert_eq!(view.circuit().operations.len(), 4);

        let decoded = Circuit::from_archive(&bytes).unwrap();
        assert_eq!(decoded, circuit);
        let Operation::Gate(decoded_rotation) = &decoded.operations[0] else {
            panic!("gate operation expected");
        };
        assert_eq!(
            decoded_rotation.params[0].value.to_bits(),
            (-0.7312345678901234_f64).to_bits()
        );
        assert_eq!(decoded_rotation.targets, vec![2]);
        assert_eq!(decoded_rotation.controls[0], Control { qubit: 0, value: false });
    }

    #[cfg(feature = "archive")]
    #[test]
    fn archive_rejects_invalid_structure_and_profile() {
        assert!(Circuit::archive_view(&[0_u8; 32]).is_err());

        let mut invalid = Circuit::new(1);
        invalid.operations.push(Operation::Gate(GateOperation::new(Gate::X, vec![1])));
        assert!(matches!(invalid.to_archive(), Err(ArchiveError::InvalidCircuit(_))));

        let mut bytes = Circuit::new(1).to_archive().unwrap();
        bytes[8..12].copy_from_slice(b"9999");
        assert!(matches!(
            Circuit::archive_view(&bytes),
            Err(ArchiveError::UnsupportedProfile)
        ));
    }


}
