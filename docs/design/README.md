# Design documents

Design documents for `benitoiteh`, the prototype of an in-house agent harness for the functional scripting language [Benitoite](https://github.com/tecogonaz0439/Benitoite). The prototype is written in Rust and is a separate program from the Benitoite language implementation (`benitoite`).

The prototype implements restricted mode and normal mode, three provider adapters, the OS sandbox, confirmation, an interactive screen and non-interactive execution, ACP, session recording and resuming, compaction, and evaluation tools. The compaction evaluation and whether to adopt the plan tool remain ([Implementation plan and work status](../plan/README.md)). These design documents have been checked against the prototype implementation and describe only what is implemented (AGENTS.md, "Design stage and after the prototype"). Unimplemented proposals are placed in [proposals.md](proposals.md). Undecided and needs-verification items are managed as `TODO-nnn` in the private TODO ledger (docs/todo), and the body text refers to them as "(TODO-nnn in docs/todo)". Do not link to the ledger.

The Benitoite version that the design assumes is `v0.0.15`. The documents were written assuming `v0.0.5`, revised for `v0.0.6` on 2026-10-17 and for `v0.0.7` on 2026-10-18, updated to `v0.0.12` on 2026-10-27 per the designer's instructions, updated to `v0.0.14` on 2026-12-05, and updated to `v0.0.15` on 2026-12-09. Only the evaluation tools were copied from `v0.0.8` on 2026-10-18 ([Source](../../tools/skill-eval/SOURCE.md#写した元)).

## Structure and how to read

- `00-overview/` covers goals, the architecture overview, stages, and terminology. Read [Goals and design principles](00-overview/00-01-goals.md) first.
- `01-agent/` specifies agent behavior (loop, modes, tools, context, sessions).
- `02-providers/` specifies communication with LLM providers.
- `03-safety/` specifies the threat model, the OS sandbox, and user confirmation.
- `04-benitoite/` specifies integration with the Benitoite language implementation.
- `05-interface/` specifies the CLI, settings files, and the interactive screen.
- `06-impl/` specifies the crate structure and performance goals.
- `07-quality/` specifies testing and evaluation.
- `08-appendix/` contains research on the harnesses referenced, the mapping to the Benitoite pre-study, and records of external reviews.
- The body states current decisions, with a short reason immediately after the decision as "Rationale: ...".
- Undecided and needs-verification items are managed as `TODO-nnn` in the private TODO ledger (docs/todo), and the body text refers to them as "(TODO-nnn in docs/todo)". Do not link to the ledger.
- Unimplemented proposals are managed in [proposals.md](proposals.md).

Links to the Benitoite design documents and the pre-study use GitHub URLs that point to `v0.0.15`. The tags of earlier versions are not published, so sources for facts about earlier versions (such as "as of `v0.0.6`") also point to `v0.0.15` when the linked file still supports the fact; when it does not, the link is removed and the older path is kept in the text. The body names the earlier version. Items of the Benitoite docs/todo (private) are also cited in the body as "(TODO-nnn in docs/todo)".

## Legend

- [Decision] Agreed with the designer
- [Provisional] Tentative default direction. Wait for the designer's confirmation, or verify in the prototype before making it [Decision]
- [Undecided] Options under consideration. Not placed in the body; becomes an item in the private TODO ledger (docs/todo)
- [Needs verification] Requires prototype work, actual measurement, or confirmation against primary sources. Not placed in the body; becomes an item in the private TODO ledger (docs/todo)

The status of a chapter has two levels, draft and final, and is written at the start of each chapter. "Final" means that the chapter has been checked against the implementation. A chapter that still has [Provisional] marks is also "Final" if it has been checked against the implementation. [Provisional] waits for the designer's confirmation. The "Open items" at the start of each chapter lists the undecided and needs-verification items that the chapter refers to in its body. The body also touches on items from other chapters.

## Table of contents

### Overview (`00-overview/`)

| Chapter | Scope | Status |
|---|---|---|
| [Goals and design principles](00-overview/00-01-goals.md) | Purpose, relationship to the pre-study, scope, performance goals, design principles | Final |
| [Architecture overview](00-overview/00-02-architecture.md) | Process structure, data flow, where state is kept | Final |
| [Roadmap](00-overview/00-03-roadmap.md) | Approach, stages and completion conditions, division of work, decisions after the prototype | Final |
| [Glossary](00-overview/00-04-glossary.md) | Technical terms used in this design document | Final |

### Agent (`01-agent/`)

| Chapter | Scope | Status |
|---|---|---|
| [Agent loop](01-agent/01-01-agent-loop.md) | Turn flow, tool execution, interruption, cancellation, retry, limits, loop detection, events | Final |
| [Modes](01-agent/01-02-modes.md) | Restricted mode and normal mode, three layers of protection, choosing a mode | Final |
| [Tools](01-agent/01-03-tools.md) | Tool shapes and common rules, list by mode, individual tools, output truncation, files not read | Final |
| [Context management](01-agent/01-04-context.md) | Context structure, system prompt, Skill placement, instruction files, estimation, compaction, reasoning content | Final |
| [Sessions](01-agent/01-05-sessions.md) | Records, resuming, rewind, session temp directory | Final |

### Providers (`02-providers/`)

| Chapter | Scope | Status |
|---|---|---|
| [Provider layer](02-providers/02-01-provider-layer.md) | Common model, three adapters, feature table, authentication information, HTTP | Final |

### Safety (`03-safety/`)

| Chapter | Scope | Status |
|---|---|---|
| [Security model](03-safety/03-01-security-model.md) | Trust, assets to protect, trust boundary, guarantees by mode, what is not guaranteed | Final |
| [OS sandbox](03-safety/03-02-sandbox.md) | Supported OSes, how the sandbox is applied, policy, programs permitted to run in restricted mode, normal-mode policy | Final |
| [User confirmation](03-safety/03-03-approval.md) | Restricted-mode confirmation, scratch scripts, normal-mode approval policy, non-interactive | Final |
| [Secret input](03-safety/03-04-secrets.md) | Principle of not passing secrets through the LLM, using existing mediators, mediation by `benitoiteh`, language implementation effects, reasons for not using MCP | Final |

### Benitoite (`04-benitoite/`)

| Chapter | Scope | Status |
|---|---|---|
| [Benitoite integration](04-benitoite/04-01-benitoite-integration.md) | Finding the language implementation and checking its features, obtaining Skill documents, startup, diagnostics, inspection report, reference documents | Final |

### Screens and CLI (`05-interface/`)

| Chapter | Scope | Status |
|---|---|---|
| [CLI and settings files](05-interface/05-01-cli.md) | Command line, exit status, `exec` output, settings files, data locations | Final |
| [Interactive screen](05-interface/05-02-tui.md) | Screen structure, output, input operations, confirmation screen, `/` commands | Final |
| [ACP (editor integration)](05-interface/05-03-acp.md) | Trust boundary of `benitoiteh acp`, JSON-RPC methods, passing events and confirmations | Final |

### Implementation (`06-impl/`)

| Chapter | Scope | Status |
|---|---|---|
| [Crate structure](06-impl/06-01-crate-structure.md) | Modules, threads, dependency criteria and candidates, build settings, lints | Final |
| [Performance](06-impl/06-02-performance.md) | Goals, measurement method, design choices for speed | Final |

### Quality (`07-quality/`)

| Chapter | Scope | Status |
|---|---|---|
| [Testing](07-quality/07-01-testing.md) | Principles, ownership boundary, mock provider, fixed strings, safety property tests | Final |
| [Evaluation](07-quality/07-02-evaluation.md) | Tasks, comparison targets, evaluation scale and cost limits, metrics, options decided by evaluation, conditions and results of stage M, evaluation procedure | Final |

### Appendix (`08-appendix/`)

| Chapter | Scope |
|---|---|
| [Prior art](08-appendix/08-01-prior-art.md) | Research on Codex CLI, Pi Coding Agent, and DeepSeek Harness, and what was adopted and not adopted |
| [Pre-study mapping](08-appendix/08-02-pre-study-mapping.md) | Handling of Benitoite ADRs 0194 and 0340–0348 and the pre-study items |
| [External review records](08-appendix/08-03-external-review.md) | External review findings and the handling of each finding |
| [Linux sandbox study record](08-appendix/08-04-linux-sandbox.md) | Examination of ways to realize protected paths and unreadable locations on Linux, and the designs of other harnesses |

### Unimplemented proposals

- [List of unimplemented proposals](proposals.md)
