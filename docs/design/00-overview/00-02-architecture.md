# Architecture overview

- Status: Final
- Open items: none

## Purpose and scope

This chapter shows the parts that make up `benitoiteh` and the data flow between them. The chapters listed in the table specify the details of each part.

## Background

- Modes are specified in [Modes](../01-agent/01-02-modes.md), and tools in [Tools](../01-agent/01-03-tools.md).
- The thread structure and module separation are specified in [Crate structure](../06-impl/06-01-crate-structure.md).

## Specification

### Process structure

```text
User terminal / ACP client (T3Code and so on)
   │ input, confirmation answers / screen, JSON-RPC
   ▼
benitoiteh (main process; trusted)
   ├─ interactive screen (05-02), exec output (05-01), ACP (05-03)
   ├─ agent loop (01-01)
   │    ├─ context management (01-04) ── session records (01-05)
   │    ├─ provider layer (02-01) ──── HTTPS ───▶ LLM provider
   │    ├─ network relay (03-02) ──── HTTPS ───▶ permitted domains (network = "proxy" in normal mode, Http.Connect in restricted mode)
   │    └─ tools (01-03)
   │         ├─ read / glob / grep / write / edit / web_fetch (run in the main process. An image read starts __image only when resizing a PNG or JPEG that exceeds the limit)
   │         └─ tools that start child processes ── user confirmation (03-03)
   │                 │
   │                 ▼
   │        apply the sandbox (03-02)
   │          macOS: benitoiteh __session -- /usr/bin/sandbox-exec -p <policy> -- …
   │          Linux: bubblewrap … -- benitoiteh __sandbox <policy> -- … (apply Landlock and seccomp, then exec)
   │                 │
   │                 ▼
   │        child process (runs untrusted content)
   │          restricted mode: benitoite check / run / test / package update (04-01)
   │          normal mode: bash -c <command>
   └─ language implementation version check (once at startup; 04-01)
```

The diagram shows only the main paths. `__image` starts only when an image read resizes a PNG or JPEG that exceeds the limit, and runs inside the sandbox. Besides `benitoite_check`, `benitoite_explain`, and `benitoite_reference`, the check after write of `write` and `edit` in restricted mode (`benitoite_check::after_write`) also starts the language implementation without confirmation ([Tools](../01-agent/01-03-tools.md)).

- The main process runs outside the sandbox. The files that the main process reads and writes are limited by the tool rules (path ranges, `.bnt` restrictions, files not read). The rules also limit not only the LLM's tool calls but also operations that the main process performs based on child process output (diagnostic locations) and records (rewind lists) ([Tools](../01-agent/01-03-tools.md), "Common rules for tool definitions"). Reading and writing `benitoiteh`'s own data (such as session records) is handled separately from tool operations.
- Child processes and their descendants run only within the sandbox policy. In restricted mode, the programs that descendants can start are also limited.

### Data flow of a run

1. The user enters a request. The interactive screen sends it to the agent thread.
2. The agent loop assembles the context (system prompt, tool definitions, environment information, conversation) and passes a request to the provider layer.
3. The adapter in the provider layer converts the common model into a provider request and sends it, then converts the stream into common model events and returns them. The events also flow to the screen and the session records.
4. If the response contains tool calls, the agent loop validates them and runs in parallel those that may be run in parallel. For calls that need confirmation, it asks the screen and waits for an answer.
5. Tools that start child processes build the sandbox policy, start the child process, receive the output, and truncate it.
6. The tool results are added to the conversation, and the loop returns to step 2. When the LLM finishes responding without calling a tool, the run ends.

### Where state is kept

| State | Location | Lost by compaction? |
|---|---|---|
| Conversation | The agent loop's memory and the session records | The older side is replaced with a summary |
| Confirmed effects, permitted commands and domains | The confirmation record (session memory and records) | Not lost |
| Versions of files read | The tool executor's memory | Not lost |
| Check-fix count | The agent loop's memory | Not lost |
| Rewind records | The session directory's `objects/` and the point list | Not lost |
| Truncated output (up to 16 MiB per output) | The session directory's `spill/` | Not lost |
