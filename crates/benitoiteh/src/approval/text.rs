//! 方針による拒否と利用者による拒否の英文（設計書 03-03「Approval policy in normal mode」）。

pub const POLICY_WRITE_DENIED: &str = "Tool call was denied by the never approval policy: writing outside the writable roots or to a protected location requires approval.";
pub const POLICY_COMMAND_DENIED: &str =
    "Tool call was denied by the never approval policy: this command requires approval.";
pub const POLICY_ESCALATE_DENIED: &str = "Tool call was denied by the never approval policy: running a command outside the sandbox requires approval.";
pub const USER_WRITE_DENIED: &str = "The user denied this write. No file was changed by this call.";
pub const USER_COMMAND_DENIED: &str = "The user denied this command. It was not run.";
pub const USER_ESCALATE_DENIED: &str =
    "The user denied running this command outside the sandbox. It was not run.";

pub fn with_user_message(denial: &str, message: &str) -> String {
    format!("{denial}\nMessage from the user: {message}")
}

pub const POLICY_WEB_DENIED: &str = "Tool call was denied by the never approval policy: this web domain requires approval. Use a domain in web_fetch.allowed_domains or stop and report.";
pub const USER_WEB_DENIED: &str =
    "The user denied this web fetch. No DNS lookup or HTTP request was made by this call.";

pub const POLICY_EFFECTS_DENIED: &str = "Tool call was denied by the never approval policy: running a Benitoite script requires confirming its effects. Stop and report.";
fn shown_path(path: &std::path::Path, project: &std::path::Path) -> String {
    let relative = path.strip_prefix(project).unwrap_or(path);
    // 入口がプロジェクトの根そのものだと相対のパスが空になる。画面では `.` と示す。
    let shown = if relative.as_os_str().is_empty() {
        std::borrow::Cow::Borrowed(".")
    } else {
        relative.to_string_lossy()
    };
    crate::benitoite::display::one_line(&shown)
}
fn target(
    kind: super::ApprovalKind,
    facts: &super::ApprovalFacts,
    project: &std::path::Path,
) -> String {
    facts
        .targets
        .iter()
        .take(if kind == super::ApprovalKind::TestEffects {
            usize::MAX
        } else {
            1
        })
        .map(|p| shown_path(p, project))
        .collect::<Vec<_>>()
        .join(", ")
}
fn effects(facts: &super::ApprovalFacts) -> String {
    if facts.effects.is_empty() {
        "none".into()
    } else {
        facts.effects.join(", ")
    }
}
pub fn effects_summary(
    kind: super::ApprovalKind,
    facts: &super::ApprovalFacts,
    project: &std::path::Path,
) -> String {
    let prefix = if kind == super::ApprovalKind::TestEffects {
        "Run tests in"
    } else {
        "Run"
    };
    let agents = if facts.agents_write {
        ", and let it write .agents/ (agent skills and settings) this time"
    } else {
        ""
    };
    format!(
        "{prefix} {} with effects: {}{agents}",
        target(kind, facts, project),
        effects(facts)
    )
}
pub fn effects_denied(
    kind: super::ApprovalKind,
    facts: &super::ApprovalFacts,
    project: &std::path::Path,
) -> String {
    let (verb, object) = if kind == super::ApprovalKind::TestEffects {
        ("run tests in", "tests")
    } else {
        ("run", "script")
    };
    format!(
        "The user declined to {verb} {} with effects: {}. Ask the user how to proceed, or change the {object}.",
        target(kind, facts, project),
        effects(facts)
    )
}

pub const AGENTS_WRITE_DENIED: &str = "Writing under .agents/ (agent skills and settings) needs confirmation, and this non-interactive run does not allow it. Rerun exec with --allow-agents-write, or stop and report.";
pub const POLICY_TEST_EFFECTS_DENIED: &str = "Tool call was denied by the never approval policy: running Benitoite tests requires confirming their effects. Stop and report.";
pub fn allow_denied(
    kind: super::ApprovalKind,
    facts: &super::ApprovalFacts,
    project: &std::path::Path,
    allowed: &std::collections::BTreeSet<crate::benitoite::Effect>,
) -> String {
    let names = crate::benitoite::effects::names(allowed, false);
    let permitted = if names.is_empty() {
        "none".into()
    } else {
        names.join(", ")
    };
    let (uses, narrow) = if kind == super::ApprovalKind::TestEffects {
        ("use", "the tests")
    } else {
        ("uses", "main")
    };
    format!(
        "This non-interactive run allows only these effects: {permitted}. {} {uses}: {}. Narrow the uses of {narrow}, or stop and report.",
        target(kind, facts, project),
        effects(facts)
    )
}

pub fn unread_imports_denied(facts: &super::ApprovalFacts, project: &std::path::Path) -> String {
    let paths = facts
        .targets
        .iter()
        .map(|p| shown_path(p, project))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "{paths} import files that benitoiteh does not read; run them interactively to confirm."
    )
}

pub const POLICY_PROJECT_DENIED: &str = "Project creation was denied by policy. In exec, set --project-parent and choose a new directory directly inside it, or stop and report.";
pub const USER_PROJECT_DENIED: &str = "The user denied creating the project. Nothing was created and the current project did not change.";
pub const POLICY_PACKAGE_UPDATE_DENIED: &str = "Tool call was denied by the never approval policy: updating dependency records in package.bnt needs interactive confirmation, and this non-interactive run does not allow it. Stop and report.";
pub const USER_PACKAGE_UPDATE_DENIED: &str =
    "The user denied updating package.bnt. package.bnt is unchanged.";
pub fn create_project_summary(path: &std::path::Path) -> String {
    format!(
        "Create a project at {} and switch this session to it?",
        path.display()
    )
}

/// 更新する依存の別名を並べる。別名は処理系の規則で検証済みの ASCII の識別子だけを使う。
pub fn package_update_summary(facts: &super::ApprovalFacts) -> String {
    let aliases = facts
        .packages
        .iter()
        .map(|package| package.alias.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    if aliases.is_empty() {
        "Update the dependency records in package.bnt?".into()
    } else {
        format!("Update the dependency records in package.bnt for {aliases}?")
    }
}
