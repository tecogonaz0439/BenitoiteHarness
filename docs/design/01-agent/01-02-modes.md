# Modes

- Status: Final
- Open items: (TODO-498 in docs/todo)

## Purpose and scope

This chapter defines the two modes of `benitoiteh` (restricted mode and normal mode) and collects in one table, for each mode, the tools given to the LLM, the writable range, the OS sandbox applied to child processes, and the combination of confirmation rules. The details of each item are specified in [Tools](01-03-tools.md), [OS sandbox](../03-safety/03-02-sandbox.md), and [User confirmation](../03-safety/03-03-approval.md).

## Background

- Restricted mode corresponds to the operation scope adopted by the Benitoite pre-study (ADR 0344, (γ): creating, checking, and running scripts, and listing and reading files in the project).
- Normal mode did not exist in the pre-study and comes from the user requirement (a mode that behaves like a general harness).
- The mode does not change during a session ([Security model](../03-safety/03-01-security-model.md), "Operations that change the mode"). However, a saved session can be resumed in a different mode. When resuming a restricted-mode session in normal mode, obtain the user's confirmation ([Sessions](01-05-sessions.md), "Resume"; [Security model](../03-safety/03-01-security-model.md), "Operations that change the mode". A non-interactive run does not change the mode).

## Specification

### Restricted mode

[Decision] Restricted mode is a mode that limits the operations permitted to the LLM to creating, checking, and running Benitoite scripts and reading files in the project. It does not give the LLM a shell as a tool and does not let it start language implementations of scripting languages other than Benitoite (sh, Python, and so on).

The rule of restricted mode, "do not let the LLM start language implementations of languages other than Benitoite", is protected by the following three layers. If any one of them is broken, the remaining layers aim to prevent startup.

1. **Tool layer**. The tools given to the LLM do not include a shell or a tool that starts arbitrary programs. The write tools can write only `.bnt` files. The only exception is `benitoite_package_update`, which writes the root `package.bnt` after confirmation ([Tools](01-03-tools.md), "Tool list by mode").
2. **Confirmation layer**. Before running a script, show the user the effects declared by `main` (for tests, the union of the selected test functions) and obtain confirmation. A script that contains `Process.Run` (starting an external command) is strongly warned about on the confirmation screen ([User confirmation](../03-safety/03-03-approval.md), "Confirmation in restricted mode").
3. **OS layer**. Apply the OS sandbox to the language implementation's child process and reject startup of executables other than the language implementation itself and the commands permitted in the user's settings ([OS sandbox](../03-safety/03-02-sandbox.md), "Programs allowed to run in restricted mode").

Rationale: With the tool layer alone, a script that uses `Process.Run` can start `sh`. The confirmation layer can be approved by mistake. The OS layer works regardless of LLM output and confirmation mistakes, as long as the user's permitted-program settings are not wrong. The other two layers exist to stop before the OS layer and show the user the reason.

### Normal mode

[Decision] Normal mode is a mode that behaves as a general coding agent harness with tools for running shell commands and editing files. It can also use the Benitoite check and reference tools.

[Decision] The default of normal mode is to allow writing only in the project directory and the session temp directory, run commands inside an OS sandbox without network access, and ask the user only for requests that go beyond that range. This default follows the Codex CLI default (workspace-write sandbox and on-request approval) ([Prior art](../08-appendix/08-01-prior-art.md)). Rationale: If the default asks for many confirmations, users start approving without reading, and confirmation loses its meaning. Allowing operations inside the sandbox without confirmation and confirming only operations that go outside reduces the number of confirmations while protecting what must be protected.

### Combinations by mode

| Item | Restricted mode | Normal mode |
|---|---|---|
| File reading (tools) | Only under the project, the session temp directory, and the place for truncated output (`spill/`). Follow the rules for files not read | Follow the rules for files not read. Can read outside the project |
| File writing (tools) | Only `.bnt` files under the project and in the session temp directory. The only exception is the root `package.bnt` that `benitoite_package_update` writes after confirmation | Within the sandbox policy (by default under the project and the session temp directory) |
| Shell commands | None | The `bash` tool |
| Benitoite check and reference | Yes | Yes |
| Benitoite execution | With a tool, after pre-run confirmation | Type `benitoite run` with the `bash` tool. Follow the sandbox policy |
| Child process writes | The session temp directory. Under the project only when `File.Write` was confirmed. In the preview of `benitoite_package_update`, macOS allows only the root `package.bnt` and the language implementation's temporary files, and Linux does not change the real files but gives write permission to the stage location S (visible as the root). Under items overlaid read-only, the mount stops normal file writes, and an existing FIFO can be opened for writing (S is removed at the end of the preview) | Within the sandbox policy |
| Child process network | When `Http.Connect` was confirmed, through the relay; when `Http.Listen` was confirmed, allow IP communication | Within the sandbox policy (by default not available) |
| Programs a child process can start | Only the language implementation and commands the user permits (only when `Process.Run` was confirmed) | Not restricted |
| Confirmation | Pre-run confirmation (effects) | The approval policy (requests that go outside the sandbox) |
| When the OS sandbox cannot be applied | Do not start | Run without the sandbox only when the user has explicitly requested it |
| Project instruction files | Do not read | Read |

### Choosing a mode

[Decision] The mode is chosen by a startup option (`--mode restricted` or `--mode normal`). When the option is omitted, the default follows `default_mode` in the user's settings file, and if there is no setting, restricted mode ([CLI and settings files](../05-interface/05-01-cli.md)). Rationale: When the user forgets to specify, stay within the narrower mode. This is the same idea as the Benitoite pre-study deciding to stay within the narrower scope when the non-interactive `--allow` is omitted (ADR 0345, decision 4).

The project settings file cannot change the default mode ([Security model](../03-safety/03-01-security-model.md), "Trust boundary").

### Why the tool list is fixed

[Decision] Within one session, do not change the list of tools shown to the LLM or the system prompt. Rationale: Tool definitions and the system prompt are placed at the beginning of the request to the LLM provider and become the unit of the prompt cache. Changing them in the middle of a session makes the cache ineffective for later requests and increases response time and cost. For the same reason, DeepSeek Harness does not change the tool list even in plan mode and rejects on the execution side ([Prior art](../08-appendix/08-01-prior-art.md)). Not changing the mode during a session satisfies this property too.

[Decision] The executable name is `benitoiteh`, the mode names are restricted mode and normal mode, and there are only two modes (the designer decided on 2026-12-05). Whether to add to restricted mode a form in which a Benitoite script calls tools (the counterpart of DeepSeek Harness's PTC mode, in which a script calls `read` and so on) is handled in (TODO-498 in docs/todo).
