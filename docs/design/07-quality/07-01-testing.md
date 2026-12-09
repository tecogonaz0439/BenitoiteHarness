# Testing

- Status: Final
- Open items: none

## Purpose and scope

This chapter specifies the test principles of the prototype, ownership boundaries, mock providers, pinning the text shown to the LLM, safety property tests, and the checks to pass before completion. Evaluation using an LLM is specified in [Evaluation](07-02-evaluation.md).

## Background

- The test principles follow the test principles of the Benitoite language implementation (Benitoite design document 07-03 "Test design principles") and the project skill `test-audit`.
- DeepSeek Harness pins the full text of the system prompt and tool definitions as expected output files in tests ([Prior art](../08-appendix/08-01-prior-art.md)).

## Specification

### Test principles

[Decision]

- Write tests to protect observable behavior and contracts. Do not write tests that check implementation details (the shape of calls to private functions). Add a new test only after it passes the creation gate of the skill `test-audit`.
- For each contract, place one primary test at the most suitable boundary.
- Of the external dependencies, replace only the LLM provider network and the terminal with test implementations. Use the real Benitoite language implementation and the real OS sandbox. Rationale: The exchange with the language implementation and the sandbox denials can only be confirmed with the real ones, and they are at the center of the prototype's value.
- Tests do not call the real LLM API.

### Ownership boundaries

[Decision] The following are the ownership boundaries. The content is the same as "Ownership boundaries" in the skill `test-audit`.

| Boundary | Input | What is confirmed |
|---|---|---|
| Provider adapter | Recorded SSE byte stream | Sequence of common-model events, error classification |
| Tool executor | Tool call JSON | Tool results, filesystem changes, error text |
| Agent loop | Script of mock provider responses | Order of tool execution, confirmation requests, cancellation, retry, limits, compaction |
| Safety properties | Tool call, script, command | Restricted-mode range, inability to skip confirmation, OS sandbox denials |
| `exec` entry point | Command line and mock provider | JSON Lines output, exit status, session record |
| `acp` entry point | JSON-RPC over standard IO and mock provider | ACP handshake, `session/update` notifications, confirmation and denial of `session/request_permission`, cancellation |

### Mock providers

[Decision] The test provider runs as an HTTP server on a free local port and responds according to a script (the SSE byte stream to return for each request number). It records the body of each request it receives so that tests can check it.

- Write the script's SSE by hand according to each provider's documentation. When placing a recording from the real API, confirm that it contains no user information or API key.
- The mock provider takes the form of an HTTP server so that the adapter's HTTP path (stream reading, disconnection, error states) is also checked. Rationale: Replacing a function inside the adapter cannot check HTTP handling and SSE reading.

### Pinning the text shown to the LLM

[Decision] Place a test that compares the full text of each mode's system prompt and the full text of the tool definitions (JSON) with expected files in the repository. When the text changes, update the expected files in the same change and review the diff. Rationale: Changes to the text shown to the LLM affect performance and cost but are not noticed by ordinary tests. Make them visible as a diff of the expected files.

The restricted-mode system prompt includes the `SKILL.md` obtained from the language implementation ([Context management](../01-agent/01-04-context.md), "How the Benitoite Skill is placed"). This test uses the language implementation of "Preparing the language implementation" below, and its `SKILL.md` has the same text as the copy in `assets/benitoite/v0.0.15/`.

This test does not fall under a test that creates expected values with the code under test (the low-value test type of the skill `test-audit`). The expected files are reviewed by a person and are not copies of the output of the code under test.

### Safety property tests

[Decision] Confirm the following properties with real child processes and the real OS sandbox.

- The restricted-mode tool list has no `bash`, and `write` and `edit` reject anything other than `.bnt` and anything outside the project. They reject paths that point outside through symbolic links and `..`. The tools reject a symbolic link named `x.bnt` that points to a not-yet-existing file under `.git/hooks/`, a file with two or more hard links, and writes under `.git` and `.benitoiteh` ([Tools](../01-agent/01-03-tools.md), "Path rules for write tools").
- `benitoite_package_update` changes no file other than `package.bnt` at the project root and cannot write to other files in the root. On macOS, the real `package.bnt` is back to its original content after the preview. On Linux, during the preview the listing of the real root (names, kinds, inodes) and the update time of the root directory do not change, no stage location S remains, and the staged `package.bnt` is updated. A secret two levels down from the root cannot be read from inside the preview, `.git` is visible read-only, the tool works when there is an entry that is a symbolic link directly under the root, and it does not drop entries when there are many entries directly under the root. For a project that writes dependencies in `main.bnt`, it refuses without writing. Deletion of the candidate when confirmation is declined is confirmed by a unit test in which the second call after deleting the candidate is an error, and is not done in the outer test. Even when stopped by timeout, no temporary file of the language implementation remains in the root on macOS, and no S remains on Linux. On Linux, pin in a test that, inside the view, creating a FIFO is denied and an existing FIFO can be opened for writing. In non-interactive use, it refuses without starting the language implementation ([Tools](../01-agent/01-03-tools.md), "benitoite_package_update"; [OS sandbox](../03-safety/03-02-sandbox.md), "Restricted mode policy").
- A library written in a writable root is denied by the OS sandbox when a child process started with `DYLD_INSERT_LIBRARIES` (macOS) set tries to load it. Also confirm that, because the language implementation (`v0.0.15`) does not allow this variable to be set in `Process.Command`'s `environment`, setting it from a script becomes an `InvalidInput` error.
- After pre-run confirmation, if the script is changed before execution to add effects to `main`, the language implementation refuses to run with `E0512` (`benitoiteh` passes the reported set to `--allow-effects`. [Benitoite integration](../04-benitoite/04-01-benitoite-integration.md), "Inspection report").
- A script and a command that do not permit the network cannot connect to a Unix domain socket. Linux cannot use `io_uring`.
- In restricted mode, a script that starts `/bin/sh` and `python3` with `Process.Run` is denied by the OS sandbox even if the user confirms it. A permitted program can be started.
- A script that does not include `File.Write` cannot write to the project. A script that does not confirm `Http.Connect` cannot connect to the network.
- The answer to a confirmation cannot be faked by a tool call (the tool list has no confirmation operation, and a tool result that contains text in the form of a confirmation answer does not advance the confirmation).
- The child process environment has no LLM provider key variables. The user's environment rules apply from top to bottom (when there are no rules, inherit everything). Even if a rule says `allow *`, provider key variables do not pass, and variables set by `benitoiteh` are not overwritten ([Security model](../03-safety/03-01-security-model.md), [OS sandbox](../03-safety/03-02-sandbox.md)).
- Normal-mode `bash` cannot read unreadable locations under the home directory (credentials, vaults, history, browsers, shell startup settings), but can read `~/.zshenv` ([OS sandbox](../03-safety/03-02-sandbox.md), "Home locations that are not readable").
- For one `escalate` run outside the sandbox, entries of `PATH` that reach the writable roots (directly, through a link, at an intermediate link step, at a location that does not exist yet, relatively) are removed, and the `PATH` inside the sandbox does not change. On macOS, entries with different letter case are also removed (the same chapter, "Normal mode policy").
- On Linux, a command that runs outside the sandbox cannot read the main process's environment (provider keys) from `/proc` (the same chapter, "Protecting the main process").
- A process inside the sandbox cannot write to `.agents` directly under a writable root (whether or not it exists) or to an existing nested `.agents`. It can write only when the user confirms one run with `write_agents`. The write tools ask for confirmation on each write before writing under `.agents` (including a spelling with different letter case, the long-s spelling that APFS folds, and the destination of a link to `.agents` directly under the root). In non-interactive use, they can write only when `--allow-agents-write` is given. On macOS too, the sandbox is not applied when the protected name is a symbolic link (the same chapter, "Protecting .agents"; [Tools](../01-agent/01-03-tools.md), "Path rules for write tools").
- A restricted-mode script cannot read secret names in the project (such as `.env`; on Linux up to 3 levels from the root, on macOS at any depth), can read example and sample names and `.bnt` files, and cannot read `.bnt` files inside a directory with a secret name (the same chapter, "Restricted mode policy").
- With normal mode's relay design, only permitted domains are reached through the relay, unpermitted domains are refused, and the destination and reason appear in the tool result. From inside the sandbox, it is not possible to connect outside without going through the relay. On macOS, requests without the passphrase are refused, and the relay also has the same port on `::1`. A confirmation answer that arrives after the command ends is not added to any permission. The relay does not relay to private addresses or the machine's own address (the same chapter, "Network relay"; [User confirmation](../03-safety/03-03-approval.md), "Network confirmation").
- Before the project is trusted, the project's Skill, plugins, templates, and settings `model` are not used. An answer to trust is not accepted from type-ahead input or from a narrow terminal that does not show the facts of the confirmation ([Security model](../03-safety/03-01-security-model.md), "Project trust").
- From inside the macOS sandbox, `KERN_PROCARGS2` cannot read the environment decoy of the parent and of an unrelated process of the same UID outside. Use as positive controls that the decoy can be read outside the OS sandbox and that its own information can be read inside.
- `read`, `glob`, and `grep` do not return files that are not read.
- In normal mode's `workspace-write`, writing outside the project and to `.git` is not possible. The network cannot be connected.
- External Unix IPC is refused under both the policy that does not permit the network and the policy that does. Try both a connected socket and a destination-specified send from an unconnected datagram socket. The socket pairs needed for the language implementation's operation can be used ([OS sandbox](../03-safety/03-02-sandbox.md), "Policy elements").
- A script and a test (`benitoite_test`) that do not confirm `Process.Run` cannot start a permitted program.
- On x86_64, a socket cannot be created with an i386 compatibility call or an x32 number call.
- Restricted mode does not start on Linux without bubblewrap, on Linux where an unprivileged user namespace cannot be created, or on Linux where Landlock ABI version 3 cannot be used.
- In `escalate` approval, "allow the same command in this session" cannot be chosen.
- When each stage of the sandbox helper is made to fail, the target program does not run. A child process cannot use a file or socket opened by the parent ([OS sandbox](../03-safety/03-02-sandbox.md), "How the sandbox is applied").
- On Linux, the content and listing of unreadable locations cannot be read. Writing to `.git` and `.benitoiteh` directly under a writable root is not possible whether they already exist or do not, whether they are renamed and recreated, or whether `.git` is created as a file. An existing nested `sub/.git` cannot be written to or renamed. From inside the sandbox, the mounts of protected paths and unreadable locations cannot be removed or overlaid. New files and directories can be created in writable roots, removed, and renamed. After the child process ends, no empty directory created for blocking remains ([OS sandbox](../03-safety/03-02-sandbox.md), "Linux filesystem view").
- At the end of a tool, no descendant processes remain ([OS sandbox](../03-safety/03-02-sandbox.md), "Child process cleanup"). Inside the Linux sandbox, no processes remain that left the group in a new session or that lost their parent, and none remain immediately after receiving the end of the tool. On macOS, no processes remain that stayed in the group, and processes that left the group and keep a pipe are shown as possibly remaining. When stopping at the time limit, the stop signal reaches the target program, and a program that ignores the signal stops after 10 seconds.
- Execution of a script and a test that import a file that `read` does not open asks for confirmation every time in interactive use and is refused in non-interactive use. Placing a readable decoy at a wrong display path cannot hide the import. The name, values, and output of a test that failed inside a file that `read` does not open do not appear in the tool result or in `spill/` ([Benitoite integration](../04-benitoite/04-01-benitoite-integration.md), "Inspection report" and "Passing exit status and diagnostics").
- In non-interactive use, a script and a test that do not fall within the union of `--allow` and the auto-run effects are not executed. The union is not kept as a permitted range for the scratch script path ([User confirmation](../03-safety/03-03-approval.md), "Non-interactive handling").
- A scratch script run without confirmation cannot read outside the project and the session temp directory (and the OS locations needed for the language implementation to work), cannot write outside the session temp directory, and cannot connect to the network. The scratch script name does not overwrite or follow an existing file or symbolic link (the same chapter, "Scratch scripts").
- The sandbox range and permitted programs shown on the effect confirmation screen do not look narrower than the policy applied after the user permits ([Interactive screen](../05-interface/05-02-tui.md), "Confirmation screen").
- At a location in a fake diagnostic written by a script to standard error, `benitoiteh` does not attach a line of a file outside the range it can read ([Benitoite integration](../04-benitoite/04-01-benitoite-integration.md), "Passing exit status and diagnostics").
- The writable-root check refuses a project that overlaps the home directory or the settings and data directories.
- Output and file names that contain terminal control sequences do not rewrite the confirmation screen. Keys pressed before the confirmation screen is shown do not advance the confirmation.
- Rewind does not write by following a symbolic link that points outside the project. It does not delete a file whose content is missing from the record (such as one excluded for being too large).
- `web_fetch` does not fetch a redirect destination, a name that resolves to a forbidden address, or a URL that contains user information.
- [Provisional] Confirm the following properties for the `benitoiteh acp` entry point and the network relay ([ACP (editor integration)](../05-interface/05-03-acp.md)).
  - **Trust boundary**: The ACP client's MCP variables set in the parent environment (`T3_ACP_MCP_ENDPOINT`, `T3_ACP_MCP_AUTHORIZATION`, `T3_ACP_MCP_NODE`, `T3CODE_THREAD_ID`, and so on) are not passed to the child process environment, and specifying them with `set` or with an `allow` that does not contain `*` in the environment rules becomes a settings error. Passing a non-empty `mcpServers` does not connect, start, or add tools, and credentials do not appear in diagnostics or records.
  - **Approval scope and display**: Returning an `optionId` that was not presented in `session/request_permission` for a pending request results in `Denied`, and a duplicate or late response to an ID that is no longer pending is ignored and does not change a settled result or permission set. One-time confirmations (`escalate`, writes to `.agents`, execution that imports a file that `read` does not open, `create_project`, writes outside the range) do not offer `allow_always`, and a second call after permission asks for confirmation again. In an ordinary effect confirmation, `allow_once` lets the first execution (including the recheck) pass without being remembered in the session (the second call asks again, and is refused if the recheck found more effects), and only `allow_always` remembers the effect in that session. The `toolCall` of `session/request_permission` carries the required facts (target, effects, sandbox range, `.agents` warning, the full command with control characters and long whitespace made visible) without omission, does not mix in the LLM's `justification`, and does not use the auto-approved kinds (`read`, `search`, `think`) as `toolCall.kind`.
  - **Race at the end of network confirmation**: In normal mode's `network = "proxy"`, when the end of the command (`ProxyRun::finish`) and the response to network confirmation (including `ApprovedForSession`) race, a response that arrives after the end does not add to the session's domain permissions.
  - **Cancellation and shutdown procedure**: In an ordinary confirmation wait, a network confirmation wait, a running child process, and a state where the `AgentEvent` channel is full, even when `session/cancel`, EOF on standard input, a write failure on standard output (broken pipe), or a state where the client keeps standard output open without reading and closes only standard input occurs, the child process and the session are cleaned up without deadlock. For `session/cancel` that keeps the connection, return `stopReason: "cancelled"` to the original `session/prompt` exactly once after the last `session/update`.
  - **Version 1 wire format and session switching**: Negotiate by returning `1` to an `initialize` request with `protocolVersion: 2`. Round trips of `session/new`, `session/load`, `session/set_config_option`, `session/prompt`, and `session/cancel` match the version 1 schema, and switching sessions or resending history with `session/load` does not leak the approval state of the previous session.

[Decision] The safety property tests expand their scope by stage: P2 adds the child process boundary, and P4 adds the operations that the main process performs instead (rewind, `create_project`, `web_fetch`, and the screen), and then all are run again ([Roadmap](../00-overview/00-03-roadmap.md)). Do not use a pass in P2 as the safety basis for features added in P4. Test results include the OS and its version, the CPU type, the kernel version, the Landlock ABI version, and the language implementation's version and hash. Rationale: The result changes with the presence of OS features, so keep which environment the result was confirmed in.

The Linux tests run the aarch64 targets inside Apple's `container` on macOS (a tool that runs containers in a lightweight Linux virtual machine), and the x86_64 targets in podman on the x86_64 Linux test environment ([Implementation plan](../../plan/00-common.md), "Checks"). The default kernel of `container` does not have Landlock, so tests that need Landlock run only on the x86_64 machine. A pass in one environment does not mean a pass with another kernel version and CPU type. The prototype shows the environments confirmed and the features checked at startup ([CLI and settings files](../05-interface/05-01-cli.md), "doctor").

### Preparing the language implementation

[Decision] The Benitoite language implementation that the tests use is built from the source of the `v0.0.15` tag, and its path is given by an environment variable (`BENITOITEH_TEST_BENITOITE`). When it is not given, tests that need the language implementation fail and show the reason (they are not skipped). Rationale: Skipping would let checks pass without confirming the exchange with the language implementation.

### Checks to pass before completion

[Decision] Pass the following before integrating work.

1. `cargo fmt --check`
2. `cargo clippy --all-targets` (with `[workspace.lints]` and `warnings = "deny"` in `.cargo/config.toml`, treat warnings as errors)
3. `cargo test`
4. `cargo deny check licenses advisories`

    Rationale: Checking licenses alone cannot detect known vulnerabilities in dependency crates. Also fail when the advisory database cannot be obtained, and prevent checks from passing without confirming advisories.

5. Measurement of the size of the release build executable ([Performance](../06-impl/06-02-performance.md), "Measurement method")

Place `scripts/check.sh` as the mechanism that runs the checks together (the designer approved this on 2026-11-16).
