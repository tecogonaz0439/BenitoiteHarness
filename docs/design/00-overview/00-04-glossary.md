# Glossary

- Status: Final
- Open items: none

## Purpose and scope

This chapter defines the technical terms used in this design document. Terms in the glossary of the Benitoite design document ([00-04 "Glossary"](https://github.com/tecogonaz0439/Benitoite/blob/v0.0.15/docs/design/00-overview/00-04-glossary.md)) (effect, language implementation, root directory, and so on) are used with the same meaning; this chapter lists only terms specific to this design document and terms used with a restricted meaning.

## Background

- In the Benitoite design document, "harness" refers to external programs such as Claude Code, Codex CLI, and OpenCode, and the in-house one that the language implementation is planned to have is called an "agent harness" to distinguish it.
- In the Japanese translation (`docs/ja/design/`), every occurrence of a glossary term used as a technical term is accompanied by the corresponding English term in full-width parentheses (`制限モード（restricted mode）`). Headings, link text, code, already-English terms, and occurrences used as ordinary Japanese words are excluded.
- In the Japanese translation, the English column gives, for every term, the term used in the English version. Terms marked with `†` are defined by this design document (entries that had "—" in the English column of the original glossary).

## Specification

| Term | Definition | Main chapters |
|---|---|---|
| `benitoiteh` | The executable of the harness prototyped in this project. This design document also calls it "the prototype harness" | 00-01 |
| harness | A program in general that runs an LLM and makes it execute tools, such as Claude Code, Codex CLI, Pi, and DeepSeek Harness. As in the Benitoite design document, the term refers to external programs | 08-01 |
| agent harness | The in-house harness that the Benitoite pre-study examined as a feature of the language implementation. The prototype exists to test that design | 00-01 |
| restricted mode | A mode that limits the operations permitted to the LLM to writing, checking, and running Benitoite scripts and reading inside the project | 01-02 |
| normal mode | A mode that has shell and file editing tools and behaves like a general harness | 01-02 |
| tool | An operation that the LLM can request to call and that `benitoiteh` executes | 01-03 |
| request | One message that the user sends from the input field | 01-01 |
| turn | One request to the LLM, its response, and the execution of the tool calls in the response | 01-01 |
| run | The sequence of turns from receiving one request until the LLM finishes responding without calling a tool | 01-01 |
| provider | A service that offers an LLM API, or a local inference server | 02-01 |
| adapter | The part that converts between the common model and requests and responses for each provider wire API | 02-01 |
| common model | A representation of conversations, tool definitions, and events that does not depend on the provider | 02-01 |
| native items | The response items returned by a provider (Anthropic content blocks, Responses output items), kept without changing their order, identifiers, or opaque data. For the same destination, the content to send is built from them | 02-01 |
| destination | A provider settings name, base URL, and model combination. Used to decide whether reasoning content may be sent back | 01-04, 02-01 |
| reasoning content | Reasoning text returned by the model and opaque data that the provider requires to be sent back (such as Anthropic thinking blocks and signatures) | 01-04, 02-01 |
| prompt cache | A mechanism by which a provider reuses the processing of matching prefixes of requests | 01-04, 02-01 |
| compaction | Replacing the older side of a conversation with a summary when the context grows large | 01-04 |
| overflow compaction | Compaction that creates a summary with a separate request that renders the conversation as text when the provider returns a context overflow | 01-04 |
| project directory | The directory that a session targets. The default is the working directory | 01-02, 05-01 |
| session temp directory | A directory created for each session and removed at the end. Holds scratch scripts and temporary files of child processes | 01-05 |
| scratch script | A Benitoite script written to the session temp directory with `benitoite_scratch` and executed | 01-03 |
| OS sandbox | A mechanism by which the kernel rejects operations outside a range. The prototype uses Seatbelt on macOS and bubblewrap, Landlock, and seccomp on Linux | 03-02 |
| sandbox policy | The set of readable ranges, writable roots, network access, and startable programs that a child process is permitted | 03-02 |
| writable roots | Directories that a child process can write to under the sandbox policy | 03-02 |
| protected paths | Locations inside the writable roots that neither child processes nor tools may write to (`.git` and `.benitoiteh`). The protected names also include `.agents`, and only writes that the user confirms each time are permitted | 03-02 |
| network relay | An HTTP proxy inside `benitoiteh` that passes communication from processes inside the sandbox and reaches only permitted domains, for `network = "proxy"` in normal mode and for runs in restricted mode where `Http.Connect` has been confirmed | 03-02 |
| project trust | The user's decision on whether the project's Skills, plugins, templates, and settings `model` may be used. Remembered per root of the search range. Confirmation and the OS sandbox do not change | 03-01 |
| environment rules | The user's settings that decide which variables of the `benitoiteh` environment are inherited into a child process environment and which values are set, by applying `allow`, `deny`, and `set` lines from top to bottom. Provider key variables are removed regardless of the rules | 03-02 |
| evaluation switch | A setting that keeps a behavior that is decided by evaluation results disabled by default (`edit.multiple`, `compaction.prune_tool_results`, `agent.nested_instructions`, `agent.plan_tool`, and so on) | 07-02 |
| writable-root check | Checking at startup and at `create_project` that the writable roots do not overlap the home directory or the `benitoiteh` settings and data directories | 03-02 |
| external Unix IPC | Communication over Unix domain sockets with processes outside the sandbox | 03-02 |
| sandbox helper | On Linux, the process in which `benitoiteh` restarts itself as `__sandbox` inside bubblewrap, applies the sandbox to itself, and then `exec`s the target program | 03-02 |
| pre-run confirmation | In restricted mode, showing the user the effects that `main` declares (for tests, the union of the selected test functions) and obtaining approval before running a script | 03-03 |
| inspection report | The result of the language implementation checking a script without running it and returning the declared effect upper bound, the loaded sources and their hashes, and diagnostics as one JSON object (`check --report=json`, `test --check --report=json`). Confirmation and the sandbox take the effects to use from here | 04-01 |
| auto-run effects | The set of effects for which a scratch script may be run without confirmation | 03-03 |
| approval policy | Rules for which operations require user approval according to the mode and entry point. Applies to `tui`, `exec`, and `acp` in normal mode and to `acp` in restricted mode | 03-03 |
| check after write | The check that `benitoiteh` performs after writing a `.bnt` file in restricted mode | 01-03 |
| check-fix count | The number of times the check returned an error for the same script | 01-01 |
| rewind | Returning to the project files and conversation at a recorded point | 01-05 |
| non-interactive | A usage that processes without receiving confirmation interactively. For run-time approval, the body text says "non-asking run" (`exec` and `--approval never` for `acp`) | 05-01 |
| non-asking run | A startup that processes run-time approval without asking the user. Refers to `exec` and `--approval never` for `acp`. Startup confirmation (project trust, changes to the language implementation, resuming with a mode change) is not asked in `exec` and `acp` regardless of the approval policy, but this term is used only for run-time approval | 03-01, 03-03, 05-01 |
| Agent Client Protocol | A JSON-RPC 2.0 based protocol (ACP) by which an editor or integrated screen (client) and an agent exchange sessions, requests, progress notifications, and pre-run confirmation | 05-03 |
| ACP client | An editor or integrated screen that starts `benitoiteh` as a child process over ACP and communicates with it using JSON-RPC 2.0 | 05-03 |
| confirmation screen | A screen that shows the facts and answer keys of a user confirmation. Includes `benitoiteh`'s interactive screen and the ACP client's screen | 03-03, 05-02, 05-03 |
| pre-study | The study of the agent harness in the Benitoite repository (06-08 and ADRs of the copy of the first-release design document, and docs/todo items) | 00-01, 08-02 |
