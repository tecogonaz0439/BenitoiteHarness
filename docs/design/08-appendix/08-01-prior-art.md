# Prior art

This appendix summarizes the confirmed facts about the three harnesses that the prototype design referred to (Codex CLI, Pi Coding Agent, and DeepSeek Harness), and what the prototype adopted and did not adopt. The facts were confirmed by reading the source at the following commit of each repository on 2026-10-16 (read from shallow clones; not built or run). Facts from secondary material (articles and so on) are marked as such.

| Harness | Repository | Commit | Language |
|---|---|---|---|
| Codex CLI | <https://github.com/openai/codex> | `a45b8ccb016fb74f63a6bc29e701568e387cbe38` (2026-10-16. The latest release is `rust-v0.163.0`) | Rust |
| Pi Coding Agent | <https://github.com/earendil-works/pi> (`packages/coding-agent`) | `4954d760504c11df9b2cbdc040346107b6a8153d` (2026-10-15. The package version is 1.3.0) | TypeScript |
| DeepSeek Harness | <https://github.com/deepseek-ai/deepseek-harness> | `86a402200d95fecef4529d969836f1fe13c6cb0d` (2026-10-15. `0.2.1-alpha.4`) | TypeScript |

`https://github.com/badlogic/pi-mono` is redirected to `earendil-works/pi` and returns the same latest commit, so it is the same repository that moved.

The "Comparison of compaction designs" below was studied on 2026-11-05 with different commits and additional harnesses.

## Codex CLI

### Scale and design (Codex CLI)

- It consists of about 150 crates and about 2.08 million lines of Rust. A single executable `codex` restarts itself as a helper, and also serves as the Linux sandbox helper and performs `apply_patch` work.
- The release build settings are `lto = "thin"` and `codegen-units = 4`, and neither `panic = "abort"` nor a size-first `opt-level` is used (`codex-rs/Cargo.toml`). The sizes of the release packages are 71 MB with zstd and 100 MB with tar.gz for aarch64 macOS, and 81 MB with zstd for x86_64 Linux (musl) (the GitHub release API, `0.163.0`). The size of the uncompressed executable was not confirmed.
- It includes V8, SQLite, Starlark, and OpenTelemetry. In the commit examined, many models run in "code mode", and the JavaScript written by the model runs on V8 and calls tools from inside it.
- In the commit examined, there is no Chat Completions wire format, no `shell`, `read_file`, `list_dir`, or `grep_files` tools, and no list of safe command permissions. This differs from the design described in many articles.

### Agent loop

- It sends requests to the Responses API with `store: false`, `stream: true`, `parallel_tool_calls: true`, encrypted reasoning content, and the thread ID in `prompt_cache_key`.
- It starts executing tool calls when it has finished receiving the items of the response. Tools that may run in parallel take a read lock, and `apply_patch` and so on take a write lock. Results are added to the conversation in call order, and a call without a result is filled with a "cancelled" result.
- Requests are retried 4 times and streams 5 times, with the interval doubling from 200 ms. The upper limit on the time without the next SSE data is 300 seconds. There is no turn limit.

### Tools

- `exec_command` runs one command string as `[shell, -lc, cmd]`. It empties the environment, then sets `NO_COLOR=1`, `TERM=dumb`, `PAGER=cat`, and so on, and makes standard input `/dev/null`.
- `apply_patch` is a free-form tool whose shape is limited by a Lark grammar (`codex-rs/core/assets/tools/apply_patch.lark`), and expresses changes with lines such as `*** Begin Patch`, `*** Update File:`, and `@@`. Matching is performed in four stages: exact match, match with trailing whitespace removed, match with leading and trailing whitespace removed, and match with Unicode punctuation folded.
- Tool output is truncated by a single rule that keeps the beginning and end and removes the middle, and at most about 10,000 tokens are passed to the model.

### Sandbox and approval

- On macOS, it starts `/usr/bin/sandbox-exec` at a fixed path and uses a policy that starts from `(deny default)`. Writable roots are passed with the argument `-D WRITABLE_ROOT_i=<path>` and are not embedded in the policy text. Inside the writable roots, it protects `.git`, `.codex`, `.agents`, and `.aws`. The policy permits `process-exec` widely (`codex-rs/sandboxing/src/seatbelt.rs`).
- On Linux, bubblewrap creates the namespaces and the filesystem view, and inside it the program restarts itself and applies `no_new_privs` and seccomp. When the network is not available, seccomp denies creating, connecting, and listening on sockets other than Unix domain sockets, and always denies `ptrace` and `io_uring` (`codex-rs/linux-sandbox/src/seccomp.rs`). Landlock remains as an old path, and Codex CLI moved to bubblewrap because Landlock cannot separate the Unix sockets of its own app server. The construction of protected paths inside the writable roots (such as blocking a `.git` that does not exist yet) was examined again on 2026-10-17 at a new commit ([Record of the Linux sandbox study](08-04-linux-sandbox.md)).
- The approval policies are `untrusted`, `on-request` (default), `granular`, and `never`. The model requests execution outside the sandbox with the tool arguments (`sandbox_permissions` and `justification`), and the user approves.
- Whether the sandbox denied an operation is judged from the exit status, words in the output (`operation not permitted` and so on), and Linux's `SIGSYS` (`codex-rs/sandboxing/src/denial.rs`).
- Command rules (Starlark) can save the prefix rules the user allowed, but do not let rules for interpreters and startup tools (`bash`, `sh -c`, `node -e`, `env`, and so on) be saved (`BANNED_PREFIX_SUGGESTIONS` in `codex-rs/core/src/exec_policy.rs`).

### Context and records

- The base instructions are about 21 KB (`codex-rs/protocol/src/prompts/base_instructions/default.md`).
- `AGENTS.md` is read by walking from the repository root to the working directory, up to 32 KiB in total. In each directory, it looks at `AGENTS.override.md`, `AGENTS.md`, and the names added by the setting `project_doc_fallback_filenames` in that order, and reads only the first one found (`codex-rs/core/src/agents_md.rs`).
- It compacts when the context reaches 90% of the limit. The token count is estimated by adding, to the last API report, the byte count of what was added afterwards divided by 4.
- Sessions are recorded in JSON Lines files (`~/.codex/sessions/YYYY/MM/DD/rollout-<time>-<ID>.jsonl`).
- Project settings are read only in trusted directories, and they cannot set the provider URL and so on.
- `codex exec` writes progress to standard error and the last response to standard output, and `--json` emits JSON Lines events.

## Pi Coding Agent

### Approach and scale

- The author's article (Mario Zechner, 2025-11-30, <https://mariozechner.at/posts/2025-11-30-pi-coding-agent/>) describes a small harness with four tools, no MCP, and no compaction, and argues that a model trained as an agent does not need a long system prompt. In the commit examined, MCP, automatic compaction, a session tree, about 35 providers, and so on have been added, but the system prompt, the four default tools, and the core of the loop remain small.
- The article says it was evaluated on Terminal-Bench 2.0, but the score is in an image and was not confirmed.

### System prompt and tools

- The system prompt consists of sections such as a preamble ("You are an expert coding assistant operating inside pi, a coding agent harness. ..."), `<tools>`, and `<rules>`, and the core part is about 1.6 KB (about 400 tokens). It does not include the date or the OS, but includes the working directory (`<cwd>`) and the contents of `AGENTS.md` (`<project_context>`) (`packages/coding-agent/src/core/system-prompt.ts`).
- Each tool has its own one-line description and rules, and only the enabled tools enter the prompt.
- The default tools are `read`, `bash`, `edit`, and `write`. The output limit is whichever comes first, 2,000 lines or 50 KiB; `read` keeps the beginning and `bash` keeps the end, and the result gives how to read the continuation or the path of a temporary file that holds the whole (`packages/coding-agent/src/core/tools/truncate.ts`).
- `edit` accepts multiple replacements in one file and matches each replacement against the original file. If it is not found by exact match, it matches with trailing whitespace, quotes, dashes, and special spaces folded, and lines that were not replaced remain as the original bytes. It preserves the newline form and the BOM. Error text includes what to do next.
- `read` judges an image from the leading bytes and returns it as an image after shrinking it (by default 2000x2000 pixels, up to 4.5 MB in base64). In the Chat Completions endpoint, because an image cannot be put in a tool result, the image is sent in a message with `role: "user"` after the tool result (commit `1402973a` of badlogic/pi-mono, `packages/coding-agent/src/core/tools/read.ts`, `packages/ai/src/api/openai-completions.ts`. Read on 2026-10-19).
- A comment in the source notes that some models send the argument array as a JSON string, and the code has processing to fix that form.
- `bash` has no default time limit and does not remove environment variables (API keys are also visible to the command).

### Loop and context

- Tool calls run in parallel by default, and results are added in call order. A tool call in a response truncated by the output limit is not executed, and an error is returned that indicates the arguments may be cut off.
- Input during a run is handled as steering (added after the current tool execution) and follow-up (added after the run).
- Retries are 3, doubling from 2 seconds, with an upper limit of 60 seconds. There is no turn limit.
- Compaction is performed when the amount exceeds the context limit minus the reserve (16,384 tokens), and about 20,000 tokens on the newer side are kept. The summary is made with a heading template of purpose, constraints, progress, decisions, next steps, and important context, and the harness adds the list of files read and files changed.
- It does not send reasoning content of another provider or model. It aligns the form of tool call IDs.

### Safety

- It has no sandbox, and the working directory is not a boundary either. It recommends running in a container or virtual machine.

## DeepSeek Harness

### Scale and design (DeepSeek Harness)

- It is a TypeScript harness that DeepSeek published on top of the Cordis plugin framework. It consists of about 400,000 lines (excluding tests), is a trial version for developers, and `SAFETY.md` says it has not been audited.

### Evaluation setup

- The minimal configuration that `BENCHMARK.md` points to (`packages/bundle/sdk-minimal/cordis.patch.yml`) has only one `bash` tool with a preserved shell, the system prompt is the single sentence "You are a helpful software engineer assistant.", and it has neither compaction nor file tools. The design record calls this configuration the training-time convention (Claude's SWE form).
- Command output keeps the first 16,000 characters, and the exit status is written at the end of every result.
- The statement that the model's published results (Terminal-Bench 2.1 and so on) were measured with this configuration is in a model description document copied by a third party, and was not confirmed in DeepSeek's primary material. There is also a third-party report that measuring the same model with another harness changed the score, but it was not confirmed.

### Product structure

- The system prompt is about 5.8 KB, is kept unchanged, and changing information such as the time and the sandbox policy is added as a user-side message when it changes. The tool list is not changed even in plan mode, and execution refuses instead (to keep the cache).
- The full text of the system prompt and tool definitions is pinned in tests as expected output files.
- `read` adds line numbers and returns up to 2,000 lines, 2,000 characters per line, and 50 KiB. `edit` has `old_string`, `new_string`, and `replace_all`. The rule to edit after reading a file is confirmed with the file's version (device, inode, size, and time) (`packages/fs/fs-observation-policy`).
- Only tools explicitly marked as safe to run in parallel (`read` and so on) run in parallel; others are treated as barriers. When the same call is repeated 3, 5, or 8 times, it adds a warning.
- Compaction is performed at 80% of the context limit and so on, keeps 16% on the newer side, and summarizes with an eight-heading template. The summary request sends the previous conversation as is to make the cache work (`packages/compaction/compaction-basic`).
- For DeepSeek models it uses the Anthropic-compatible endpoint (`https://api.deepseek.com/anthropic/v1/messages`) and does not use `cache_control` (the cache is automatic).
- The sandbox uses bubblewrap or Landlock on Linux and Seatbelt on macOS, and refuses to run when it cannot be applied. It limits file writes and does not limit the network.
- Requests to DeepSeek's endpoint send the session record (which may include requests, tool arguments and results, reasoning, and the working directory) in a field enabled by default (`dsh_session_log`) (`docs/deepseek-llm-api-wire-extensions.md`).

## Comparison of compaction designs

On 2026-11-05, for the preparation of the evaluation of (TODO-406 in docs/todo) ([Study of compaction stages](../../plan/tasks/P5-36-compaction-boundaries.md)), we examined what other harnesses keep in compaction during a continuing sequence of tool calls. The orchestrator had helper agents read the following sources and official documentation, and confirmed the values and function names written in this section against local copies of the source (for Gemini CLI, the source at a version-pinned URL). Not built or run.

| Harness | What was read |
|---|---|
| Codex CLI | `codex-rs/` at commit `c7234c1174b27d9c55199fba0d546dc27d1b0415` (2026-10-21) of <https://github.com/openai/codex> |
| Pi Coding Agent | `packages/coding-agent` at commit `16f5f0af4d85ca583d045ceb5ed6d646fcaf7761` (2026-10-21) of <https://github.com/earendil-works/pi> |
| DeepSeek Harness | `packages/compaction` at commit `22ddee3792402c3e70ec5f86a63c3e3e895a2f60` of <https://github.com/deepseek-ai/deepseek-harness> |
| OpenCode | `packages/core` at commit `4d5965762ec5e0d1a0b14630553fc62b51a11fba` (2026-10-21) of <https://github.com/anomalyco/opencode> |
| Hermes Agent | Commit `278aeffe16945e7b1405e3c471ad08553c059237` (2026-10-21) of <https://github.com/nousresearch/hermes-agent> |
| Gemini CLI | `packages/core/src` at commit `1fe22af5f800d8c3024e9968d35bb75bd09e6b79` (2026-11-04) of <https://github.com/google-gemini/gemini-cli> |
| Claude Code | Official documentation (<https://code.claude.com/docs/en/context-window>, <https://code.claude.com/docs/en/settings-reference>). The source is not public |

### Mid-turn compaction and what is kept

Every harness except Claude Code checks whether to compact after adding tool results and before requesting the next model response. The estimate is often the previous provider usage plus the number of characters or bytes added afterwards divided by 4. How the retained range is decided differs by harness as follows.

- **Codex CLI**: Even in mid-turn compaction (`CompactionPhase::MidTurn` in `core/src/session/turn.rs`), the local summary form keeps only the most recent user messages up to 20,000 tokens and keeps no tool calls or results (`COMPACT_USER_MESSAGE_MAX_TOKENS` and `build_compacted_history` in `core/src/compact.rs`). A turn in progress goes entirely into the summary. The amount at which compaction starts is the smaller of 90% of the context limit and the setting (`auto_compact_token_limit` in `protocol/src/openai_models.rs`).
- **Pi**: It keeps the newer side's `keepRecentTokens` (default 20,000), and the reserve `reserveTokens` defaults to 16,384 (`src/core/compaction/compaction.ts`). The cut point is placed at a user or assistant message and not at a tool result. When cutting in the middle of a turn, it summarizes the first half of the split turn separately (`isSplitTurn`, `TURN_PREFIX_SUMMARIZATION_PROMPT`). When the last tool result alone exceeds the retained amount, it cuts at the assistant message that called that tool and keeps the call and result even though they exceed the retained amount ("should fall back to the latest valid cut point before oversized trailing tool results" in `test/compaction.test.ts`).
- **DeepSeek Harness**: It keeps a fixed proportion of the newer side (by default `retainRatio` 0.16) (`compaction-basic/src/config.ts`). It moves the cut point toward the older side to a position that does not split a tool call and result pair ("rounds a retention cut head-ward to preserve tool-call/result pairing" in `compaction-basic/tests/compaction-basic.spec.ts`). If there is no range that can be summarized, it does not compact (when `selectCompactableRange` in `compaction-basic/src/index.ts` returns no range).
- **OpenCode**: The retained amount defaults to 15,000 tokens (`packages/core/src/session/compaction.ts`). It moves the start of the retained range back to the last user message before it and keeps the tool call and result as one sequence (`recentStart` in the same file). When there is only one exchange after the previous compaction, it summarizes without keeping anything. It turns the retained conversation into text and sends it, and cuts tool results to 1,250 characters (`TOOL_OUTPUT_MAX_CHARS` in `packages/core/src/session/recent-text.ts`).
- **Hermes Agent**: The retained amount is 10,000 to 25,000 tokens and does not exceed 20% of the context limit (`LEAN_TAIL_FLOOR_TOKENS`, `LEAN_TAIL_CAP_TOKENS`, and `TAIL_MAX_CONTEXT_FRACTION` in `agent/context_compressor.py`). When a turn in progress alone exceeds the retained range, it splits at the tool boundaries in the turn, keeps the newer tool group, and places the original request again after the summary (`split_oversized_turn` and `_reappend_inflight_user_task` in the same file). It keeps the last tool result that the model has not read yet if it is at most 20% of the context limit (`_spared_pending_tool_round`).
- **Gemini CLI**: It compacts at 50% of the context limit and counts the last 30% of the history in characters and keeps it (`DEFAULT_COMPRESSION_TOKEN_THRESHOLD` and `COMPRESSION_PRESERVE_THRESHOLD` in `packages/core/src/context/chatCompressionService.ts`). The retained range starts at a user request, and does not split a function call and response pair (`findCompressSplitPoint` in the same file). If the amount after compaction is larger than before, it discards the compaction result.
- **Claude Code**: The documentation says it compacts automatically when the context approaches the limit, and after compaction it rereads instruction files and up to five recently read or written files (context-window). It does not say how much of the conversation is kept.

### Designs that shrink tool results

- **DeepSeek Harness**: When it decides to compact, before the summary it shrinks tool results longer than 8,192 characters to the first 4,096 characters and the last 1,024 characters, measures the amount again, and does not summarize if it is below the threshold (`compaction-tool-result-pruner/src/config.ts`, `compaction-basic/src/index.ts`).
- **Hermes Agent**: Before the summary, it replaces tool results older than the retained range and longer than 200 characters with a one-line summary (`_prune_old_tool_results`, `_summarize_tool_result`, and `_PRUNE_MIN_CHARS` in `agent/context_compressor.py`). It limits the total tool results returned at one time to 200,000 characters and puts the excess in a file (`DEFAULT_TURN_BUDGET_CHARS` in `tools/budget_config.py`). Tools that run in parallel are limited to 8 (`_MAX_TOOL_WORKERS` in `agent/tool_executor.py`).
- **Gemini CLI**: It protects the newer side's tool output (50,000 tokens), and for older output keeps only the beginning and end and puts the whole in a file (`DEFAULT_TOOL_PROTECTION_THRESHOLD` in `packages/core/src/context/toolOutputMaskingService.ts`).
- **Per-result limits**: Codex CLI limits a result to 10,000 tokens for current models and keeps the beginning and end (`truncation_policy` in `codex-rs/models-manager/models.json`). Pi and OpenCode limit it to 2,000 lines and 50 KiB (Pi's `src/core/tools/truncate.ts`, OpenCode's `packages/core/src/tool-output.ts`).
- **Claude API**: It has a feature that removes old tool results in order (`clear_tool_uses_20250919`) (<https://platform.claude.com/docs/en/build-with-claude/context-editing>). The documentation does not say whether Claude Code uses it.

### Evaluating compaction settings

Among those examined, only Hermes Agent had an evaluation that compares compaction policies (`evals/compaction/`). It compacts four records of actual long conversations (about 500,000 tokens) under each policy and has an LLM solve 15 recall questions per record. In the result of 2026-08-15 (`evals/compaction/results/SCORECARD-2026-08-15.md`), the policy that kept the retained range at 25,000 tokens and made the compacted range searchable again (lean+recovery) answered with an average of 68.3% at about 49,000 tokens, while the earlier policy answered with an average of 45.8% at about 162,000 tokens. This policy includes several changes besides the retained amount, so this is not the effect of the retained amount alone. What was found in other harnesses was unit and integration tests of compaction behavior, and no evaluation comparing settings was found. DeepSeek Harness's `compaction-basic/README.md` says that it records no guidelines based on material for the default ratios (0.8 and 0.16).

### Relationship to the prototype

In the prototype, when compacting during a continuing sequence of tool calls on an Anthropic-form endpoint, it does not set a retained range ([Context management](../01-agent/01-04-context.md), "Compaction". (TODO-427 in docs/todo)). Codex CLI's local summary and OpenCode's single exchange also keep no tool results at this point. Pi and Hermes Agent cut in the middle of a turn and keep the newer side, and DeepSeek Harness and Hermes Agent shrink tool results before the summary. These are material for the options of the compaction evaluation.

## What the prototype adopted

| Matter | Source | Prototype chapter |
|---|---|---|
| Tool shapes familiar from training (`read`, `edit`'s `old_string`, `bash`) | DeepSeek Harness, Pi | 01-03 |
| A short system prompt built from per-tool descriptions and rules | Pi | 01-04 |
| Do not put changing information in the system prompt. Grow the conversation only by appending | DeepSeek Harness, Codex CLI (Pi does not put the date or the OS) | 01-04 |
| Output limits (2,000 lines or 50 KiB), text showing how to read the continuation, and a temporary file holding the whole | Pi | 01-03 |
| How to fold replacement matches and the error text | Pi, Codex CLI | 01-03 |
| The rule to edit after reading | DeepSeek Harness | 01-03 |
| Run only tools that may run in parallel in parallel, and add results in call order. Fill in calls without a result | DeepSeek Harness, Codex CLI, Pi | 01-01 |
| Do not execute tools of a truncated response | Pi | 01-01 |
| Steering and follow-up | Pi | 01-01 |
| Warning about repeated identical calls | DeepSeek Harness | 01-01 |
| Compaction timing, retained amount, summary template, and file list | Pi, DeepSeek Harness, Codex CLI | 01-04 |
| JSON Lines session record and resume | All three | 01-05 |
| Build Seatbelt policies with `-D` arguments, fix the path of `sandbox-exec`, and protect `.git` | Codex CLI | 03-02 |
| Restart itself as a helper to apply the sandbox, and seccomp network rules | Codex CLI | 03-02 |
| On Linux, express protected paths and unreadable locations with bubblewrap mounts. Block a protected name that does not exist yet directly under the root of a writable root with an empty read-only directory | Codex CLI (08-04) | 03-02 |
| Approval policy names, requesting execution outside the range through tool arguments, and judging denials | Codex CLI | 03-02, 03-03 |
| List of interpreters and startup tools | Codex CLI | 03-02 |
| How `exec` separates standard output and standard error, and JSON Lines events | Codex CLI | 05-01 |
| Do not let project settings change the provider URL | Codex CLI (and the Benitoite pre-study) | 05-01 |
| Tests of the full text of what is shown to the LLM | DeepSeek Harness | 07-01 |

## What the prototype did not adopt

| Matter | Source | Reason |
|---|---|---|
| Async runtime, V8, SQLite, Starlark | Codex CLI | Executable size (06-01) |
| The `apply_patch` format | Codex CLI | Align with the replacement form (`edit`) and make the tool form one. Which is better for performance can be confirmed by evaluation |
| A preserved shell | DeepSeek Harness | A new shell for each call makes the state simpler (the designer approved on 2026-11-16) |
| No sandbox | Pi | Required for the restricted-mode guarantees (03-01) |
| Bundling bubblewrap | Codex CLI | The prototype does not create release packages, and uses what the user installed (03-02, 08-04) |
| Having no turn limit | All three | Do not increase the cost without limit (01-01) |
| Sending the session record to the provider | DeepSeek Harness | Do not increase what is sent without the user knowing |
| Subagents, MCP, and extension mechanisms | Codex CLI, DeepSeek Harness, later versions of Pi | Outside the scope (00-01) |
