// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! Backend-independent conformance checks.
//!
//! Each backend implements [`Backend`] with three GPU operations. [`run_suite`] runs the
//! same inputs through each one and compares the results with CPU references. The suite
//! does not depend on any GPU API, so it lives in its own crate, and each backend's test
//! file adapts it.
//!
//! Tolerance rule (also in `docs/shader-authoring.md`): element-wise `f32` results must
//! match the reference to within `1e-6` absolute when the reference magnitude is at most
//! 1, and `1e-6` relative otherwise. Copies must match exactly.

/// Number of elements in every conformance array.
pub const N: usize = 1024;

/// Tolerance for element-wise arithmetic on `f32`.
pub const TOLERANCE: f32 = 1e-6;

/// The three GPU operations a backend must provide.
pub trait Backend {
    /// A name for failure messages, for example `"vulkan"`.
    fn name(&self) -> &str;
    /// Returns `a[i] + b[i]` for every `i`, computed on the GPU.
    fn add_arrays(&self, a: &[f32], b: &[f32]) -> Result<Vec<f32>, String>;
    /// Returns `input[i] * factor` for every `i`, computed on the GPU.
    fn scale(&self, factor: f32, input: &[f32]) -> Result<Vec<f32>, String>;
    /// Returns `input` after a GPU-side buffer copy and readback.
    fn copy(&self, input: &[f32]) -> Result<Vec<f32>, String>;
}

/// Deterministic inputs with mixed signs and magnitudes.
pub fn inputs() -> (Vec<f32>, Vec<f32>) {
    let a: Vec<f32> = (0..N).map(|i| (i as f32 - 512.0) * 0.37).collect();
    let b: Vec<f32> = (0..N)
        .map(|i| ((i * 7919) % 1000) as f32 * 0.013 - 6.5)
        .collect();
    (a, b)
}

/// Checks `actual` against `expected` element by element with the tolerance rule.
pub fn check_close(label: &str, actual: &[f32], expected: &[f32]) -> Result<(), String> {
    if actual.len() != expected.len() {
        return Err(format!(
            "{label}: got {} elements, expected {}",
            actual.len(),
            expected.len()
        ));
    }
    for (i, (got, want)) in actual.iter().zip(expected).enumerate() {
        let limit = TOLERANCE * want.abs().max(1.0);
        let diff = (got - want).abs();
        // NaN fails too: it is not within any limit.
        if diff.is_nan() || diff > limit {
            return Err(format!(
                "{label}: element {i} is {got}, expected {want} (limit {limit:e})"
            ));
        }
    }
    Ok(())
}

/// Checks `actual` equals `expected` bit for bit. Used for copies.
pub fn check_exact(label: &str, actual: &[f32], expected: &[f32]) -> Result<(), String> {
    if actual.len() != expected.len() {
        return Err(format!(
            "{label}: got {} elements, expected {}",
            actual.len(),
            expected.len()
        ));
    }
    for (i, (got, want)) in actual.iter().zip(expected).enumerate() {
        if got.to_bits() != want.to_bits() {
            return Err(format!("{label}: element {i} is {got}, expected {want}"));
        }
    }
    Ok(())
}

/// Runs every check on `backend`. Returns one message per failure. An empty list means
/// the backend conforms.
pub fn run_suite(backend: &dyn Backend) -> Vec<String> {
    let (a, b) = inputs();
    let mut failures = Vec::new();
    let name = backend.name().to_string();

    let sums: Vec<f32> = a.iter().zip(&b).map(|(x, y)| x + y).collect();
    match backend.add_arrays(&a, &b) {
        Ok(out) => {
            if let Err(e) = check_close(&format!("{name} add_arrays"), &out, &sums) {
                failures.push(e);
            }
        }
        Err(e) => failures.push(format!("{name} add_arrays failed: {e}")),
    }

    let factor = 2.5f32;
    let scaled: Vec<f32> = a.iter().map(|x| x * factor).collect();
    match backend.scale(factor, &a) {
        Ok(out) => {
            if let Err(e) = check_close(&format!("{name} scale"), &out, &scaled) {
                failures.push(e);
            }
        }
        Err(e) => failures.push(format!("{name} scale failed: {e}")),
    }

    match backend.copy(&b) {
        Ok(out) => {
            if let Err(e) = check_exact(&format!("{name} copy"), &out, &b) {
                failures.push(e);
            }
        }
        Err(e) => failures.push(format!("{name} copy failed: {e}")),
    }
    failures
}

/// The CPU reference, used to check the suite itself.
pub struct Reference;

impl Backend for Reference {
    fn name(&self) -> &str {
        "reference"
    }
    fn add_arrays(&self, a: &[f32], b: &[f32]) -> Result<Vec<f32>, String> {
        Ok(a.iter().zip(b).map(|(x, y)| x + y).collect())
    }
    fn scale(&self, factor: f32, input: &[f32]) -> Result<Vec<f32>, String> {
        Ok(input.iter().map(|x| x * factor).collect())
    }
    fn copy(&self, input: &[f32]) -> Result<Vec<f32>, String> {
        Ok(input.to_vec())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reference_backend_conforms() {
        assert!(run_suite(&Reference).is_empty());
    }

    #[test]
    fn a_wrong_backend_is_reported() {
        struct Off;
        impl Backend for Off {
            fn name(&self) -> &str {
                "off"
            }
            fn add_arrays(&self, a: &[f32], _: &[f32]) -> Result<Vec<f32>, String> {
                Ok(a.to_vec())
            }
            fn scale(&self, _: f32, input: &[f32]) -> Result<Vec<f32>, String> {
                Ok(input.iter().map(|x| x * 2.0).collect())
            }
            fn copy(&self, input: &[f32]) -> Result<Vec<f32>, String> {
                Ok(input.to_vec())
            }
        }
        let failures = run_suite(&Off);
        assert_eq!(failures.len(), 2, "{failures:?}");
        assert!(failures[0].contains("add_arrays"));
        assert!(failures[1].contains("scale"));
    }

    #[test]
    fn tolerance_is_relative_for_large_values() {
        assert!(check_close("t", &[1.0e6 + 0.5], &[1.0e6]).is_ok());
        assert!(check_close("t", &[1.0 + 1e-3], &[1.0]).is_err());
    }
}
