# Unimplemented proposals

This document holds proposals that have not been implemented and have been removed from the design document chapters. The body of the design documents describes only what is implemented, and unimplemented proposals are placed here. Undecided and needs-verification items are placed in the private TODO ledger (docs/todo), not here.

## How to write entries

- For each chapter, place a `## <chapter number and title>` section in chapter-number order, and below it a `### <proposal name>` for each proposal. The `###` headings are unique within this document.
- Each entry gives the original chapter and section, the content of the proposal, related `TODO-nnn` (if any), and the original mark ([Decision], [Provisional], or none). The content of the proposal is moved without changing the meaning of the original text.
- A proposal that the designer decided ([Decision]) but that is not implemented keeps the [Decision] mark. Proposals not yet chosen become docs/todo items, and this document refers to them as `TODO-nnn`.
- Entries are not given new numbers.

When a proposal is implemented, return it to the original chapter of the design documents and delete the entry here.

On 2026-12-05 the designer decided to change the design document chapters to describe only what is implemented, to place unimplemented proposals here, and to place undecided and needs-verification items in the private TODO ledger (docs/todo).

## 00-03 Roadmap

### Points to report at P6

- Original chapter and section: 00-03 Roadmap, "Decisions after the prototype"
- Related `TODO-nnn`: none
- Original mark: none

The following points are reported at P6 as material for the decision.

- **Safety properties**: Whether the restricted-mode guarantees (R1–R5 in [Security model](03-safety/03-01-security-model.md)) were verified on macOS and Linux. What points could not be verified?
- **Performance**: Whether the executable size and speed goals were met. How the success rate and the counts on Benitoite tasks compare with Claude Code running the same model.
- **Differences from the pre-study**: Which of the properties that the pre-study required of server mode (agent profile, authentication on the approval screen, audit records) are missing in the design that applies an OS sandbox instead of server mode.
- **Candidate merge forms and their costs**:
  - (a) Import it as the language implementation's `agent` subcommand. The executable distributed to users becomes one. The cost is that the provider layer and screen dependencies are added to the language implementation executable (the language implementation is about 30 MB, so the size ratio is small), and that ADR 0342 decision 3 must be revised or server mode must be built first.
  - (b) Make it a separate crate and separate executable in the same repository. It can be released with the same version as the language implementation, and the executable can stay small.
  - (c) Keep it as an independent repository. Continue managing correspondence with language implementation versions through the versions of imported documents.
- **Requests to the language implementation**: Features wanted in the language implementation that the prototype found ([Benitoite integration](04-benitoite/04-01-benitoite-integration.md), "Requests to the language implementation").

### Review after server mode implementation

- Original chapter and section: 00-03 Roadmap, "Review after server mode implementation"
- Related `TODO-nnn`: (TODO-455 in docs/todo)
- Original mark: [Decision]

[Decision] After server mode and effect-based runtime permission control are implemented in Benitoite, check that implementation and review the prototype harness design (the designer's policy on 2026-10-16). The points to review are those in the table in "Relationship to the pre-study" in [Goals and design principles](00-overview/00-01-goals.md), especially the following. This review is separate from the decisions after the prototype and is timed with the server mode implementation (TODO-455 in docs/todo).

- Whether to change the design that starts the language implementation CLI as a child process to one that connects directly to the daemon's communication port (ADR 0346).
- The division of labor between the OS sandbox that `benitoiteh` applies and the server-mode agent profile (ADR 0192).
- The relationship between pre-run confirmation and the server-mode approval screen (ADR 0345, decision 2).
- Whether to replace matching against the language implementation's inspection report (`check --report=json`) and `--allow-effects` with the result of the server-mode pre-execution decision.
- Whether to handle MCP (including the MCP server component of Agent Plugins) in restricted mode. Whether it can be handled as a tool whose types and effects have been checked when server mode provides tools in MCP form (ADR 0346) (TODO-482 in docs/todo).

## 01-01 Agent loop

### Starting read tools during a response

- Original chapter and section: 01-01 Agent loop, "Tool execution", item 5
- Related `TODO-nnn`: none
- Original mark: [Decision]

[Decision] A call to a read tool that works only locally (`read`, `glob`, `grep`, `benitoite_check`, `benitoite_explain`, `benitoite_reference`; `web_fetch` is not included) may begin execution in the middle of the response stream, once its arguments have been fully received and it has passed validation, without waiting for the end of the response. This applies only to read tool calls that continue from the beginning of the response. A call that comes after a call whose parallelizability is "not allowed" (`write` and so on) is not started early. The results of calls started early and the read versions that `read` records are held as tentative until the response is confirmed to have ended normally, and are committed when confirmed. If the response does not end normally (output limit, disconnection, error, cancellation), discard the tentative results and records and follow the treatment in step 4 of "Turn flow". Rationale: Read tool execution can overlap with the time the LLM spends generating the rest of the response. Codex CLI starts tool execution when it finishes receiving response items. Starting a `read` after a `write` early would return the content before the write. The read version becomes a premise for later `write` and `edit`, so reads from a discarded response do not change records.

## 01-04 Context management

### Showing language implementation version differences to the LLM

- Original chapter and section: 01-04 Context management, "Environment information"
- Related `TODO-nnn`: none
- Original mark: [Decision] (part of the "Environment information" paragraph)

When the Benitoite language implementation version differs from the version for which the system prompt's description of the correspondence was verified, show that fact to the LLM ([Benitoite integration](04-benitoite/04-01-benitoite-integration.md), "Finding the language implementation and checking its version").

### Adding date changes during a session

- Original chapter and section: 01-04 Context management, "Environment information"
- Related `TODO-nnn`: none
- Original mark: [Decision] (part of the "Environment information" paragraph)

When the date changes during a session, add only the changed items in the same form before the next request.

## 01-05 Sessions

### Branch summaries and node names

- Original chapter and section: 01-05 Sessions, "Session tree"
- Related `TODO-nnn`: none
- Original mark: [Decision] (2026-10-19)

Branch summaries (having the LLM summarize the content of the branch being left and attaching it to the new branch) and naming nodes are postponed.

## 03-02 OS sandbox

### Adding unreadable locations in user settings

- Original chapter and section: 03-02 OS sandbox, "Policy elements"
- Related `TODO-nnn`: none
- Original mark: none

Let users add locations to the sandbox policy's "unreadable locations" in settings. Now, only fixed locations under the home directory and the `benitoiteh` settings and data directories are candidates.

## 03-03 User confirmation

### Localizing confirmation screen wording

- Original chapter and section: 03-03 User confirmation, "Confirmation in restricted mode"
- Original mark: none

Show the effect descriptions on the confirmation screen not only in English but also in the user's language. Do this together with the examination of localization that includes the language implementation.

## 03-04 Secret input

### Mediating secret input from inside the sandbox

- Original chapter and section: 03-04 Secret input, "Stage 2: `benitoiteh` mediates secret input"
- Original mark: none

Mediate secret input requests from commands inside the sandbox in a later version too. The path from inside the sandbox to the main process (such as a named pipe) is undecided because there are many points to verify, including interception by other processes.

### Using SSH connection libraries in restricted mode

- Original chapter and section: 03-04 Secret input, "SSH connections in restricted mode"
- Related `TODO-nnn`: (TODO-473 in docs/todo)
- Original mark: [Provisional]

After the language implementation has an SSH connection library (one that implements the connection inside the language implementation and does not start external programs), use that library in restricted mode (approved by the designer on 2026-10-19). Design the following on the `benitoiteh` side.

- **Effect and sandbox correspondence**: Show the SSH connection effect in pre-run confirmation and open the network in the OS sandbox only when permitted (now only `Http.Connect` and `Http.Listen` correspond to the network. [OS sandbox](03-safety/03-02-sandbox.md), "Restricted mode policy").
- **Key handling**: The restricted-mode sandbox does not allow reading `~/.ssh` and does not allow connecting to the mediator socket. Decide how to handle the locations the library may read if it reads key files, how to permit only a specific socket if `ssh-agent` is used, and how to combine with the stage 3 secret input effect if a passphrase is requested.
- **Verifying the connection target**: Who verifies the host key (`known_hosts`) and where, and how the first connection target is handled.

Rationale: A library inside the language implementation does not start external programs, and the connection is declared as an effect and appears in pre-run confirmation.

## 04-01 Integration with the Benitoite language implementation

### Deduplicating diagnostics without a location file against the same diagnostic with a location

- Original chapter and section: 04-01 Integration with the Benitoite language implementation, "Passing exit status and diagnostics"
- Related `TODO-nnn`: none
- Original mark: none

Remove a diagnostic without a location file (examined without following symbolic links) as a duplicate when there is at least one diagnostic with a location file that has the same severity, code, message, and location. The current implementation includes the display path in the deduplication key, so it does not treat diagnostics without a location and diagnostics with a location as the same.

## 05-01 CLI and settings files

### `--licenses`

- Original chapter and section: 05-01 CLI and settings files, "Command-line forms"
- Related `TODO-nnn`: none
- Original mark: [Decision]

Add `benitoiteh --licenses`. Its content was not specified in 05-01. Now it is a usage error, and `--help` also states that it is not available yet.

## 07-02 Evaluation

### Remaining scale and cost of stage M

- Original chapter and section: 07-02 Evaluation, "Evaluation scale and cost limits", "Remaining scale and cost of stage M"
- Related `TODO-nnn`: (TODO-406 in docs/todo)
- Original mark: [Provisional]

This is the plan, including the parts not yet run, for the number of evaluation runs and the estimated cost of stage M. The completion check and the normal-mode main runs were run and recorded. The compaction main runs in (TODO-406 in docs/todo) have not been run. When running stage M, use the runs, costs, and stop limits in this table as the starting point and obtain the designer's approval for each group.

[Provisional] The remaining three are run in the following groups. Trial runs are not included in the main runs. Here one trial means running one task under one condition from start to finish; one compaction trial includes seven stages of requests and the summary requests. Rationale: Do not mix preparation defects into the main success rate, and understand the cost of a long task as the sum over all stages.

| Group | Main conditions and runs | Trial runs | Total | Estimated cost per trial | Estimated total cost | Estimated sequential run time | Estimated cost already run |
|---|---|---:|---:|---|---|---|---|
| Completion check | 4 tasks × 2 conditions × 3 runs = 24 | The same 1 task × 1 run per condition = 2 | 26 | $0.012–0.02 | $0.31–0.52 | 13–52 min | [$0.31](../../tools/skill-eval/results/2026-10-20-p5-completion-check.md) |
| Compaction (TODO-406 in docs/todo) | 2 tasks × 3 conditions × 3 runs = 18 | The same 1 task × 1 run per condition = 3 | 21 | $0.06–0.20 | $1.26–4.20 | 42–126 min | [$0.143 (trial only)](../../tools/skill-eval/results/2026-10-21-p5-compaction-trial.md) |
| Normal mode | 10 tasks × 3 runs = 30 | 2 tasks × 1 run each = 2 | 32 | $0.03–0.08 | $0.96–2.56 | 32–96 min | [$0.095](../../tools/skill-eval/results/2026-10-21-p5-normal-mode.md) |
| Total | 72 | 7 | 79 | — | $2.53–7.28 | 87–274 min | about $0.55 (excluding the compaction main runs) |

Estimates for short tasks are based on DeepSeek's actual cost of about $0.012–0.02 per run through 2026-10-20 ([line number comparison record](../../tools/skill-eval/results/2026-10-20-p5-line-numbers.md), about $0.71 for 60 runs). Compaction has 3 stages and summary communication, and normal mode has source investigation and multiple command executions, so they are estimated higher. None of these amounts is guaranteed; they are reviewed after the trial runs. The 60 runs of the already completed line number comparison are not included in this table.

[Provisional] The initial cost stop limits are $0.60 for the completion check, $5 for the compaction evaluation, and $3 for normal mode. Before each trial run and main run, the orchestrator shows the designer the remaining runs, estimated cost and time, and the stop limit. Rationale: Do not determine the cost of long tasks from the results of short tasks alone; confirm it for each group.

The stop limit applies to the cumulative total of trial runs and main runs in the same group. When starting separately, the orchestrator subtracts the amount already used and passes the remainder to `--stop-cost`. Additional trials and increased runs are not included in the counts in the table and are presented to the designer again.

### Compaction comparison in stage M

- Original chapter and section: 07-02 Evaluation, "Compaction in stage M"
- Related `TODO-nnn`: (TODO-406 in docs/todo)
- Original mark: none

This is the plan for the paid comparison that has not been run yet, to decide the compaction reserve and retention values (TODO-406 in docs/todo). The body of 07-02 contains the table of three conditions, boundary values, seven-stage task, material generation, metrics, and aggregation. Here we place the conditions for success checked in the trial runs, adjustments when they are not met, and the number of main runs.

In the trial runs, confirm that compaction occurs under every condition and that, under the current-value condition and the condition that reduces only retention, `kept_items` for compaction across requests is greater than 0 and the actual retention amounts differ. In the reserve comparison, also confirm the differences in when compaction occurs. If these are not met, adjust the lengths and stage boundaries in common and fix them before the main runs. Additional trials are separately presented with runs and cost.

The main runs are 2 tasks × 3 conditions × 3 runs = 18 runs.
