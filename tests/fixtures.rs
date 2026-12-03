use quantulatex_qci::{run_statevector, Circuit};
use num_complex::Complex64;

#[test]
fn canonical_fixture_decodes_and_runs() {
    let circuit = Circuit::from_json(include_str!("fixtures/basic.qci.json")).unwrap();
    let state = run_statevector(&circuit).unwrap();
    let expected = 1.0 / 2.0_f64.sqrt();
    assert!((state[0] - Complex64::new(expected, 0.0)).norm() < 1.0e-12);
    assert!((state[3] - Complex64::new(expected, 0.0)).norm() < 1.0e-12);
    assert!(state[1].norm() < 1.0e-12);
    assert!(state[2].norm() < 1.0e-12);
}
