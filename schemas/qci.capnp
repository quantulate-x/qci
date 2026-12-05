@0xd8b6f20a9c43e751;

# QCI 1.0 Cap'n Proto interchange schema.
# This is an encoding of the normative QCI semantics, not a second IR.
# Operation order is the order of entries in Circuit.operations.

struct Circuit {
  irVersion @0 :Text;
  numQubits @1 :UInt32;
  numClbits @2 :UInt32;
  requiredFeatures @3 :List(Text);
  optionalFeatures @4 :List(Text);
  operations @5 :List(Operation);
}

struct Operation {
  union {
    gate @0 :GateOperation;
    measure @1 :Measure;
    reset @2 :Reset;
    barrier @3 :Barrier;
  }
}

struct GateOperation {
  # Null means no operation ID; an empty string is a present, empty ID.
  opId @0 :Text;
  gate @1 :Gate;
  targets @2 :List(UInt32);
  params @3 :List(Parameter);
  controls @4 :List(Control);
}

enum Gate {
  i @0;
  x @1;
  y @2;
  z @3;
  h @4;
  s @5;
  sdg @6;
  t @7;
  tdg @8;
  rx @9;
  ry @10;
  rz @11;
  cz @12;
  swap @13;
}

struct Parameter {
  parameterType @0 :ParameterType;
  value @1 :Float64;
}

enum ParameterType {
  angleF64Rad @0;
}

struct Control {
  qubit @0 :UInt32;
  # true is a positive control; false is a negative control.
  value @1 :Bool;
}

struct Measure {
  qubit @0 :UInt32;
  target @1 :UInt32;
  opId @2 :Text;
}

struct Reset {
  qubit @0 :UInt32;
  opId @1 :Text;
}

struct Barrier {
  # An empty list retains QCI's all-declared-qubits barrier semantics.
  qubits @0 :List(UInt32);
  opId @1 :Text;
}
