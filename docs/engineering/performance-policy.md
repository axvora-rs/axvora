# Performance policy

Correctness, security, and predictable resource use come before speculative speed. Avoid unnecessary copies, allocations, locks, and blocking work, but do not trade clarity or safety for unmeasured assumptions.

## Resource bounds

At network and job boundaries, define limits for request/body size, concurrency, queue capacity, retry behavior, timeouts, and retained state. Database pools must respect the configured connection budget. Avoid unbounded task spawning and per-tenant pools without a budget.

## Evidence before optimization

1. State the workload and user-visible cost.
2. Capture a repeatable baseline with a named benchmark or profiler.
3. Change one bottleneck and run the same workload and environment.
4. Report variance and trade-offs; keep the change only when it improves the measured target without regressions.

`just benchmark` is a manual deep check. No AXVORA performance baseline is claimed until a benchmark exists and has been run. Never infer production capacity from a microbenchmark alone.
