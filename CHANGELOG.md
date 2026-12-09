# Changelog

Japanese translation: [CHANGELOG-ja.md](CHANGELOG-ja.md)

This document records the user-visible changes to `benitoiteh`. Version numbers match the version of the Benitoite language implementation, and each release assumes that version of the language implementation. Each section heading also shows the codename, which is the name of the default branch with its first letter capitalized (`Gamou`).

## 0.0.15 (Gamou)

This is the first public release. It is a source-only release, and no prebuilt executables are distributed. It requires Benitoite 0.0.15 or later; the conditions on `formats` in `--version=json` are given in [Requirements](README.md#requirements).

### Modes

`benitoiteh` provides two modes.

- **Restricted mode** limits the LLM to writing `.bnt` files, checking and running Benitoite scripts, and reading files in the project. It can also create a project, fetch web pages, and write the root `package.bnt`; creating a project, writing `package.bnt`, and fetching a domain not in the user's settings list are subject to confirmation. It has no shell tool and cannot start language implementations other than Benitoite. It provides Benitoite tools for checking, running, testing, scratch scripts, dependency-record updates, diagnostic explanations, and reference documents.
- **Normal mode** provides shell and file-editing tools inside an OS sandbox, as well as the Benitoite tools for checking, diagnostic explanations, and reference documents.
- The mode is chosen at startup and does not change during a session. Restricted mode is the default unless `default_mode` in the user settings says otherwise. See [Modes](docs/design/01-agent/01-02-modes.md).

### Benitoite integration

- `benitoiteh` finds the `benitoite` executable and checks its version and the `formats` in `--version=json` before use.
- It obtains the bundled Skill from the language implementation, and takes the declared effects from the inspection report (`check --report=json`) for pre-run confirmation, the sandbox policy, and `--allow-effects`.
- It passes the language implementation's exit status and diagnostics to the LLM, and provides tools for reference documents and diagnostic explanations. See [Benitoite integration](docs/design/04-benitoite/04-01-benitoite-integration.md).

### Providers

- Three adapters are available: `anthropic-messages`, `openai-responses`, and `openai-chat`; they cover the Anthropic Messages API, the OpenAI Responses API, the OpenAI Chat Completions API, and compatible endpoints.
- The provider layer supports streaming, tool calls, reasoning content, images in tool results, token usage, and stop reasons, and uses prompt caching where the provider supports it.
- Users can use a ChatGPT plan by configuring `kind = "openai-responses"` with `auth = "chatgpt"`, then running `benitoiteh login chatgpt`; provider settings select the adapter, model, base URL, reasoning effort, and an API key reference. See [Provider layer](docs/design/02-providers/02-01-provider-layer.md).

### Sandboxes and approvals

- The tools apply an OS sandbox (Seatbelt on macOS; bubblewrap, Landlock, and seccomp on Linux) to their child processes; restricted mode refuses to start without the sandbox, and normal mode runs a command without the sandbox only when the user selects `danger-full-access`, passes `--no-sandbox` because the sandbox cannot be applied, or approves `escalate`.
- In restricted mode, a script runs after confirmation when its declared effects go beyond those confirmed in the session, and scratch scripts within the auto-run effects run without confirmation.
- Creating a project, fetching a domain not in the user's settings list, updating `package.bnt`, and writing under `.agents` are also subject to confirmation.
- Normal mode defaults to a `workspace-write` sandbox, an `on-request` approval policy (`never` in `exec`), and no network access; by default only requests outside the sandbox are confirmed.
- The project's Skills, plugins, and templates, and the project settings `model`, are used only after the user trusts the project.
- Secret input for passwords and passphrases is mediated only in interactive normal mode, for commands approved to run outside the sandbox or under `danger-full-access`, and the answer stays out of the LLM context, tool results, and records.
- The network relay limits destinations only for `[normal] network = "proxy"` and restricted-mode runs that confirmed `Http.Connect` without `Http.Listen`; `network = true` and `Http.Listen` allow all IP communication.
- Protected paths block writes from inside the sandbox to `.git`, `.benitoiteh`, and `.agents`; the protected range is narrower on Linux, and the `write` and `edit` tools are subject to confirmation for each write under `.agents`.
- The [security model](docs/design/03-safety/03-01-security-model.md) and [Security scope](README.md#security-scope) in the README describe the exceptions and limits.

### Interfaces

- The interactive screen streams responses, shows a status line, asks for confirmation on a framed screen, accepts secret input, and provides `/` commands.
- With `[tui] submit = "ctrl-enter"`, Enter inserts a newline in the input field, and Ctrl+Enter and Ctrl+J send a request (the default is Enter to send). See [Interactive screen](docs/design/05-interface/05-02-tui.md), "Input handling".
- `benitoiteh exec` processes one request non-interactively and reports results through its exit status, standard output and error, or JSON Lines (`--json`).
- `benitoiteh acp` speaks ACP (JSON-RPC 2.0) over standard input and output for editor integration.
- `benitoiteh doctor`, `sessions`, `login`, and `logout` support checks of the language implementation, the OS sandbox, and the provider settings, as well as session listing and ChatGPT authentication. See [CLI and settings files](docs/design/05-interface/05-01-cli.md), [Interactive screen](docs/design/05-interface/05-02-tui.md), and [ACP](docs/design/05-interface/05-03-acp.md).

### Sessions and context

- Sessions are recorded as JSON Lines and can be resumed with `--resume` or `--continue`. `/rewind` rewinds, `/fork` copies a branch, and `/export` writes the conversation out. The session tree keeps branches in one record.
- Context management reads project instruction files (normal mode only), user and project Agent Skills, and plugins, and estimates the context size.
- Compaction replaces older context with a summary, including overflow compaction when the provider reports a context overflow. Reasoning content is sent back only to the destination that created it. See [Sessions](docs/design/01-agent/01-05-sessions.md) and [Context management](docs/design/01-agent/01-04-context.md).

### Evaluation tools

- Evaluation tools cover Benitoite tasks, normal-mode tasks, and safety property tasks, and compare harnesses on the same tasks.
- Tests use a mock provider; the evaluation tools record task results and metrics from trials.
- Measurement tools cover executable size and speed. See [Testing](docs/design/07-quality/07-01-testing.md), [Evaluation](docs/design/07-quality/07-02-evaluation.md), and [Performance](docs/design/06-impl/06-02-performance.md).

`benitoiteh` is a prototype; known limitations and unimplemented proposals are in [proposals.md](docs/design/proposals.md).
