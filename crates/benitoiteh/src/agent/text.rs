//! ループの診断と LLM に返す固定の結果（設計書 01-01「Turn flow」「Cancellation」「Repeated identical calls」）。

pub const OUTPUT_LIMIT: &str = "Tool call was not executed: the response hit the output token limit, so its arguments may be truncated. Re-issue the tool call with complete arguments.";
pub const CANCELLED: &str = "Tool call was cancelled by the user.";
pub const COMPLETED: &str = "The run completed.";
pub const RUN_CANCELLED: &str =
    "The run was cancelled. Effects of tools that already ran have not been undone.";
pub const TURN_LIMIT: &str = "The run reached the maximum number of turns.";
pub const TOKEN_LIMIT: &str = "The run reached the maximum number of tokens.";
pub const CONTEXT_OVERFLOW: &str = "The provider reported a context overflow. The conversation could not be reduced enough to continue.";
pub const INVALID_CONFIGURATION: &str =
    "The agent configuration does not match its tool context or provider URL.";
pub const CHANNEL_CLOSED: &str = "The agent event receiver was closed.";
pub const WORKER_FAILED: &str = "An agent worker failed.";
pub const INVALID_ARGUMENTS: &str = "Tool arguments are not valid JSON.";
pub const RANDOM_FAILED: &str = "Could not obtain randomness for retry timing.";

/// 刈り込んだ道具の結果の中ほどに置く印（設計書 01-04「Pruning tool results」）。
pub fn pruned_tool_result(omitted: usize) -> String {
    format!(
        "\n\n[... {omitted} characters were removed from the middle of this earlier tool result to save context. Run the tool again if you need them. ...]\n\n"
    )
}

pub fn refusal(category: &str) -> String {
    format!("The provider refused the response (category: {category}).")
}

pub fn repeated(count: u64) -> String {
    let ordinal = match count {
        3 => "3rd",
        5 => "5th",
        _ => "8th",
    };
    format!(
        "[note: this is the {ordinal} identical call. Its result will not change unless something else changes. Try a different approach.]"
    )
}

pub const COMPACTION_FAILED: &str =
    "Conversation compaction failed. The conversation has not been changed.";
pub const RECENT_RETAINED: &str =
    "The most recent part of the conversation will remain verbatim after the summary.";

pub fn omitted_items(count: usize) -> String {
    format!(
        "The oldest {count} items were omitted from the conversation below to fit the context limit."
    )
}

pub fn omitted_bytes(count: usize) -> String {
    format!("\n[... {count} bytes omitted ...]\n")
}

pub fn additional_instructions(instructions: &str) -> String {
    format!("\n\nAdditional instructions from the user:\n{instructions}")
}

pub const OMITTED_PREVIOUS_SUMMARY: &str =
    "The previous compacted summary was omitted to fit the context limit.";

pub fn summary_scope(items: usize) -> String {
    format!(
        "Summarize any previous compacted summary and the user's request and steering text in the first user message, together with the next {items} conversation items after that message. Exclude environment information."
    )
}

pub const UNKNOWN_CHECKPOINT: &str = "Unknown checkpoint ID.";
pub const CONVERSATION_REWIND_UNAVAILABLE: &str =
    "Conversation rewind is unavailable for this checkpoint.";

/// 戻せない操作の一覧には、書いた中身を繰り返さず、コマンドかパスを短く示す。
pub fn rewind_operation(name: &str, arguments: &serde_json::Value) -> String {
    let key = match name {
        "bash" => "command",
        "web_fetch" => "url",
        _ => "path",
    };
    let detail = arguments
        .get(key)
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default();
    let shortened = detail.chars().take(512).collect::<String>();
    format!("{name}: {shortened}")
}

pub const INVALID_EVENT_PATH: &str = "Invalid hexadecimal path in event.";

pub const SESSION_COMPLETED: &str = "completed";

/// イベントには診断を含め、集計だけが先頭の理由を使う（設計書 01-01「Limits」）。
pub fn check_fix_limit(path: &str, count: u64, max: u64, diagnostics: &str) -> String {
    let times = if count == 1 { "time" } else { "times" };
    format!(
        "The run stopped because checks of {path} failed {count} {times} without passing (limit: {max}; change it with --max-check-fix or limits.max_check_fix).\nRemaining diagnostics:\n{diagnostics}"
    )
}

pub const LEFTOVER_PROCESSES: &str =
    "The run stopped because processes started by the script may still be running.";

pub const EFFECTS_NOT_ALLOWED: &str = "The run stopped because benitoite_run, benitoite_test or benitoite_scratch was refused 3 times in a row: the effects were outside --allow.";

pub const BRANCH_CHANGED: &str = "The branch changed; open /tree again.";

/// 添付の画像を読めなかった（設計書 05-02「Input handling」）。
pub fn attach_failed(path: &std::path::Path, reason: &str) -> String {
    format!(
        "Could not attach {}: {reason}. The request was not sent.",
        path.display()
    )
}

/// メモリ上の添付画像を検証・縮小できなかった（設計書 05-03「Receiving requests and stop reasons」）。
pub fn attach_inline_failed(mime_type: &str, reason: &str) -> String {
    format!("Could not attach inline image ({mime_type}): {reason}. The request was not sent.")
}
