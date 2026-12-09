# Goals and design principles

- Status: Final
- Open items: (TODO-399 in docs/todo), (TODO-400 in docs/todo), (TODO-455 in docs/todo), (TODO-482 in docs/todo), (TODO-491 in docs/todo)

## Purpose and scope

This chapter specifies the goals of the prototype harness `benitoiteh`, its relationship to the Benitoite pre-study, its scope and what lies outside it, a summary of the performance goals, and the design principles.

## Background

- Benitoite is a statically typed functional scripting language that aims to let users automate tasks through an LLM writing and modifying scripts without learning the language. The user decides the task and the permitted operations; the language implementation checks conformance to the type and effect rules; the LLM writes and modifies code and explains diagnostics ([Benitoite design document 00-01 "Goals and design principles"](https://github.com/tecogonaz0439/Benitoite/blob/v0.0.15/docs/design/00-overview/00-01-goals.md)).
- The Benitoite pre-study examined giving the language implementation its own agent harness as a feature after the first release. The purpose is to create an entry point where the language implementation can enforce pre-run confirmation while limiting the scope of operations with types and effects, and to control LLM-based testing (syntax measurement and Skill evaluation) together with the language implementation (06-08 "Agent harness").
- The pre-study determined that the agent harness is built after server mode (a daemon with runtime permission control and an OS sandbox) and that no path runs it on a version without server mode (ADR 0342, decision 3). Server mode is not implemented as of the latest release `v0.0.15` ([Benitoite CHANGELOG](https://github.com/tecogonaz0439/Benitoite/blob/v0.0.15/CHANGELOG.md), 0.0.15).

## Specification

### Purpose

[Decision] The prototype has the following four purposes.

1. **Verify the pre-study design with a working implementation**. Check how far restricted tools, effect-based pre-run confirmation, and placing Benitoite Skills in the context can balance the success rate of LLM script writing with user safety.
2. **Build a harness with two modes**. Have a restricted mode that does not let the LLM use scripting languages other than Benitoite, and a normal mode that behaves like a general harness ([Modes](../01-agent/01-02-modes.md)).
3. **Build a small, fast, high-performance harness**. Show by measurement that the executable is small, runs fast, and performs as an agent no worse than the main harnesses ("Performance goals" below).
4. **Obtain material for decisions after the prototype**. Decide from the prototype results whether to merge it into the Benitoite language implementation or keep it independent ([Roadmap](00-03-roadmap.md), "Decisions after the prototype"). By 2026-11-05 the designer had decided that the language implementation and the harness remain separate repositories and that the distributed executables are not combined.

### Relationship to the pre-study

[Decision] The pre-study decisions are carried over except where they do not fit the prototype's conditions. The points not carried over and their reasons are as follows (approved by the designer on 2026-10-16). After server mode and runtime permission control are implemented in Benitoite, check that implementation and review the points in this table (especially the design that does not go through server mode) ([proposals.md](../proposals.md), "Review after server mode implementation"). The overall mapping for each decision is collected in [Pre-study mapping](../08-appendix/08-02-pre-study-mapping.md).

| Pre-study decision | Prototype | Reason |
|---|---|---|
| Do not create a path that runs the agent harness on a version without server mode (ADR 0342, decision 3) | Runs without server mode. `benitoiteh` applies an OS sandbox to the language implementation's child process | Server mode is not implemented. The prototype is not a language implementation distribution, and it substitutes an OS sandbox inside the prototype for the isolation that the pre-study required of server mode |
| Connect directly to the daemon's communication port (ADR 0346) | Starts the language implementation's CLI as a child process | Same as above |
| Make it the language implementation subcommand `benitoite agent` (reserved in ADR 0209, example in ADR 0343) | Make it a separate executable `benitoiteh` | User requirement. Whether to merge is decided after the prototype |
| Do not provide a shell as a tool (ADR 0344, decision 5) | Enforce only in restricted mode. Normal mode has a shell | User requirement (normal mode) |
| Do not provide compaction or conversation resuming at first (pre-study assessment) | Provide them | The agent performance goal includes being able to continue long work |
| Use existing OSS for the LLM API client (ADR 0194, decision 4) | Build the provider adapters in-house on top of OSS for HTTP and TLS | The prototype uses threads instead of an async runtime (06-01). Converting requests and responses for three wire APIs is an amount that can be written in-house on top of the HTTP layer. The pre-study also mentioned that a layer absorbing differences between compatible endpoints might be easier to maintain in-house |
| Four providers (ADR 0340) | Built three adapters and added Sign in with ChatGPT. Whether to add a dedicated Gemini adapter was made an open question on 2026-12-05 (TODO-491 in docs/todo) | Prepare the providers needed for evaluation first |

### Scope

The prototype provides two modes, three provider adapters, restricted-mode and normal-mode tools, OS sandboxes (macOS and Linux), user confirmation, an interactive screen and non-interactive execution, session recording, resuming, and rewind, compaction, loading the user's Agent Skills (added on 2026-10-19. [Context management](../01-agent/01-04-context.md), "User Agent Skills"), and evaluation tools.

[Decision] The following are not included in the prototype scope. The reasons are given in each chapter.

- Windows support ([OS sandbox](../03-safety/03-02-sandbox.md)).
- MCP clients and servers. Tools of external MCP servers do not pass type and effect checking, so they break the properties of restricted mode (ADR 0344, decision 5). For Agent Plugins 1.0 plugins, only the Skill component is read, and the MCP server component will be supported in the future (the designer decided on 2026-10-19. [Context management](../01-agent/01-04-context.md), "Plugins from Agent Plugins"). Its handling is decided in (TODO-482 in docs/todo). When to support MCP in normal mode is decided after the prototype, and whether to handle it in restricted mode is examined when checking the Benitoite server mode implementation and reviewing the prototype harness design ([proposals.md](../proposals.md), "Review after server mode implementation") (TODO-455 in docs/todo).
- Sub-agents and plan mode. This follows the principle of staying small (below). Pi's author also did not put sub-agents in the core, calling them "a black box inside a black box". The tool for writing plans is decided by evaluation (TODO-400 in docs/todo).
- Git tools (TODO-399 in docs/todo).
- Using different models by role (ADR 0343).
- Inference with local weights, cloud platform authentication, and Apple Foundation Models (ADR 0340).
- Extension mechanisms (plugins). Integration with editors and integrated screens (T3Code and so on) is handled as an addition after prototype P5 through `benitoiteh acp` over ACP (Agent Client Protocol) on standard input/output ([ACP (editor integration)](../05-interface/05-03-acp.md)) [Provisional].

### Performance goals

[Decision] Performance is shown by the following two. Values and measurement methods are specified in each chapter.

- **Execution performance**: Executable size, startup time, and memory usage ([Performance](../06-impl/06-02-performance.md)).
- **Performance as an agent**: Task success rate, check-fix count, and token volume on Benitoite Skill evaluation tasks, compared with the main harnesses running the same model (DeepSeek Harness, Claude Code, and the Antigravity CLI) ([Evaluation](../07-quality/07-02-evaluation.md)).

### Design principles

[Decision] When in doubt, choose by the following principles. When they conflict, the lower number takes priority.

1. **Make the safety properties impossible to break with LLM output**. Put confirmation and the OS sandbox where the LLM cannot bypass them. Do not weaken the safety properties for performance or usability.
2. **Decide by measurement**. Decide performance-related choices (tool shapes, context construction, dependency crates) by measurement results. Do not claim improvements that have not been measured.
3. **Keep it small**. Keep the number of tools, the length of the system prompt, and dependency crates to what is needed. DeepSeek Harness prepares a minimal configuration of one tool and a one-sentence system prompt for evaluation, and Pi centers on four tools and a system prompt of about 400 tokens ([Prior art](../08-appendix/08-01-prior-art.md)).
4. **Match shapes familiar to LLMs**. Write tool names, arguments, and results in shapes that main LLMs have seen in training.
5. **Do not break the cache**. Grow the content sent to the LLM only by appending, and do not change the beginning ([Context management](../01-agent/01-04-context.md)).
6. **Do not hinder merging**. Conform to the Benitoite language implementation's conventions (lints, dependency crates, document style) so that either decision remains possible after the prototype.

### Name

[Decision] The executable name is `benitoiteh`, the mode names are restricted mode and normal mode, and there are only two modes (the designer decided on 2026-12-05).
