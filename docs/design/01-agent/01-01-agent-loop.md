# Agent loop

- Status: Final
- Open items: none

## Purpose and scope

This chapter specifies the agent loop of `benitoiteh` (the processing that repeats requests to the LLM, receipt of responses, execution of tools, and return of results). The scope is the structure of a turn, receipt of streaming, the order and parallelism of tool execution, user interruption and cancellation, retry on errors, limits, and handling of repeated identical calls. Communication with providers is specified in [Provider layer](../02-providers/02-01-provider-layer.md), context compaction in [Context management](01-04-context.md), and the thread structure in [Architecture overview](../00-overview/00-02-architecture.md).

## Background

- Tool definitions and the parallel marker are specified in [Tools](01-03-tools.md).
- The loop designs of the harnesses consulted are collected in [Prior art](../08-appendix/08-01-prior-art.md). Pi and DeepSeek Harness both have a simple loop that receives a stream, executes tool calls, adds the results, and sends the next request.

## Specification

### Terminology

- **Request**: One message that the user sends from the input field.
- **Turn**: One request to the LLM, its response (text and tool calls), and the execution of the tool calls in the response.
- **Run**: The sequence of turns from receiving one request until the LLM finishes responding without calling a tool.

### Turn flow

[Decision] A run proceeds as follows.

1. Add the request to the conversation.
2. Estimate the context size, and compact it if the compaction condition is met ([Context management](01-04-context.md), "Compaction").
3. Send a request to the LLM and receive the response as a stream. Show the received text on the screen in arrival order.
4. Branch by the stop reason of the response. Use only stop reasons that were confirmed by receiving the provider's stop event. If the stream breaks before the stop event, or if an error event is received in the stream, treat the response as an error and do not execute the tool calls in the response.
   - No tool calls: if the condition of "Completion check" below is met, add the nudge and return to 2. Otherwise, end the run.
   - Tool calls: execute them in "Tool execution" below, add the results to the conversation, and return to 2.
   - Truncated by the output limit (the stop reason corresponds to `length`): do not execute the tool calls in the response, return `Tool call was not executed: the response hit the output token limit, so its arguments may be truncated. Re-issue the tool call with complete arguments.` as the result of each call, and return to 2. Rationale: The tool arguments of a truncated response may be cut off, and executing them may write broken content. Pi does the same.
   - Error: follow "Retry" below.

### Tool execution

[Decision] Tool calls in one response are executed as follows.

1. Validate each call in response order. Look up the tool name, repair the arguments, and validate them against the JSON Schema. For an unknown tool and a validation error, make the result of that call an error and do not execute it.
2. In response order, run each contiguous sequence of calls whose parallel marker is "allowed" as one block in parallel, and run calls whose marker is "not allowed" one at a time after the previous block finishes. Run at most 8 in parallel. Rationale: Running read tools in parallel reduces waiting time. Write tools and tools that execute have order-dependent effects, so they are not run in parallel. DeepSeek Harness parallelizes only the tools explicitly marked as parallelizable and treats the others as boundaries (a design that errs on the safe side).
3. Add the results to the conversation in response order, not in completion order.
4. A call that needs confirmation ([User confirmation](../03-safety/03-03-approval.md)) receives confirmation immediately before execution.

Starting read tools in the middle of a response is placed in [proposals.md](../proposals.md), "Starting read tools during a response".

### User interruption

[Decision] Text that the user enters during a run is handled as the following two kinds. Neither stops a running tool. This follows Pi's steering and follow-up design.

- **Steering** (the send key in the input field; see [Interactive screen](../05-interface/05-02-tui.md), "Input handling"): after all tool calls of the current response finish, and before the next request, add it to the conversation as a user message.
- **Follow-up** (Alt+Enter in the input field): after the run finishes, treat it as a new request.

### Cancellation

[Decision] When the user presses ESC, stop the processing at that time.

| Point stopped | How it is stopped |
|---|---|
| Waiting for or receiving the LLM response | Abort receiving the request. Show the partial response on the screen as interrupted and do not include it in the next request |
| During tool execution (child process) | Send `SIGINT` (language implementation) or `SIGTERM` (`bash`) to the child process group, and send `SIGKILL` if it does not finish in 10 seconds |
| Confirmation screen | Treat as a denial |

- For tool calls of the cancelled turn that do not yet have a result, add `Tool call was cancelled by the user.` as the result. Rationale: Many providers reject a conversation in which a tool call has no corresponding result. Pi and DeepSeek Harness also fill in a synthesized result for calls without results.
- Show on the screen that operations the child process performed before it was stopped are not undone. This carries over the pre-study assessment of Benitoite.
- If ESC is pressed twice in a row, stop the run and return to the input field.
- [Decision] How to proceed after stopping with one ESC depends on where it was stopped. During tool execution, mark all tool calls of that response that have not finished as cancelled and continue the run (the LLM reads that they were cancelled and decides what to do next). While waiting for or receiving the LLM response, there is nothing to continue, so stop the run and return to the input field (the same as pressing ESC twice). On the confirmation screen, treat it as a denial and continue the run. For Ctrl+C during a run, the first press stops the run like pressing ESC twice, and the second exits `benitoiteh`. Rationale: Use the number of presses to separate the case where the user wants to stop only a long command and have the LLM take another approach from the case where the user wants to stop the work itself. Stopping in the middle of a response and resending the same conversation only returns the same response.

HTTP reception is aborted by closing the socket ([Provider layer](../02-providers/02-01-provider-layer.md), "HTTP communication"). When reception cannot be aborted before connecting and the receiving thread is detached, do not mix the result of the cancelled request into later turns. When two detached threads have not finished, do not send a new request and wait for those threads to finish.

### Retry

[Decision] When a request to a provider fails, classify the error.

| Class | Example | Handling |
|---|---|---|
| Retryable | 429, 500–599, provider overload errors, connection failure, disconnection in the middle of a stream, empty response | Retry at most 4 times |
| Unreadable response | The response was fully received but its shape does not match the way `benitoiteh` reads it ([Provider layer](../02-providers/02-01-provider-layer.md), "OpenAI Chat Completions API") | [Decision] Retry once. Rationale: Shape differences often do not go away on retry, and a fully received and billed response would be discarded many times (the 2026-10-18 inspection). Retry once to prepare for a rare breakage that cannot be distinguished from a mid-stream disconnection |
| Context overflow | An error by which the provider indicates that the context length is exceeded | Perform overflow compaction once ([Context management](01-04-context.md), "Compaction") and retry |
| Not retryable | Authentication errors (401 and 403), balance and usage limit errors, request shape errors (400) | Stop the run and show the error. However, for a request shape error on a request that sent images, remove the images and resend once ([Provider layer](../02-providers/02-01-provider-layer.md), "Limits on images sent") |

- The retry interval starts at 1 second and doubles, is capped at 30 seconds, and has ±20% jitter. If the response has `Retry-After`, use that value (capped at 60 seconds).
- If the stream breaks during reception, discard what was received and resend the same request.
- The values are placed between Pi (3 times, from 2 seconds, cap 60 seconds) and DeepSeek Harness (5 times, 0.5–10 seconds). Review them in evaluation.

### Limits

[Decision] Set the following limits. All can be changed in the settings file's `[limits]` and by startup options (`--max-turns`, `--max-check-fix`, `--max-run-tokens`) ([CLI and settings files](../05-interface/05-01-cli.md), "Options").

| Limit | Default | When reached |
|---|---|---|
| Number of turns in a run | 200 | Stop and show that it was reached |
| Check-fix count (restricted mode) | 10 | Stop and report to the user with the remaining diagnostics |
| Amount of tokens in a run | none | Stop and show that it was reached |

- The check-fix count counts, for the same script, the number of times a check (`benitoite_check` and the check after write) returned an error, and resets to 0 when the check passes without errors. A check is treated as returning an error when, for `benitoite_check`, it is a check error (the classification in [Benitoite integration](../04-benitoite/04-01-benitoite-integration.md), "Passing exit status and diagnostics"), and for the check after write, when the written file has an `error` diagnostic or there is an error with a `null` location. When there are only warnings, the check is treated as passing without errors. Usage errors, language implementation failures, timeouts, cancellation, and cases where the check was not performed ([Tools](01-03-tools.md), "Check after write (restricted mode)", `Not checked automatically`) do not change the count. When the limit is reached and the run is stopped, reset the count for that script to 0. Keep the count in the loop's memory and do not restore it from records on resume, so a resumed session counts from 0. The default of 10 follows the pre-study assessment of Benitoite and the limit of the Skill evaluation (a consequence of ADR 0344).
- Pi and DeepSeek Harness do not have a limit on the number of turns. The prototype has one to prevent the usage cost from growing without bound because of LLM errors ([Security model](../03-safety/03-01-security-model.md), "Assets to protect").

### Repeated identical calls

[Decision] When the same tool is called with the same arguments 3 times in a row, append `[note: this is the 3rd identical call. Its result will not change unless something else changes. Try a different approach.]` to the end of the text of the third result. Append it also to the 5th and 8th. When `agent.nested_instructions` is true and the instruction files of directories that the tool touched are attached to the result, add those instructions after the note ([Context management](01-04-context.md), "Instruction files in subdirectories"). Rationale: The LLM sometimes repeats the same failure and wastes turns, and DeepSeek Harness adds a warning at the same count. The reason to warn rather than stop is that some repetitions are correct, such as repeating the same read while waiting for a file to change.

### Completion check

[Decision] The mechanism by which the harness side nudges the LLM to check or test before ending a run (DeepSeek Harness does not have one) is disabled by default. Keep `agent.completion_check`, provided for comparison, at its default `false` (the designer decided on 2026-11-03). Do not add a nudge when the LLM tries to finish right after an edit (the counterpart of Hermes's `agent/verification_stop.py`). Rationale: In the 2026-10-20 comparison, the nudge did not change the success rate and increased turns, token volume, time, and cost (described below). In restricted mode, the check after write ([Tools](01-03-tools.md), "Check after write (restricted mode)") covers part of this role.

[Provisional] Provide `agent.completion_check` (boolean, default `false`) accepted only from the user's settings file. Do not accept it from the project settings file; treat it as an unknown field ([CLI and settings files](../05-interface/05-01-cli.md), "Project settings file"). Rationale: While comparing the effect of the nudge with the cost of extra turns, keep the current behavior as the default. Do not let an untrusted project change the loop's behavior.

[Provisional] When true, in both modes, after the first response for a request that finishes normally without calling a tool (`Completed`), add the following text once to the end of the conversation as environment information added by the harness, and continue the same run. Rationale: Compare under the same conditions without inferring completion intent or sufficiency of checks from the response text.

```text
Before finishing, verify that your work satisfies the user's request. Use the available check, test, or execution tools when appropriate, and fix any problems you find. If verification is already sufficient or cannot be performed within the allowed operations, explain the results or limitations in your final response. Do not repeat checks without a reason.
```

- Place the text in `prompts/completion-check.md` and embed it in the executable. Do not change the system prompt or the tool definitions. Surround the nudge with `<completion_check>` and record it as environment information added by the harness. Do not count it as a new user request or steering.
- Keep the mark that the nudge was added in the run's memory. Even if there are edits or compaction after the nudge, do not nudge again for the same request. Do not reset the mark on steering, and reset it for follow-up requests and for a new request after resuming.
- Do not nudge when stopping by cancellation, denial, communication error, output limit, or turn and token limits. If steering has arrived, add the steering first and continue. Before sending the next turn, run the normal limit check too.
- If the turn count reaches the limit at the point of a response that finishes normally without calling a tool, finish as completed without adding the nudge. Rationale: Do not turn a request that would finish normally with the nudge disabled into a turn-limit failure just to add an extra turn. Do not change the handling of limits applied before the completion decision, such as the token amount.
- Keep the response before the nudge in the records and on the screen too. For the final response of a non-interactive run, use the final response after continuing. Include the turns after the nudge, the tool calls, and the token volume and time in the normal totals.
- Do not run checks automatically or make tool success a completion condition. Executions that the LLM requests go through the existing confirmation and OS sandbox. The nudge does not guarantee a check.

The conditions and tasks to compare are specified in [Evaluation](../07-quality/07-02-evaluation.md), "Completion check in stage M". In the 2026-10-20 comparison, both conditions succeeded 12/12, and with the nudge, turns, token volume, and time increased ([Results and records](../07-quality/07-02-evaluation.md#completion-check-in-stage-m)). Based on this result, the designer decided to close with the default staying `false` (above).

### Events

[Decision] The loop emits the following events. The screen ([Interactive screen](../05-interface/05-02-tui.md)), the non-interactive JSON output ([CLI and settings files](../05-interface/05-01-cli.md), "exec output"), and the session records ([Sessions](01-05-sessions.md)) read the same events.

`session_start`, `steered`, `project_dir_changed`, `turn_start`, `text_delta`, `reasoning_delta`, `tool_call`, `approval_request`, `approval_result`, `tool_result`, `checkpoint`, `hard_links`, `nested_instructions`, `images_removed`, `tool_results_pruned`, `turn_end` (including the amount of tokens used), `compaction`, `retry`, `error`, `session_end`

The details of the event fields are specified in the implementation plan. Rationale: The fields depend on the provider layer and the design of the screen and are likely to change during the prototype. The non-interactive JSON output (`exec --json`) is not versioned or promised to users during the prototype (approved by the designer on 2026-11-16). In addition to the events shown on the screen, the session records also hold the records needed for resuming (such as that tool execution was started) ([Sessions](01-05-sessions.md), "Session records").
