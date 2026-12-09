# Performance

- Status: Final
- Open items: none

## Purpose and scope

This chapter specifies the goals and measurement methods for the prototype executable's size, startup and processing speed, and memory usage. Performance as an agent (such as task completion rates) is specified in [Evaluation](../07-quality/07-02-evaluation.md).

## Background

- The user's requirement is that the executable be small and run fast.
- None of the three harnesses compared publishes executable size or startup time. The Codex CLI release package is 71 MB with zstd compression and 100 MB as tar.gz for aarch64 macOS ([Prior art](../08-appendix/08-01-prior-art.md)). Pi and DeepSeek Harness run on Node.js.
- LLM response times are on the order of seconds, and the harness's processing time is in most situations sufficiently smaller. Harness speed matters for startup, tool execution (file traversal, search, starting child processes), rendering the stream, and assembling the context in long sessions.

## Specification

### Goals

[Provisional] The following goals apply. The measurement environment is an Apple M4 Mac mini (macOS 27).

| Item | Goal |
|---|---|
| Executable size (release build for `aarch64-apple-darwin`, symbols stripped) | 8 MiB or less |
| Time for `benitoiteh --version` | 5 ms or less |
| Time from opening the interactive screen until input is accepted (including starting the language implementation's `--version`) | 150 ms or less |
| Time from starting `exec` until it begins sending the first request to the provider (excluding starting the language implementation's `--version`) | 30 ms or less |
| Memory while waiting (resident set size) | 20 MiB or less |
| Memory in a 200-turn session (excluding child processes) | 100 MiB or less |
| Time from receiving a streaming text delta until showing it on the screen | 16 ms or less |
| Time for `grep` to search 10,000 files | 1 second or less |

- The 8 MiB executable size goal is the estimated total of the candidate dependencies (TLS, regular expressions, file traversal, JSON, TOML, terminal) plus the embedded Skill documents (about 303 KB as of `v0.0.6`), with headroom added. On 2026-10-18 the design changed to obtain the Skill documents from the language implementation instead of embedding them ([Benitoite integration](../04-benitoite/04-01-benitoite-integration.md), "Imported documents and versions"), so the documents are removed from the executable. The size was measured on 2026-10-17 ([Implementation plan](../../plan/tasks/P0-06-size-probe.md), "Results"). The `benitoiteh` that finished P1 (including `exec`, two adapters, TLS and certificate verification, five tools, session records, and the embedded Skill) is 4,526,272 bytes (4.3 MiB) on `aarch64-apple-darwin`. A build that calls the main features of all planned dependencies (including the terminal crate `crossterm`) is 4,129,184 bytes (3.9 MiB), and 3,386,624 bytes with `opt-level = "s"`. The Linux sandbox helper (Landlock and seccomp) adds about 150–180 KB. These results leave the 8 MiB goal enough room for the components of P2 to P4, so the goal stays unchanged. The size after adding the P2 to P4 implementations is measured at each stage. The size of an empty executable is not used as evidence that the goal will be met. Do not meet the goal by removing safety features (TLS certificate verification, the sandbox).
- The language implementation executable's size is not included in this goal and is recorded separately.
- The resident set size while waiting and the maximum resident set size (a 200-turn session) are measured as separate values by separate methods ("Measurement method" below).
- The language implementation's startup time is its own performance and is not included in the goal. A single startup for `benitoite_check` was confirmed to be negligible compared with LLM response time (2026-10-18. [Benitoite integration](../04-benitoite/04-01-benitoite-integration.md), "Why the language implementation is not embedded as a library"). Evaluations record the total time spent starting the language implementation separately for each session.

### Measurement method

[Decision]

- Executable size is measured whenever a dependency crate is added and at the completion of each stage, and is recorded in the measurement records under `docs/` together with the commit. Which crates occupy the size is investigated with `cargo bloat` or similar.
- For time, repeat the same measurement at least 10 times and record the median and maximum. The measurement tool is `tools/perf/measure.py` (the measurement runs `tests/perf_measure.rs`).
- For memory, measure the maximum resident set size with `/usr/bin/time -l` (macOS). The resident set size while waiting is measured after startup reaches a state waiting for input, using the resident set size at that point (such as `ps` `rss`).
- Size records include the target environment, Rust version, the `Cargo.lock` commit, enabled features, and build settings, so that the measurement can be repeated under the same conditions. The `grep` measurement includes the total size and the number of excluded files in addition to the file count, and the state of the file system cache (first or second run).
- Streaming and long-session measurements use the mock provider ([Testing](../07-quality/07-01-testing.md), "Mock providers") to stream fixed responses at a fixed rate. Rationale: To remove timing variation of real providers and measure only the harness's time.

### Design choices for speed

The following design choices specified in other chapters of this document affect speed.

- Build with threads instead of an async runtime ([Crate structure](06-01-crate-structure.md), "Threads and async"). There is no runtime initialization time at startup.
- Run read tools in parallel ([Agent loop](../01-agent/01-01-agent-loop.md), "Tool execution"). Starting read tools in the middle of a response stream is not implemented yet ([Unimplemented proposals](../proposals.md#starting-read-tools-during-a-response)).
- Do not break the prompt cache ([Context management](../01-agent/01-04-context.md), "Context structure"). A cache hit makes the provider start responding earlier.
- Reduce round trips with the check after write ([Tools](../01-agent/01-03-tools.md), "Check after write (restricted mode)").
- Do not re-read unchanged files in rewind records ([Sessions](../01-agent/01-05-sessions.md), "Rewind").

`opt-level` was set to `"s"` after measuring both size and the times above (2026-10-19. [Crate structure](06-01-crate-structure.md), "Build settings"). The measurement results from 2026-10-19 are in [the implementation plan record](../../plan/results/P5-perf.md). At the time, only the time to show streaming deltas missed the goal because of input waits of up to 33 ms during processing; on 2026-11-16 we changed event waits to be triggered immediately by a self-pipe, and `stream_delta_ms` (10 runs, 200 samples) met the 16 ms goal with a median of 1.361 ms and a maximum of 1.874 ms.
