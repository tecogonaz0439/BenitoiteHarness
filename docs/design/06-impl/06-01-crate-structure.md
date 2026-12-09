# Crate structure

- Status: Final
- Open items: (TODO-492 in docs/todo)

## Purpose and scope

This chapter specifies the structure of the prototype source code (workspace, modules, threads), how dependency crates are chosen and which crates are used, build settings, and lints and implementation conventions. Performance goals and measurement methods are specified in [Performance](06-02-performance.md).

## Background

- The prototype is written in Rust 1.100.1 (`rust-toolchain.toml`), edition 2024.
- The Benitoite language implementation is written in Rust 1.100.1 (`rust-toolchain.toml`), edition 2024, and forbids `unwrap_used`, `expect_used`, `panic`, `indexing_slicing`, `arithmetic_side_effects`, and so on in `[workspace.lints]` ([Benitoite Cargo.toml](https://github.com/tecogonaz0439/Benitoite/blob/v0.0.15/Cargo.toml)). Dependency crate versions are pinned with `=`, and licenses are checked with `cargo-deny` ([Benitoite deny.toml](https://github.com/tecogonaz0439/Benitoite/blob/v0.0.15/deny.toml)).
- The Benitoite language implementation uses `ureq` for HTTP, `rustls` and `rustls-graviola` for TLS, `rustix` for file operations, `serde_json` for JSON, `regex` for regular expressions, and `sha2` for SHA-256 ([Benitoite workspace Cargo.toml](https://github.com/tecogonaz0439/Benitoite/blob/v0.0.15/Cargo.toml)).
- Codex CLI consists of about 150 crates and about 2.08 million lines of Rust, including V8, SQLite, and Starlark. The zstd-compressed release package for aarch64 macOS is 71 MB ([Prior art](../08-appendix/08-01-prior-art.md)). The prototype does not aim for this scale.

## Specification

### Workspace and crate

[Decision] The workspace contains one crate, `crates/benitoiteh` (library and executable). This is the same shape as the Benitoite language implementation. Rationale: At the prototype's scale (expected to be tens of thousands of lines), splitting crates offers little build-time benefit, and when deciding on merging it is easier to choose between moving one crate into the Benitoite workspace and importing the modules into the language implementation. The test tool (the small program `crates/sandbox-probe` that the OS sandbox tests start) is placed in the workspace as a separate crate because it does not go into the prototype executable ([Implementation plan](../../plan/10-interfaces.md)). The tools in `crates/benitoiteh/examples/` that update evaluation, measurement, and test materials are also not included in the prototype executable or distribution.

### Modules

[Decision]

| Module | Role | Chapter |
|---|---|---|
| `cli` | Argument parsing, subcommand dispatch, entry points for `__sandbox`, `__session`, and `__image` | 05-01, 03-02 |
| `config` | Loading and validating user and project settings files, recording project trust, environment rules, writable-root check | 05-01, 03-01, 03-02 |
| `agent` | Agent loop, events, limits, loop detection, compaction | 01-01, 01-04 |
| `context` | Assembling the system prompt and tool definitions, environment information, instruction files, Skills and plugins, context size estimation | 01-04 |
| `provider` | Common model, SSE reading, three adapters, image conversion | 02-01 |
| `tools` | Tool definition and execution, path checks, files not read, output truncation, image resizing | 01-03 |
| `benitoite` | Discovering the language implementation and checking its features, startup, diagnostic conversion, reading the inspection report, Skill documents obtained from the language implementation | 04-01 |
| `sandbox` | Policy, macOS Seatbelt, Linux bubblewrap and Landlock and seccomp, denial detection, network relay | 03-02 |
| `approval` | Confirmation rules and records | 03-03 |
| `auth` | Obtaining and storing ChatGPT authorization, revocation | 02-01, 05-01 |
| `askpass` | Mediating secret input for commands outside the sandbox | 03-04 |
| `session` | Records, resuming, session tree, export, session temp directory | 01-05 |
| `rewind` | Recording rewind points and restoring the project from records | 01-05 |
| `safe_fs` | Opening files relative to a directory descriptor of a root in the range without leaving the range, and file operations | 01-03 |
| `http` | HTTP and TLS configuration, reading and aborting streaming responses, replacing name resolution | 02-01, 01-03 |
| `ui` | Interactive screen, `exec` output, ACP input and output | 05-01, 05-02, 05-03 |
| `prompts/` (files) | English system prompts and tool descriptions. Embedded with `include_str!` | 01-04 |

The dependency direction is to be `cli` → (`ui`, `agent`) → (`context`, `provider`, `tools`, `approval`, `session`) → (`benitoite`, `sandbox`) → (`config`, `safe_fs`, `http`), and no module is to depend in the reverse direction. The implementation has dependencies that violate this direction (TODO-492 in docs/todo). `auth`, `askpass`, and `rewind` are not assigned a layer in this chain. In the implementation's `use` statements, all three fall in the same layer as `provider`, `tools`, and `session` (`auth` uses `http`, `rewind` uses `safe_fs`, and `askpass` uses `sandbox` and `benitoite`). Even with this placement, the dependency from `config` to `askpass` is in the reverse direction (TODO-492 in docs/todo). `safe_fs` and `http` were split out to gather, respectively, the main process's range-limited file operations and HTTP communication in one place each (Rationale: If tools, rewind, and `web_fetch` each wrote the same rules separately, the rules could diverge). `agent` does not know `ui` and only sends events.

### Threads and async

[Decision] Build with OS threads and `std::sync::mpsc` channels instead of an async runtime (such as tokio).

| Thread | Role |
|---|---|
| Main thread | Drawing the screen and reading terminal input |
| Agent thread | The agent loop. Receives requests, steering, cancellation, and confirmation answers from the main thread, and sends events |
| Stream thread | One per HTTP request to the provider. Reads the HTTP response and sends streaming events to the agent thread |
| Tool threads | Created as needed with `std::thread::scope` for each parallel execution section |
| Child process reader threads | Read the child process's standard output and standard error |

Rationale: The prototype handles only one HTTP stream, a few child processes, and the terminal at the same time. At this scale, threads consume few resources. Adding an async runtime and a matching HTTP client (`reqwest` and so on) makes the executable larger. Codex CLI is built on tokio and raises the recursion limit and stack size for huge futures ([Prior art](../08-appendix/08-01-prior-art.md)).

Cancellation is done with a cancellation flag held by the agent thread (an atomic boolean) and signals to child processes. HTTP reception is aborted by closing the socket ([Provider layer](../02-providers/02-01-provider-layer.md), "HTTP communication").

The TLS cryptography implementation `graviola` (0.4.1) requires the CPU's ADX instruction on x86_64 and panics on CPUs that lack it (`graviola-0.4.1/src/low/x86_64/cpu.rs`). The Benitoite language implementation uses the same implementation. Apple's `container` Rosetta does not have ADX, so x86_64 TLS tests cannot run there ([Implementation plan](../../plan/00-common.md), "Checks").

The channels from stream threads to the agent thread and from child process reader threads are bounded (`std::sync::mpsc::sync_channel`). Rationale: When the receiver is slow, make the sender wait and bound the amount accumulated in memory.

### Dependency criteria

[Decision] Dependency crates are chosen by the following criteria.

1. Prefer crates that the Benitoite language implementation already uses when they can serve the same function. Rationale: Dependencies do not increase when merging.
2. Disable default features and enable only the features that are needed.
3. Restrict licenses to those in the allow list of Benitoite's `deny.toml` (MIT, Apache-2.0, ISC, BSD-3-Clause, Apache-2.0 WITH LLVM-exception, Zlib, Unicode-3.0).
4. Avoid crates that build C code. Rationale: Do not increase build environments and keep cross builds simple.
5. Measure and record the release build executable size before and after adding ([Performance](06-02-performance.md), "Measurement method").

[Decision] This project checks dependency crate licenses and advisories with `cargo-deny` ([Testing](../07-quality/07-01-testing.md), "Checks to pass before completion").

### Dependency candidates

[Decision] The following crates are used, with versions pinned with `=` (`crates/benitoiteh/Cargo.toml`). The versions were chosen from the latest stable release at the time of addition.

| Use | Crate | Version | Notes |
|---|---|---|---|
| HTTP | `ureq` | 3.4.2 | Same as Benitoite. Uses the `rustls-no-provider` and `platform-verifier` features |
| TLS | `rustls`, `rustls-graviola`, `graviola` | 0.23.46, 0.4.0, 0.4.1 | Same combination as Benitoite. Certificate verification is done by `ureq`'s `platform-verifier` |
| JSON | `serde`, `serde_json` | 1.0.229, 1.0.151 | Default features disabled |
| TOML | `toml` | 1.1.8 | Default features disabled; uses only `std`, `parse`, and `serde` |
| Terminal | `crossterm` | 0.29.0 | Uses only `events` and `bracketed-paste` |
| Character width | `unicode-width` | 0.2.2 | Screen drawing (`cjk` feature) |
| Diff | `similar` | 3.2.0 | Diff display for `write` and `edit` |
| File traversal and `.gitignore` | `ignore`, `globset` | 0.4.33, 0.4.20 | `glob`, `grep`, and rewind records |
| Regular expressions | `regex` | 1.13.1 | Same as Benitoite |
| SHA-256 | `sha2` | 0.11.0 | Rewind records. Same as Benitoite |
| OS calls | `rustix` | 1.1.6 | Process groups, signals, `no_new_privs`. Same as Benitoite |
| Signals | `signal-hook` | 0.4.5 | Receiving interruption requests |
| Secret wiping | `zeroize` | 1.9.1 | Wipe secret input and ChatGPT tokens from memory |
| Random numbers | `getrandom` | 0.4.3 | Session IDs. Same as Benitoite |
| Landlock | `landlock` | 0.4.7 | Linux only |
| seccomp | `seccompiler` | 0.5.0 | Linux only. Same as Codex CLI |
| Linux system calls | `libc` | 0.2.190 | Linux only. System call numbers and constants for seccomp rules |
| Image resizing | `image` | 0.25.10 | Default features disabled; uses only `png` and `jpeg`. `read` resizes PNG and JPEG images that exceed the limit ([Tools](../01-agent/01-03-tools.md), "Reading image files") |

The following are not used. `tokio` and async HTTP clients (above), `clap` ([CLI and settings files](../05-interface/05-01-cli.md), "Command-line forms"), `ratatui` ([Interactive screen](../05-interface/05-02-tui.md)), tokenizers ([Context management](../01-agent/01-04-context.md), "Estimating context size"), crates that convert HTML to text (`web_fetch` conversion is done by a small in-house conversion that removes tags and keeps paragraphs, headings, lists, and `pre`), and date-time crates (record times use only UTC and are formatted in-house).

### Build settings

[Decision] Release builds use the following settings (`opt-level` decided by the designer on 2026-10-19).

```toml
[profile.release]
opt-level = "s"
lto = "fat"
codegen-units = 1
panic = "abort"
strip = "symbols"
```

- `panic = "abort"` makes the executable smaller by removing unwinding code. The Benitoite language implementation catches panics at a boundary and therefore uses `panic = "unwind"`, but the prototype treats a panic as a defect and does not catch it. On a panic, a panic hook restores the terminal state (input mode, cursor), writes one line to the session record, and then exits.
- `opt-level` is set to `"s"` (prioritize size) because the 2026-10-19 measurement ([Results](../../plan/results/P5-perf.md)) showed that the executable is 18% smaller than with `3` (4.68 MiB instead of 5.72 MiB), and time and memory differences stayed within variation except for repeated `grep` (about 9% slower, still about one fifth of the 1-second goal). The Linux x86_64 build is 7.74 MiB with `3`, leaving room within the size goal (8 MiB).

### Lints and implementation conventions

[Decision] `[workspace.lints]` forbids the same items as the Benitoite language implementation and additionally sets `unsafe_code` to `forbid`. Rationale: The prototype applies the OS sandbox in a sandbox helper, so `unsafe` is not needed ([OS sandbox](../03-safety/03-02-sandbox.md), "How the sandbox is applied"). `unsafe` inside dependency crates is outside this rule.

Linux namespaces are created by the user-installed bubblewrap, so the prototype code does not call functions that create namespaces ([OS sandbox](../03-safety/03-02-sandbox.md), "How the sandbox is applied"). The `rustix` functions that create namespaces are `unsafe` (`unshare` has been deprecated since 1.1.0 and was replaced by the `unsafe` `unshare_unsafe`). If a situation that needs `unsafe` arises, stop the work and ask the designer for an exception (`AGENTS.md`, "Implementation conventions"). Do not replace an `unsafe` function with a safe function in another crate just to satisfy the rule.

[Decision] Child processes started on macOS go through the `sandbox::spawn` functions (`spawn`, `output`, `status`), and processes are started one at a time under a single lock (the designer decided on 2026-11-05). The lock is held only during the spawn call and is not held while waiting for the child to finish. Rationale: The macOS Rust standard library marks pipes close-on-exec after creating them, so if another thread starts a process in between, that child inherits the pipe. `Command`'s standard input/output pipes are created inside spawn, so avoiding overlapping spawns closes this gap. Linux-only spawns (inside the bubblewrap helper and so on) use `pipe2` to set the flag atomically and do not take the lock. Overlap with descriptors created outside spawn, such as sockets, is not closed by this lock ([OS sandbox](../03-safety/03-02-sandbox.md), "Policy elements").

Implementation conventions (not using panic, where to place messages, how to write comments, and so on) follow "Implementation conventions" in the repository's `AGENTS.md`.

### Target environments

[Provisional] The prototype build targets are `aarch64-apple-darwin`, `x86_64-unknown-linux-musl`, and `aarch64-unknown-linux-musl`. Linux builds use musl static linking to match the Benitoite language implementation's targets and to avoid depending on the C standard library version when distributing.

[Decision] The first release of `benitoiteh` (v0.0.15) is source only and does not distribute prebuilt executables (the designer decided on 2026-12-05). Whether later versions distribute executables is decided for each version.
