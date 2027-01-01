[中文](<Load-Testing>) · [English](<Load-Testing-en>)

# One-click load testing

Switch to the Load test mode at the top of a request page to load-test the current request definition directly — no extra setup.

## How to use

1. Open the request and switch to the Load test mode.
2. Set **concurrency** (1–1000) and **total requests** (1–100000).
3. Click Start: requests fire concurrently straight from the Rust side (bypassing UI IPC) while the panel shows live progress.
4. Click Stop at any time; statistics are computed from completed samples.

## Metrics

After the run you get:

- Success rate, QPS, total time
- Average latency plus P50 / P95 / P99 / max
- Status-code distribution, latency buckets and error samples

Judge service quality by P95 / P99 rather than the average: averages hide the long tail, and the tail is what users actually feel.

## Boundary with debugging

- Load-test traffic is **not written to request history and does not write back environment variables**, keeping debugging records and variable values clean.
- Load tests still include scripts, assertions and client overhead, so results reflect end-to-end performance from this machine — not a server-side benchmark.
- To validate response correctness, switch to Cases and turn assertions into repeatable test cases (see [Automated tests](<Testing-en>)): load testing answers "does it hold up", cases answer "is it correct".
