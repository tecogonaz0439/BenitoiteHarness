# External review records

This chapter records the findings of external reviews of the design document and the handling of each finding (whether it was adopted, not adopted, and why). This chapter gives only the key points of the findings. The request text and the results are not published.

## 2026-10-16 ChatGPT Pro review

### Scope and procedure (2026-10-16)

- Target: the design document as of 2026-10-16 (the version reviewed at that time).
- Material: the request text and the results are not published.
- Reviewer: ChatGPT Pro (requested by the designer). There were 33 findings, with severity "fix before implementation" for 16, "fix during implementation" for 15, and "matter of preference" for 2.
- Procedure: For each finding, we read it against the relevant description in the design document, confirmed the external facts it cited with primary sources, and then decided whether to adopt it. The verified external facts are listed in "Verified external facts" below.

The overall assessment was that "the overall framework is worth implementing, and we can proceed to the P0 feasibility check, but the following should be decided first: the complete restricted mode on Linux, the operations the main process performs on behalf of others, the lifetime of descendant processes, and the shape of the provider history." In response to this assessment, we wrote these into the design document and added them to the completion conditions of P0 to P2.

### Handling of each finding (2026-10-16)

"Adopt" means as the finding says; "Adopt in a different form" means the problem was accepted but a different fix was chosen; "Adopt in part" means only part of the finding was adopted. The chapters changed are the chapters mainly changed by that finding.

| No. | Key point of the finding | Handling | Chapters changed | Points not adopted and reasons |
|---|---|---|---|---|
| 01 | Because the main process reads the source line from the position in the diagnostic JSON, a script can make it read outside the range at a falsified position | Adopt | 04-01, 03-01 | Do not adopt matching against a ledger of sources loaded by the check. If the same rules as `read` are applied to reading the attached line, nothing other than what the LLM can read with `read` is read, and without a ledger nothing newly readable is added |
| 02 | The Linux seccomp rules do not prevent sending a Unix datagram with a destination when not connected. Allowing the network also allows external Unix IPC | Adopt | 03-02, 03-01, 07-01 | — |
| 03 | When restricted mode is implemented on Linux, the narrower guarantees than on macOS conflict with the rule that does not allow a partial sandbox | Adopt | 03-01, 03-02, 00-03 | — |
| 04 | The order of processing in the sandbox helper and the file descriptors to inherit are not decided | Adopt | 03-02 | Do not provide a dedicated channel for reporting failure. Report with a fixed exit status; even if the target program fakes the same exit status, the error can only be toward the parent treating it as a failure, so this is sufficient |
| 05 | Every file operation in the main process needs an open method that withstands replacement of an intermediate directory | Adopt in part | 01-03, 01-05, 00-02 | The type names and division (such as the SafeFs in the finding) are decided in the implementation plan |
| 06 | Terminal control characters can spoof the confirmation screen | Adopt | 05-02, 03-03, 05-01 | — |
| 07 | The tool's rejection of hard links does not work for an existing hard link to an outside file | Adopt in part | 03-01, 01-05, docs/todo | Do not adopt the form that copies the work area to another entity. The design would change greatly. An existing alias cannot be created by LLM output alone (whether it can be created anew is to be confirmed), so we wrote that the unit of the guarantee is the name and made it show one when found |
| 08 | The check, the reading of effects, and the run read the same file separately, so they disagree if it is changed in between | Adopt in a different form | 03-01, 03-02, 04-01, 01-03 | Do not adopt the form in which `benitoiteh` makes an immutable copy of the input. A copy of the project is heavy, and the meaning of imports can change. We asked for a feature in v0.0.7 by which the language implementation confirms before the run, and until then wrote that the OS sandbox limits the run to the range of confirmed effects. For runs that did not confirm `Process.Run`, we narrowed it so that starting an allowed program is also refused |
| 09 | Runs of the language implementation also need rules to stop remaining descendant processes | Adopt | 03-02, 00-03, 07-01 | Of the finding's premises, the point that runs of the language implementation have no cleanup for a normal end does not apply (03-02's "Child process cleanup" specified it for all tools). We adopted the point of raising the stopping of descendants that left the group to a completion condition of restricted mode |
| 10 | In normal mode, if approval of `escalate` for the same command string is used repeatedly, a rewritten script runs outside | Adopt | 03-03 | — |
| 11 | Rules are needed to refuse overlap of the project, the session temp directory, the settings, and the data directories | Adopt | 03-02, 01-03 | We extended it to also refuse making the home directory a writable root. The type of the permission generation is decided in the implementation plan |
| 12 | How test targets are chosen and the targets whose effects are read can differ from the language implementation | Adopt in a different form | 04-01, 01-03, 03-03 | We did not rebuild the language implementation's way of choosing targets in `benitoiteh`, and limited the targets of `benitoite_test` to files only. Effects are the union of all `uses` in the file, without distinguishing test functions |
| 13 | The provider common model loses the original order and identifiers (Responses' `id` and `call_id`) | Adopt | 02-01, 01-05 | — |
| 14 | The rule that drops all providers' reasoning content after compaction conflicts with what DeepSeek requires | Adopt | 01-04, 02-01 | — |
| 15 | On resume, the same model name alone cannot reproduce the content before the thinking blocks (the system prompt and tools) | Adopt | 01-05, 01-04, 02-01 | Do not use the beta `drop_block` |
| 16 | Using namespaces can conflict with the rule that forbids `unsafe` | Adopt | 03-02, 06-01 | — |
| 17 | Rewind can delete a file that was not recorded as if it had not existed | Adopt | 01-05 | — |
| 18 | After a context overflow, adding a summary request to the same conversation causes another overflow | Adopt | 01-04, 01-01 | Do not adopt bundling a token counter (the finding does not ask for it either). We changed the estimate to a high value based on the byte count |
| 19 | A record format for resuming is needed separately from the screen events | Adopt | 01-05, 01-01 | — |
| 20 | A read started first can run before a write earlier in the same response | Adopt | 01-01 | — |
| 21 | The rule that discards output beyond 1 MiB conflicts with the rule that returns the end and keeps the whole | Adopt | 04-01, 01-03 | — |
| 22 | There is no means to read the truncated remainder of a long line without a shell | Adopt in part | 01-03 | Do not adopt adding an argument for the position within a line to `read`. To keep the tool shape familiar to the main LLMs ([Goals and design principles](../00-overview/00-01-goals.md), design principle 4). We made it possible to reach a position within a line with `grep` showing the surroundings of a match |
| 23 | A successful check after write does not always mean the written file was checked | Adopt | 01-03 | Do not adopt adding a structured field to the result; instead name the checked files in the text |
| 24 | The strict form and the end state of a stream need to be decided per provider | Adopt | 02-01, 01-01 | — |
| 25 | `ureq`'s time limit is a total time and does not become a limit on the time during which no data arrives | Adopt | 02-01, 01-01, docs/todo | — |
| 26 | A total limit on memory and disk is needed separately from the per-tool limits | Adopt in part | 02-01, 01-03, 01-05, 06-01 | Limiting the CPU and memory of child processes is not included in the prototype's scope |
| 27 | For `web_fetch`, the connection to the address judged, the TLS host name check, and the size after decompression need to be decided | Adopt | 01-03 | — |
| 28 | The safety tests need to be rerun for each OS feature and each stage | Adopt | 07-01, 00-03, 05-01 | — |
| 29 | How to measure the 8 MiB goal and the configuration to measure need to be decided | Adopt | 06-02, 00-03 | — |
| 30 | How to align evaluation conditions and how to divide failures need to be decided | Adopt | 07-02 | — |
| 31 | The settings of an untrusted project can choose the destination provider | Adopt in a different form | 05-01 | Instead of asking for confirmation, we removed the provider fields from the project settings. This avoids adding fields and confirmation |
| 32 | In addition to exact-match `edit`, make the form that passes multiple replacements at once a candidate for comparison | Do not adopt | — | There is no measurement that justifies changing the current form. Compare it if the number of `edit` calls becomes a problem in evaluation. Also do not adopt the opinion that fuzzy matching should only present candidates instead of applying the replacement. Pi reduces failures with the same matching ([Prior art](08-01-prior-art.md)) |
| 33 | Place cache breakpoints by looking at the number of blocks | Adopt | 02-01 | — |

Apart from the findings, we adopted the following from the opinions in the supplementary document.

- We changed the priority order of requests to the language implementation and added what is included in common in outputs 1 and 2 (the format version, the completeness of the result, and the list and hashes of loaded sources) (04-01).
- We added rules to align the differences in the form of per-provider reports of the number of tokens used (02-01, 01-04).

We did not adopt the following opinions.

- Changing the request fields of OpenAI's Responses API to those confirmed in the documentation. Because the designer has not confirmed the primary sources, they remain unconfirmed until they are confirmed in P3 (TODO-421 in docs/todo).
- Sending the specification that disables storage also in OpenAI's Chat Completions API. The primary sources have not been confirmed.

### Verified external facts

We confirmed them on 2026-10-16 with the following primary sources.

| Fact | Source | Chapters used |
|---|---|---|
| In DeepSeek's reasoning mode, when a request includes tools, send back the `reasoning_content` of all previous turns, including turns that did not call a tool. If it is missing, a 400 error occurs | [DeepSeek reasoning mode](https://api-docs.deepseek.com/guides/thinking_mode/) | 01-04, 02-01 |
| In DeepSeek's Anthropic-compatible endpoint, `cache_control` is ignored, `redacted_thinking` cannot be used, and `strict` and `eager_input_streaming` are not in the table | [DeepSeek Anthropic-compatible endpoint](https://api-docs.deepseek.com/guides/anthropic_api/) | 02-01 |
| Anthropic thinking blocks are checked in connection with the previous system prompt, tool list, and conversation. Moving `cache_control` does not matter. When keeping the newer side with an in-house summary, remove the thinking blocks of the turns kept | [preserved thinking](https://platform.claude.com/docs/en/build-with-claude/preserved-thinking), [compaction](https://platform.claude.com/docs/en/build-with-claude/compaction) | 01-04, 02-01 |
| Anthropic has at most 4 cache breakpoints, and searches up to 20 blocks before the breakpoint for a matching position | [Prompt caching](https://platform.claude.com/docs/en/build-with-claude/prompt-caching) | 02-01 |
| Landlock rules for abstract Unix sockets are from ABI 6 (Linux 6.12), and the right for path-based Unix sockets from ABI 9 (Linux 7.1). Applying the rules requires `no_new_privs` or `CAP_SYS_ADMIN` | [Landlock documentation](https://docs.kernel.org/userspace-api/landlock.html) and the documentation for each version | 03-02 |
| `rustix`'s `unshare` is deprecated since 1.1.0 and replaced by the `unsafe` `unshare_unsafe` | [rustix documentation](https://docs.rs/rustix/latest/rustix/thread/fn.unshare.html) | 03-02, 06-01 |
| `ureq` 3.4.2's time limits are all total times and do not include a limit on the time during which no data arrives | [ureq documentation](https://docs.rs/ureq/latest/ureq/config/struct.ConfigBuilder.html) | 02-01 |
| In OpenAI's strict mode, all arguments are required, and optional arguments are represented by adding `null` to the type. The `id` and `call_id` of a Responses function call item are different, and the tool result points to `call_id` | [OpenAI function calling](https://developers.openai.com/api/docs/guides/function-calling) | 02-01 |
| An unconnected Unix datagram socket can send with a destination specified | [unix(7)](https://man7.org/linux/man-pages/man7/unix.7.html), [send(2)](https://man7.org/linux/man-pages/man2/send.2.html) | 03-02 |
| When a directory is passed to Benitoite's `test`, it walks down and excludes lower packages that have `package.bnt` | [Benitoite v0.0.5 CLI](https://github.com/tecogonaz0439/Benitoite/blob/v0.0.15/docs/design/06-tooling/06-01-cli.md) | 04-01 |

### Added open issues

We added the feature that passes the set of effects allowed to the language implementation, the handling of thinking in compaction during tool calls, the upper limit on the total size of records, and a way to open files on macOS without going outside the range. Among the added items, the handling of thinking in compaction during tool calls is handled in (TODO-427 in docs/todo). We changed the content of several items. Among the changed items, the open one is (TODO-422 in docs/todo).

### Designer approval

On 2026-10-16, the designer approved the following among the points changed in response to this review. We changed the relevant descriptions in the design document to [Decision].

- Start restricted mode on Linux only when the Linux sandbox can be applied (03-01, "Scope of guarantees on Linux").
- Separate IP communication and external Unix IPC, and on Linux do not let processes create Unix domain sockets. In normal mode, named sockets between processes inside the sandbox also become unusable (03-02, "Policy elements").
- Make `escalate` approval apply only for that one time (03-03, "Approval policy in normal mode").
- Remove the fields that choose a provider from the project settings (05-01, "Project settings file").
- The priority order and content of requests to the language implementation (04-01, "Requests to the language implementation").

## 2026-11-21 ChatGPT Pro review (ACP support)

### Scope and procedure (2026-11-21)

- Target: the first draft of the ACP design (2026-11-21, before this review) (mainly [05-03 "ACP (editor integration)"](../05-interface/05-03-acp.md) and the ACP open items).
- Material: the request text and the results are not published.
- Reviewer: ChatGPT Pro (requested by the designer). There were 12 findings (severity "fix before implementation" for 10 and "fix during implementation" for 2) and judgments on the ACP open items.
- Commits of the primary sources referenced: the ACP specification and schema (commit `5ce539f03d2750e7f58a3ffdfab6919c2d04445c` of <https://github.com/agentclientprotocol/agent-client-protocol>), the ACP Rust SDK (commit `8ac65cf6b0b3371ae4d8231760cb91dad99e92ef` of <https://github.com/agentclientprotocol/rust-sdk>), and T3Code (commit `d5f8a7573a3817d8c20f7491e7672443355c4083` of <https://github.com/pingdotgg/t3code>).

### Handling of each finding (2026-11-21)

| No. | Key point of the finding | Handling | Chapters changed | Points not adopted and reasons |
|---|---|---|---|---|
| 01 | Even if `mcpServers` is ignored, the `T3_ACP_MCP_ENDPOINT`, `T3_ACP_MCP_AUTHORIZATION`, `T3_ACP_MCP_NODE`, and so on that T3Code passes to the startup environment are inherited by the child process, and the child process can call T3Code's MCP HTTP server directly and perform operations outside the sandbox | Adopt | 05-03, 03-02, 05-01 | — |
| 02 | T3Code's `parsePermissionRequest` and `deriveToolActivityPresentation` choose one description in the priority order of `command`, `title`, and `detail` and show it on the confirmation screen, so if only the raw command is put in `rawInput.command` and the facts in `content`, the sandbox range and the `.agents` warning drop from the confirmation screen | Adopt | 05-03 | — |
| 03 | T3Code may automatically return `selected` to confirmation requests according to the client policy (`clientPolicy.ts`), and the ACP response alone is not evidence that a human confirmed each time. The common rules of 03-03 are also written assuming the TUI screen | Adopt | 05-03, 03-03 | — |
| 04 | In the existing `ProxyRun::finish` and `decide` (`crates/benitoiteh/src/sandbox/proxy.rs`), there is a race in which a late confirmation response that arrives around the end of a command is added to the session's domain permission (`gate.session`) | Adopt | 03-02, 05-03 | — |
| 05 | For cancellation (`session/cancel`), standard input EOF, and standard output failure, a shutdown procedure is needed that does not wait in `Agent::emit` because reception of the bounded event channel (length 64) stopped, does not delay confirmation release because of output waiting, and does not wait to `join` an open `stdin` read thread | Adopt | 05-03 | — |
| 06 | A correspondence table is needed for `ApprovalKind`, the `facts` conditions, the ACP `options` (`optionId` and `kind`), the internal `ApprovalOutcome`, and the scope remembered in the session. T3Code's `Approve` button looks for `allow_once`, and the existing `remember_effects` remembers the effects in the session on `Approved`, so even for ordinary effect confirmation, the one-time `allow_once` and the session-memory `allow_always` need to be separated | Adopt | 05-03 | — |
| 07 | One boolean in `ExecArgs.interactive` cannot express the ACP preparation policy (non-interactive plan A at startup, `AcpApprover` at run time, network confirmation enabled, `askpass` disabled), and the confirmation connection of `NetworkGate` is also tied to `InteractiveApprover` | Adopt | 05-03 | — |
| 08 | The initial communication contract needs to be fixed to ACP version 1 (`protocolVersion: 1`), and the specification needs to finalize the rule for negotiating from a version 2 initialization request to version 1, the `params` and `result` of each method, the required absolute path for `cwd`, `configOptions`, and the exact JSON nesting of `session/request_permission` | Adopt | 05-03, docs/todo | — |
| 09 | The `sessionUpdate` kinds of `session/update` (`user_message_chunk`, `agent_message_chunk`, `agent_thought_chunk`, `tool_call`, `tool_call_update`, and `usage_update`), the `status: "pending"` of tools awaiting approval, the `used` (estimate of the current context) and `size` (`context_window`) of `usage_update`, and the typed stop reasons must be fixed | Adopt | 05-03 | — |
| 10 | Because ACP version 1 makes stdio MCP support a MUST, state that `benitoiteh acp`, which does not take in MCP, is "limited ACP version 1 support that does not use MCP", and state that a non-empty `mcpServers` is not rejected but its credentials are redacted and the ignoring is notified | Adopt | 05-03 | — |
| 11 | For the `ContentBlock` of `session/prompt`, `resource_link` with no content, the embedded `resource` (treated as untrusted content and not made the version read by `read`), and `image` holding base64 bytes (the bytes go through `benitoiteh __image` for validation and shrinking) must be specified separately | Adopt | 05-03 | — |
| 12 | In the official Rust SDK `agent-client-protocol` (5.4.0)'s `Cargo.toml`, `tokio` is in `dev-dependencies` and the normal dependencies are `futures` and so on, so the description of the reason not to use it must be corrected accurately | Adopt | 05-03 | — |

We also adopted all the judgments on the open items (option A for session concurrency, separating the confirmation of the version 1 specification from confirmation on a real machine, option A for the preparation policy, integration of network confirmation into `session/request_permission`, and disabling `askpass` based on the prohibition of secret input in `elicitation/create`), and reflected them in `05-03`, `07-01`, and `docs/todo`.

### Remaining items and handling in round 2 (revision check)

In the re-review of the draft revised after this review (2026-11-21; the result is not published), the policies of findings 01 to 12 from the previous round were judged to be reflected appropriately and the work could proceed to creating the implementation plan, and then six items R01 to R06 were raised as cross-chapter consistency and implementation boundary conditions. We adopted all of them and reflected them in the design document and the implementation plan.

| No. | Key point of the finding | Handling | Chapters and plan changed |
|---|---|---|---|
| R01 | The explanation of effect memory in 03-03 and the `.agents` section ("the effect confirmation itself is remembered as before") are inconsistent with ACP's `allow_once` (not remembered). Also, so that the first `allow_once` passes the recheck after approval, a mechanism is needed to pass a per-call approved effect set to re-execution separately from the session's `confirmed_effects` | Adopt | 03-03, 05-03, implementation plan |
| R02 | In the preparation policy table of 05-03, the wording of items 2 and 3 about exceeding `--allow` differs. The option table of 05-01 also needs to state the target entry points `tui`, `exec`, and `acp` | Adopt | 05-03, 05-01, implementation plan |
| R03 | The shutdown procedure must state the rules for when the channel from the main thread to the output thread is full, and for when the client keeps `stdout` open without reading and closes `stdin`, so that cancellation, event collection, and exit do not stop | Adopt | 05-03, 07-01, implementation plan |
| R04 | Treat `AgentEvent::Error` (including non-fatal diagnostics such as `storage_limit`) as a diagnostic, and decide the final response of `session/prompt` once from the typed `RunReport` and the cancellation state after collecting the remaining events | Adopt | 05-03, implementation plan |
| R05 | For `session/cancel` to a non-current `sessionId`, if it is a proper notification without an `id`, ignore it without responding, and return `-32602` only when it arrives as a request with an `id` | Adopt | 05-03, implementation plan |
| R06 | Correct the source path of `startTurnUnlocked` to `packages/provider-acp/src/server/adapter.ts`. Also state that `read`, `search`, and `think` subject to automatic approval are not used for `toolCall.kind` of `session/request_permission`, and that duplicate or late responses to an ID with no pending request are ignored and do not change the confirmed result | Adopt | 05-03, 07-01, docs/todo, implementation plan |
