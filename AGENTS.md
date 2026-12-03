Read AGENTS.md, README.md, the existing Rust implementation, and the original QCADesigner-E source in reference/QCADesigner-E.

Your task is to establish a comprehensive automated numerical regression-testing framework for the bistable simulation engine.

Use the existing demultiplexer circuit and reference CSV files as initial fixtures.

Implement the following:

1. A reusable waveform comparison utility.
2. Separate comparisons for input vectors, clock waveforms, settled polarization, and complete output waveforms.
3. Configurable numerical tolerances.
4. Deterministic C/Rust comparison with randomization disabled.
5. Additional regression fixtures for a wire, inverter, and majority gate.
6. Automated generation of reference results using the original C implementation.
7. Documentation describing how to reproduce the reference tests.

Investigate any differences discovered between the C and Rust engines. Do not alter scientific equations without establishing the cause of the discrepancy.

Also fix existing compiler warnings and format the Rust code.

Execute all relevant tests and fix failures before completing the task. Update ROADMAP.md with the results and remaining limitations.

Do not begin implementing the coherence vector engine until this validation task is complete.