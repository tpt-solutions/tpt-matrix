# tpt-matrix-conformance

Backend-independent checks that every tpt-matrix backend must pass. This is test
support: the crate is not published and has no dependencies.

## What it checks

Each backend implements the `Backend` trait. The suite uses `N = 1024` `f32`
elements, and the trait has four methods:

- `name()`: a label for failure messages.
- `add_arrays(a, b)`: returns `a[i] + b[i]` for every `i`.
- `scale(factor, input)`: returns `input[i] * factor` for every `i`.
- `copy(input)`: returns `input` after a GPU-side copy and readback.

`run_suite(&backend)` runs the checks against inputs from `inputs()`, compares
each result with the CPU `Reference`, and returns the failure messages as a
`Vec<String>`. An empty vector means the backend conforms.

## Tolerance rules

Results are compared with `check_close`:

- If the expected value's magnitude is greater than 1, the error must be within
  `TOLERANCE` (1e-6) relative to that value.
- Otherwise the error must be within `TOLERANCE` absolutely.
- A NaN in the result always fails.

`check_exact` is used for copies, where every value must match exactly.

## Adding a backend

Implement the trait in the backend's test directory:

```rust,ignore
use tpt_matrix_conformance::{run_suite, Backend};

struct MyBackend { /* device handles */ }

impl Backend for MyBackend {
    fn name(&self) -> &str { "my-backend" }
    fn add_arrays(&self, a: &[f32], b: &[f32]) -> Result<Vec<f32>, String> { /* ... */ }
    fn scale(&self, factor: f32, input: &[f32]) -> Result<Vec<f32>, String> { /* ... */ }
    fn copy(&self, input: &[f32]) -> Result<Vec<f32>, String> { /* ... */ }
}

#[test]
fn conforms() {
    let failures = run_suite(&MyBackend { /* ... */ });
    assert!(failures.is_empty(), "{failures:#?}");
}
```

The Vulkan, DX12 and Metal backends each have a `tests/conformance.rs` that does this.

The `Reference` backend in `src/lib.rs` computes the same three operations on the CPU. It exists to
check the suite itself. It is not a fallback for running kernels: it knows only these three fixed
operations, and it does not run your shaders.

## Requirements

- Rust 1.75 or newer. No dependencies.

## License

Dual-licensed under MIT or Apache-2.0. Copyright (c) 2026 TPT Solutions.
