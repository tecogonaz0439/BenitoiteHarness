# Roadmap

- Status: Final
- Open items: (TODO-399 in docs/todo), (TODO-400 in docs/todo), (TODO-406 in docs/todo), (TODO-424 in docs/todo), (TODO-455 in docs/todo), (TODO-469 in docs/todo), (TODO-482 in docs/todo), (TODO-489 in docs/todo), (TODO-491 in docs/todo)

## Purpose and scope

This chapter specifies the stages from design to prototype completion, the completion conditions of each stage, the division of work, and the criteria for decisions after the prototype.

## Background

- Codex CLI (GPT-6.1-Sol, reasoning depth high) produces the design documents, the implementation plan, and the prototype implementation. Claude Code serves as orchestrator and reviewer (implementation on 2026-10-17, design documents and implementation plan on 2026-10-20, per the designer's instructions. `AGENTS.md`).
- The Benitoite language implementation was built with Claude Code producing the design documents and the implementation plan, LLM sub-agents implementing according to the implementation plan, and Claude Code checking all work as orchestrator (Benitoite's AGENTS.md, "Project overview").

## Specification

### Approach

[Provisional]

1. Produce the design documents (this book) and revise them based on external review (ChatGPT Pro).
2. Produce the implementation plan (`docs/plan/`) for each stage. The implementation plan is written in enough detail that implementation is possible from the design documents and the implementation plan alone.
3. Claude Code acts as orchestrator and assigns implementation work to Codex. Each work item gets its own git branch and working tree (git worktree), and the orchestrator checks it before merging into `gamou`.
4. When the completion conditions of a stage are verified, change the design documents' [Provisional] marks to [Decision] to match what was verified, or revise them.

### Stages

[Provisional]

| Stage | Content | Completion conditions |
|---|---|---|
| P0 Preparation | Workspace and lint settings, importing the Skill from `v0.0.6`, measuring the size of candidate dependencies, checking the items requiring verification and the undecided items that affect the design, and a small prototype of the sandbox helper | An empty executable built for the three target environments and passed the checks. The sandbox helper applied macOS and Linux policies to a dummy static program and checked the permitted and rejected operations (execution, reading and writing, external Unix IPC, inherited file descriptors). Decided whether `unsafe` is needed. Measured the size of a build with all the required features. Reflected the results for the items requiring verification and the undecided items that affect the design in the design documents. Kept restricted mode on Linux in the prototype scope |
| P1 Core | The common model (including native items), the `openai-chat` and `anthropic-messages` adapters, the agent loop, `read`, `glob`, `grep`, `write`, `edit`, `exec`, session records (including the record format needed for resuming), and the mock provider | With the mock provider, a run using tools completed under `exec`, and tests confirmed the records and the JSON Lines output. Tests confirmed that native items are sent back without changing their order or identifiers, and that tools are not executed on stream disconnection or on output limits |
| P2 Restricted mode | Integration with the language implementation, the `benitoite_*` tools, reading the inspection report, pre-run confirmation (non-interactive `--allow`), OS sandboxes on macOS and Linux, cleanup of descendant processes, and the check after write | The restricted-mode items in "Safety property tests" in [Testing](../07-quality/07-01-testing.md) (including not leaving descendant processes, and the alternative handling when macOS has no way to do so) passed on macOS and Linux (aarch64 inside `container`, and items requiring Landlock inside podman on an x86_64 machine. [Testing](../07-quality/07-01-testing.md), "Safety property tests"). One Benitoite task was completed with a real provider (after the designer's approval) |
| P3 Normal mode | `bash`, the normal-mode sandbox and approval policy, `openai-responses`, and project instruction files | The normal-mode items in the safety property tests passed |
| P4 Interactive use and long work | The interactive screen, `/` commands, compaction, resuming, rewind, `create_project`, `web_fetch`, and `doctor` | With the mock provider, tests confirmed compaction (including overflow compaction), rewind, and resuming. All safety property tests, including the main-process operations added in P4, were run again and passed |
| P5 Evaluation | Evaluation on Benitoite tasks, evaluation on normal-mode tasks, comparison of the options decided by evaluation, and performance measurement | The records in [Evaluation](../07-quality/07-02-evaluation.md) and [Performance](../06-impl/06-02-performance.md) are complete, and the options to be decided by evaluation were settled except the compaction evaluation and whether to adopt the plan tool. The compaction evaluation postponed the decision and is waiting for a paid trial (TODO-406 in docs/todo). Whether to adopt the plan tool was not compared in P5 and will be decided in (TODO-400 and TODO-489 in docs/todo) |
| P6 Decisions after the prototype | "Decisions after the prototype" below | The designer decides |

P0 through P4 are complete. P5 still leaves the compaction evaluation and the decision on whether to adopt the plan tool. The compaction evaluation postponed the decision and is waiting for a paid trial (TODO-406 in docs/todo). Whether to adopt the plan tool was not compared in P5 and will be decided in (TODO-400 and TODO-489 in docs/todo).

On 2026-10-17, the designer's instructions reordered part of the stages. While waiting for the release of the language implementation's `v0.0.7`, work that did not depend on it (sandbox items, normal mode, and so on) was advanced first. Integration with the language implementation is built using features added to the language implementation in `v0.0.7` (such as effect reporting. [Benitoite integration](../04-benitoite/04-01-benitoite-integration.md), "Requests to the language implementation"), so building it before the release would require rebuilding it. Other work can be verified with the mock provider and advanced while waiting. The stage completion conditions do not change.

Importing the Benitoite evaluation tool waits until the stage that uses it. The evaluation tool is not used until P5, and if a new language implementation release appears after the import, it would have to be imported again.

Among the postponed items, the tool for writing plans, `update_plan`, was added as `agent.plan_tool` (default `false`). The git tools and the OS keystore are handled in (TODO-399 and TODO-424 in docs/todo). Whether to add a dedicated Gemini adapter is an open question (TODO-491 in docs/todo). [Decision] Sign in with ChatGPT was added regardless of evaluation results (the designer decided on 2026-10-18). Rationale: API keys cannot use a ChatGPT subscription, and without the subscription the feature is hard to keep using not only for the designer but also for other users. [Decision] Loading the user's Agent Skills ([Context management](../01-agent/01-04-context.md), "User Agent Skills") was also decided to be added before P6 regardless of evaluation results (the designer decided on 2026-10-19). Rationale: Being able to distribute tools written in Benitoite as Skills and have the LLM use them provides material for the decisions after the prototype. [Decision] The session tree (keeping a branched conversation and starting another branch from an earlier point) and reading image files ([Tools](../01-agent/01-03-tools.md), "read". Reading images and resizing PNG and JPEG files that exceed the limit were implemented) were also decided to be added (the designer decided on 2026-10-19). [Decision] Loading the Skill component of Agent Plugins 1.0 plugins ([Context management](../01-agent/01-04-context.md), "Plugins from Agent Plugins") was also decided to be added. The MCP server component will be supported in the future (the designer decided on 2026-10-19). Its handling is decided in (TODO-482 in docs/todo). [Decision] The session tree, reading image files, secret input stages 1 and 2 ([Secret input](../03-safety/03-04-secrets.md). Stage 1 is handled in (TODO-469 in docs/todo)), and Sign in with ChatGPT were all decided to be added before P6 (the designer decided on 2026-10-19).

### Division of work

[Provisional]

- Codex produces the design documents, the implementation plan, the implementation, and their updates. The orchestrator (Claude Code) assigns work and performs inspection, checking, review, and merging (the designer's instructions on 2026-10-20). Codex is not used for review.
- Implementation is done by Codex CLI (GPT-6.1-Sol, reasoning depth high) for each work item in the implementation plan. A new Codex session is started for each work item and runs in a form that can write only inside the working tree (`workspace-write`). Only one runs at a time (the designer's instructions on 2026-10-17).
- Before starting Codex for implementation, Claude Code inspects the work document against the design documents and existing code. Rationale: If a document inconsistency stops Codex, usage is wasted (a practice learned from modifying the Benitoite language implementation).
- Checks and evaluations that call real LLM APIs are performed after obtaining the designer's approval.

### Decisions after the prototype

When the prototype is finished, the designer judges the prototype results. The material for the decision is placed in "Points to report at P6" in [proposals.md](../proposals.md). [Decision] The language implementation does not have its own agent harness (`benitoite agent`); `benitoiteh` takes that role (the designer decided on 2026-12-07). The harness is not merged into the language implementation, and the repository and distributed executable remain separate as in the following [Decision].

[Decision] The language implementation and the harness are separate repositories, and the distributed executables are not combined. Separate repositories were decided on 2026-10-20, and not combining the distributed executables on 2026-11-05. `benitoiteh` remains a separate executable. Rationale: The repositories are not integrated into one, so there is no premise for combining everything into one executable. Candidate merge forms and their costs are kept as a record of consideration in "Points to report at P6" in proposals.md.

### Review after server mode implementation

The content of the review after server mode and runtime permission control are implemented is placed in "Review after server mode implementation" in [proposals.md](../proposals.md) (TODO-455 in docs/todo).
