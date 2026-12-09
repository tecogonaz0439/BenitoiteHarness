# Mapping to the pre-study

This appendix lists how the prototype design handles the decisions and open items of the Benitoite pre-study. ADR refers to the copy of the Benitoite first-release design document (`docs/archive/2026-10-09-design-first-release/decisions/` at tag `v0.0.7`; unchanged from `v0.0.6`). "Topic" in the tables refers to the title of a Benitoite docs/todo item (non-public). The numbers of closed items are not kept; only open items are cited in the form "(TODO-nnn in docs/todo)".

The handling column has the following meanings.

- **Inherit**: The prototype also follows that decision.
- **Change**: The prototype takes a different form. The reason is given.
- **Not applicable**: The prototype's conditions have no corresponding target.
- **Later**: Not included in the prototype's scope, or decided after evaluation.

## ADR

| ADR | Key decisions | Handling | Prototype chapter |
|---|---|---|---|
| 0194 | Build a TUI and an in-house coding agent, and check and run through server mode. Use existing OSS for the LLM client and TUI components | Change (do not go through server mode). Change the LLM API client to an in-house adapter on top of HTTP and TLS OSS. Use OSS for TUI components (`crossterm`) | 00-01, 02-01, 06-01 |
| 0340 | Providers are OpenAI-compatible (Chat Completions and Responses), Sign in with ChatGPT, the Anthropic Messages API, and the Gemini API. Do not consider signing in with a Claude subscription as a candidate | Inherit. Sign in with ChatGPT and the dedicated Gemini adapter are later (the dedicated Gemini adapter was made an undecided question on 2026-12-05 (TODO-491 in docs/todo)) | 02-01 |
| 0341 | A library that wraps the agent CLI (a feature separate from the agent harness) | Not applicable | — |
| 0342 | The agent harness comes after server mode. Do not build a path that runs on a version without server mode | Change (run without server mode, and `benitoiteh` applies the OS sandbox) | 00-01, 03-02 |
| 0343 | A per-user TOML settings file. Multiple providers, a default provider, switching with options. Per-role models are out of scope. Place it at a fixed location and do not search for it | Inherit. Change the subcommand name (`benitoite agent`) (a separate executable) | 05-01 |
| 0344 | Operation scope is (γ). Can write only `.bnt`. Creating projects and scratch scripts. Tool list. Do not give it a shell, reads and writes outside the project, or external MCP servers | Inherit in restricted mode. Change tool names and shapes and do not provide `ask_user`. Normal mode has a shell | 01-02, 01-03 |
| 0345 | Receive pre-run confirmation on the harness screen; the LLM cannot skip it. Separate from server mode approval. Auto-run effects for scratch scripts. Non-interactive `--allow` | Inherit. The relationship to server mode approval is not applicable. Add `State`, `Process.Exit`, and `Log` to auto-run effects, and limit the readable range at runs without confirmation with the sandbox. Change non-interactive handling so that when a run exceeds the range, the reason is returned to the LLM | 03-03 |
| 0346 | Connect directly to the daemon's communication port. Align tool shapes with MCP tools | Change (start the language implementation's CLI). Aligning tool shapes is later (TODO-401 in docs/todo) | 04-01, 01-03 |
| 0347 | Add `web_fetch`; domains in the list need no confirmation, and other domains are confirmed per domain. GET only, no cookies, a size limit | Inherit. Add rules for redirects and private addresses | 01-03 |
| 0348 | Rewind records the whole project state and restores it. Git tools use a git library and do not start hooks | Inherit rewind (the record format does not use git). Git tools are later (TODO-399 in docs/todo) | 01-05 |

## TODO (Benitoite docs/todo)

| Topic | Handling | Prototype chapter |
|---|---|---|
| Purpose and when to build | Inherit the purpose. Change the timing (the same as ADR 0342). On 2026-12-07, it was decided that the language implementation does not have its own agent harness and that `benitoiteh` takes that role (00-03) | 00-01, 00-03 |
| TUI screen layout and the relationship to the approval screen | Define the screen layout. The relationship to the approval screen is not applicable | 05-02 |
| Features needed for tests using an LLM | Answer with non-interactive execution and the summary record. Replacing the documents returned by `read_reference` (the prototype's `benitoite_reference`) is later | 01-05, 07-02 |
| Escapes remaining in the restrictions and their cost | Close the escape in the language (`Process.Run`) with the OS sandbox. Limiting targets within permitted effects is later (TODO-494 in docs/todo) | 01-02, 03-02 |
| Providers to adopt, build order, and crates to use | Build the three adapters first. Do not use LLM API client crates (`async-openai`, `genai`, and so on) and assemble requests ourselves | 02-01 |
| Self-hosting, cloud infrastructure, and Foundation Models | Handle later (TODO-500 in docs/todo) | — |
| Confirming facts about providers | The range needed for the prototype is handled as ledger items (TODO-421 and TODO-422 in docs/todo) | 02-01 |
| Providers that go through the Claude Code CLI | Handle later (TODO-500 in docs/todo) | — |
| Storing and showing authentication information | Build key references (environment variables and commands) and display of what is sent. A key store is later (TODO-424 in docs/todo) | 02-01, 01-04 |
| Settings file and per-project settings file | Inherit (countermeasure (a), which limits the fields that can be written) | 05-01 |
| Operation scope and tools, work flow and context management | Inherit and change tools. Inherit the check-fix count limit (10). Provide compaction and resume | 01-01, 01-03, 01-04 |
| Pre-run confirmation and non-interactive permission | The same as ADR 0345 | 03-03 |
| Daemon connection and tool shapes | The same as ADR 0346 | 04-01 |
| Web fetching | The same as ADR 0347. The default list is empty | 01-03 |
| Content to send and files that tend to contain secrets (TODO-138 in docs/todo) | Define the list of files not read and the output limits. A mechanism to hide secrets from output is later | 01-03 |
| Interactive operations | Define `/` commands and cancellation. Keep input history per project (05-02, "Input handling") | 05-02, 01-01 |
| Rewind and git operations | The same as ADR 0348. Add normal-mode `bash` to the recorded points | 01-05 |
