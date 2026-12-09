# BenitoiteHarness

Japanese translation: [README-ja.md](README-ja.md)

BenitoiteHarness is a prototype of a coding-agent harness for [Benitoite](https://github.com/tecogonaz0439/Benitoite), a statically typed functional scripting language. The executable is named `benitoiteh`.

The harness has two modes:

- **Restricted mode**: the agent may only write, check, and run Benitoite scripts and read files in the project. It has no shell tool and cannot start interpreters of other scripting languages (sh, Python, ...). After confirmation, it may also create a project, fetch web pages, and write the root `package.bnt`.
- **Normal mode**: the agent behaves like an ordinary coding-agent harness, with a shell tool and file-editing tools, inside an OS sandbox.

## Status

This is a prototype. It includes both modes, the three provider adapters, the macOS and Linux sandboxes, approvals, the interactive screen, non-interactive `exec`, ACP, session recording and resume, compaction, project skills, and the evaluation tools. Compaction evaluation and the decision on the planning tool remain. The [design document](docs/design/README.md) describes only implemented behavior; a Japanese translation is in [docs/ja/design/](docs/ja/design/README.md). Unimplemented proposals are in [proposals.md](docs/design/proposals.md). Open and unverified issues are managed in the non-public TODO ledger (docs/todo) as TODO-nnn; the ledger is not linked from this repository. See also the [implementation plan and task status](docs/plan/README.md) (in Japanese) and [evaluation summaries](tools/skill-eval/results/) (in Japanese). See [CHANGELOG.md](CHANGELOG.md) for user-visible changes.

The [documentation index](docs/README.md) (in Japanese) links to the shared development workflow. For security reports, see [SECURITY.md](SECURITY.md).

## Requirements

- macOS on arm64, or Linux on x86_64 or aarch64. Windows is not supported.
- Rust 1.100.1 (see `rust-toolchain.toml`). The prototype is built from source; no prebuilt binaries are distributed.
- A Benitoite processor (`benitoite`) whose `--version=json` `formats` contains `sourcePaths`, `importRoot`, and `httpProxy` (0.0.15 or later). On Linux the processor must be statically linked. `benitoiteh` finds it through `[benitoite] path` in the configuration file, or else through `PATH`. A shell script that wraps the processor cannot be used.
- For restricted mode on Linux: bubblewrap 0.8.0 or later (default `/usr/bin/bwrap`), Landlock ABI 3 or later, seccomp, and unprivileged user namespaces. Restricted mode refuses to start when these are not available. See [OS sandbox](docs/design/03-safety/03-02-sandbox.md) for the exact checks.

## Build

```sh
cargo build --release
```

The executable is `target/release/benitoiteh`. The checks that must pass before completion are described in [testing](docs/design/07-quality/07-01-testing.md); `scripts/check.sh` runs them.

## Configure

The user configuration file is `$XDG_CONFIG_HOME/benitoiteh/config.toml`, or `~/.config/benitoiteh/config.toml` when `XDG_CONFIG_HOME` is unset. The same location is used on macOS. A minimal example:

```toml
default_provider = "anthropic"

[providers.anthropic]
kind = "anthropic-messages"
model = "claude-opus-5-5"
api_key = { env = "ANTHROPIC_API_KEY" }

[benitoite]
path = "/path/to/benitoite"
```

The three adapter kinds are `anthropic-messages`, `openai-chat`, and `openai-responses`. For a ChatGPT subscription, configure `kind = "openai-responses"` with `auth = "chatgpt"`, then run `benitoiteh login chatgpt`. The full set of keys and defaults is in [CLI and configuration](docs/design/05-interface/05-01-cli.md).

## First run

Run `benitoiteh doctor` first; it checks the processor, the OS sandbox, and the provider configuration. Then use one of:

- `benitoiteh` for the interactive screen,
- `benitoiteh exec "<request>"` for one non-interactive request,
- `benitoiteh acp` to speak ACP (JSON-RPC 2.0) over standard input and output.

See [CLI and configuration](docs/design/05-interface/05-01-cli.md) for the complete command line, exit statuses, and the `exec` output.

## Modes

The default mode is restricted. Restricted mode asks for approval before it runs a script and confines the processor with the OS sandbox. Normal mode defaults to a `workspace-write` sandbox, an `on-request` approval policy, and no network access. Use `--sandbox danger-full-access` to run commands without the OS sandbox (no restriction on reads, writes, network, or programs), or `--no-sandbox` to run normal mode without the sandbox when the sandbox is unavailable. The mode cannot be changed during a session. See [modes](docs/design/01-agent/01-02-modes.md) and [approval](docs/design/03-safety/03-03-approval.md).

## Security scope

The [security model](docs/design/03-safety/03-01-security-model.md) is the authoritative description. It does not guarantee that the agent does what the user intended; approvals and the sandbox only constrain which operations are performed. Approving `Process.Run` is equivalent to allowing everything the sandbox permits. On Linux, protected paths are narrower than on macOS: nested repositories created during a run are not protected. Commands that run outside the sandbox (`danger-full-access`, `--no-sandbox`, or an approved `escalate`) run with the user's privileges; on macOS they can read the provider key from the `benitoiteh` process through `sysctl`.

## License

Licensed under either of the [Apache License, Version 2.0](LICENSE-APACHE) or the [MIT License](LICENSE-MIT), at your option (`MIT OR Apache-2.0`).

Copyright (c) 2026 tecogonaz and BenitoiteHarness contributors
