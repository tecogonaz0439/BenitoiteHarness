//! 承認表と完全一致の許可を、判定を所有する境界で確かめる（実装プラン P3-04）。

use super::*;
use crate::benitoite::Effect;
use crate::benitoite::bounds::{EffectBound, Scope};
use crate::benitoite::limits::{FieldLimit, LimitKind, LimitMemory, Limits};
use crate::tools::ConfirmKey;

// 作成時の関門: bash は P3-05 なので、公開の判定を表で検査する。
// 方針や --no-sandbox の分岐の取り違えを捕まえる。書く道具の配線はループで別に確かめる。
#[test]
fn policy_table_covers_every_kind_approval_and_sandbox_state() {
    use Decision::{Allow, Ask, Deny};
    let facts = ApprovalFacts {
        command: Some("cargo test".into()),
        domain: Some("mock.invalid".into()),
        ..ApprovalFacts::default()
    };
    // 行は read-only、workspace-write、danger-full-access、--no-sandbox。
    // 各行は WriteScope、Command、Escalate、WebFetch の順。
    for (approval, expected) in [
        (
            Approval::Untrusted,
            [
                [Ask, Ask, Ask, Ask],
                [Ask, Ask, Ask, Ask],
                [Allow, Ask, Ask, Ask],
                [Ask, Ask, Ask, Ask],
            ],
        ),
        (
            Approval::OnRequest,
            [
                [Ask, Allow, Ask, Ask],
                [Ask, Allow, Ask, Ask],
                [Allow, Allow, Allow, Ask],
                [Ask, Allow, Allow, Ask],
            ],
        ),
        (
            Approval::Never,
            [
                [Deny, Allow, Deny, Deny],
                [Deny, Allow, Deny, Deny],
                [Allow, Allow, Allow, Deny],
                [Deny, Allow, Allow, Deny],
            ],
        ),
    ] {
        for ((sandbox, sandboxed), row) in [
            (Sandbox::ReadOnly, true),
            (Sandbox::WorkspaceWrite, true),
            (Sandbox::DangerFullAccess, false),
            (Sandbox::WorkspaceWrite, false),
        ]
        .into_iter()
        .zip(expected)
        {
            let policy = ApprovalPolicy {
                approval,
                sandbox,
                sandboxed,
            };
            for (kind, expected) in [
                ApprovalKind::WriteScope,
                ApprovalKind::Command,
                ApprovalKind::Escalate,
                ApprovalKind::WebFetch,
            ]
            .into_iter()
            .zip(row)
            {
                assert_eq!(
                    decide(&policy, kind, &facts, &BTreeSet::new(), &BTreeSet::new()),
                    expected,
                    "{policy:?} {kind:?}"
                );
            }
            for (domain, expected) in [
                ("mock.invalid", Allow),
                ("sub.mock.invalid", row.get(3).copied().unwrap_or(Deny)),
            ] {
                let domains = BTreeSet::from([domain.to_owned()]);
                assert_eq!(
                    decide(
                        &policy,
                        ApprovalKind::WebFetch,
                        &facts,
                        &BTreeSet::new(),
                        &domains
                    ),
                    expected,
                    "{policy:?} {domains:?}"
                );
            }
        }
    }
}

#[test]
fn only_command_answers_remember_exact_strings_and_escalations_still_require_approval() {
    let policy = ApprovalPolicy {
        approval: Approval::Untrusted,
        sandbox: Sandbox::WorkspaceWrite,
        sandboxed: true,
    };
    let answer = ApprovalAnswer::new(ApprovalOutcome::ApprovedForSession, None);
    for kind in [
        ApprovalKind::Command,
        ApprovalKind::Escalate,
        ApprovalKind::WriteScope,
    ] {
        let request = ApprovalRecord {
            call_id: "call".into(),
            kind,
            facts: ApprovalFacts {
                command: Some("cargo test".into()),
                ..ApprovalFacts::default()
            },
            summary: "command".into(),
            justification: None,
            decision: None,
            user_message: None,
        };
        let mut allowed = BTreeSet::new();
        answer.remember_command(&request, &mut allowed);
        assert_eq!(
            decide(&policy, kind, &request.facts, &allowed, &BTreeSet::new()),
            if kind == ApprovalKind::Command {
                Decision::Allow
            } else {
                Decision::Ask
            }
        );
        let changed = ApprovalFacts {
            command: Some("cargo test ".into()),
            ..ApprovalFacts::default()
        };
        assert_eq!(
            decide(
                &policy,
                ApprovalKind::Command,
                &changed,
                &allowed,
                &BTreeSet::new()
            ),
            Decision::Ask
        );
        assert_eq!(
            decide(
                &policy,
                ApprovalKind::Command,
                &ApprovalFacts::default(),
                &allowed,
                &BTreeSet::new()
            ),
            Decision::Ask
        );
        assert_eq!(
            decide(
                &policy,
                ApprovalKind::Escalate,
                &request.facts,
                &allowed,
                &BTreeSet::new()
            ),
            Decision::Ask
        );
        let no_sandbox = ApprovalPolicy {
            sandboxed: false,
            ..policy
        };
        assert_eq!(
            decide(
                &no_sandbox,
                ApprovalKind::Escalate,
                &request.facts,
                &allowed,
                &BTreeSet::new()
            ),
            if kind == ApprovalKind::Command {
                Decision::Allow
            } else {
                Decision::Ask
            }
        );
        // 新しい Agent の空の集合には、前のセッションの許可がない。
        assert_eq!(
            decide(
                &policy,
                ApprovalKind::Command,
                &request.facts,
                &BTreeSet::new(),
                &BTreeSet::new()
            ),
            Decision::Ask
        );
    }
}

// 関門: 制限モードで誤って確認を許す退行を、通常モードの同じ方針と比較して検出する。
#[test]
fn restricted_mode_denies_every_non_web_approval_even_with_full_access_policy() {
    let policy = ApprovalPolicy {
        approval: Approval::OnRequest,
        sandbox: Sandbox::DangerFullAccess,
        sandboxed: false,
    };
    for kind in [
        ApprovalKind::WriteScope,
        ApprovalKind::Command,
        ApprovalKind::Escalate,
        ApprovalKind::WebFetch,
    ] {
        let decision = decide_in_mode(
            crate::config::Mode::Restricted,
            &policy,
            kind,
            &ApprovalFacts::default(),
            &BTreeSet::new(),
            &BTreeSet::new(),
        );
        assert_eq!(
            decision,
            if kind == ApprovalKind::WebFetch {
                Decision::Ask
            } else {
                Decision::Deny
            }
        );
    }
}

#[test]
fn interactive_replies_belong_to_one_request_and_disconnection_cancels()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut approver, requests) = InteractiveApprover::channel();
    let record = ApprovalRecord {
        call_id: "one".into(),
        kind: ApprovalKind::Command,
        facts: ApprovalFacts::default(),
        justification: None,
        summary: "command".into(),
        decision: None,
        user_message: None,
    };
    std::thread::scope(|scope| -> Result<(), Box<dyn std::error::Error>> {
        let worker = scope.spawn(|| {
            let first = approver.approve(&record);
            let mut second = record.clone();
            second.call_id = "two".into();
            let second = approver.approve(&second);
            let third = approver.approve(&record);
            (first, second, third)
        });
        let first = requests.recv()?;
        first
            .reply
            .send(ApprovalAnswer::new(ApprovalOutcome::Approved, None))?;
        let second = requests.recv()?;
        assert_eq!(second.request.call_id, "two");
        assert!(
            first
                .reply
                .send(ApprovalAnswer::new(ApprovalOutcome::Approved, None))
                .is_err()
        );
        second
            .reply
            .send(ApprovalAnswer::new(ApprovalOutcome::Denied, None))?;
        drop(requests);
        let (first, second, third) = worker.join().map_err(|_| "approver panicked")?;
        assert_eq!(first.outcome, ApprovalOutcome::Approved);
        assert_eq!(second.outcome, ApprovalOutcome::Denied);
        assert_eq!(third.outcome, ApprovalOutcome::Cancelled);
        Ok(())
    })
}

fn record(kind: ApprovalKind, facts: ApprovalFacts) -> ApprovalRecord {
    ApprovalRecord {
        call_id: "call".into(),
        kind,
        facts,
        justification: None,
        summary: "summary".into(),
        decision: None,
        user_message: None,
    }
}

fn limit_limits(memory: u64) -> Limits {
    let mut limits = Limits::default();
    *limits.field_mut(LimitKind::WasmMemory) = FieldLimit::Value {
        value: "4GiB".into(),
        bytes: Some(memory),
        fuel: None,
        source: "entryPackage".into(),
        grown: false,
    };
    limits
}

// 関門: 記憶を名前だけに戻すと、確認した範囲より広い範囲を次の呼び出しで許す。
#[test]
fn remembering_effects_adds_atoms_and_limits_and_keeps_ranges()
-> Result<(), Box<dyn std::error::Error>> {
    let facts = ApprovalFacts {
        targets: vec!["/project/main.bnt".into()],
        effects: vec!["File.Read".into(), "Http.Connect".into()],
        bounds: vec![
            crate::benitoite::bounds::BoundFact {
                name: Effect::FileRead,
                scope: Scope::PathTree {
                    path: "/data".into(),
                },
                added: false,
            },
            crate::benitoite::bounds::BoundFact {
                name: Effect::HttpConnect,
                scope: Scope::All,
                added: false,
            },
        ],
        limits: vec![limit_limits(4_294_967_296)],
        ..ApprovalFacts::default()
    };
    let request = record(ApprovalKind::Effects, facts);
    let answer = ApprovalAnswer::new(ApprovalOutcome::Approved, None);
    let mut confirmed = BTreeMap::new();
    assert!(answer.remember_effects(&request, &mut confirmed).is_none());
    let key = ConfirmKey::from_facts(ApprovalKind::Effects, &request.facts).ok_or("key")?;
    let memory = confirmed.get(&key).ok_or("memory")?;
    assert!(memory.covers(&EffectBound {
        name: Effect::FileRead,
        scope: Scope::PathExact {
            path: "/data/reports/a".into(),
        },
    }));
    assert!(!memory.covers(&EffectBound {
        name: Effect::FileRead,
        scope: Scope::PathTree {
            path: "/etc".into(),
        },
    }));
    assert!(memory.covers(&EffectBound {
        name: Effect::HttpConnect,
        scope: Scope::Endpoint {
            host: crate::benitoite::bounds::Host::Name(crate::benitoite::bounds::HostName {
                kind: crate::benitoite::bounds::HostNameKind::Exact,
                name: "api.example.com".into(),
            },),
            ports: crate::benitoite::bounds::Ports {
                minimum: 443,
                maximum: 443,
            },
        },
    }));
    assert_eq!(
        memory.limits.field(LimitKind::WasmMemory),
        Some(4_294_967_296)
    );
    Ok(())
}

// 関門: `--allow` の名前を記憶しても、範囲や上限まで許したことにしない。
#[test]
fn allow_names_remember_all_targets_without_limits() {
    let names = [Effect::FileRead, Effect::FileWrite].into_iter().collect();
    let memory = ConfirmedEffects::all_names(&names);
    assert!(memory.covers(&EffectBound {
        name: Effect::FileRead,
        scope: Scope::PathTree {
            path: "/data".into(),
        },
    }));
    assert!(memory.covers(&EffectBound {
        name: Effect::FileWrite,
        scope: Scope::All,
    }));
    assert!(!memory.covers(&EffectBound {
        name: Effect::HttpConnect,
        scope: Scope::All,
    }));
    assert_eq!(memory.limits, LimitMemory::default());
}

// 関門: 記憶の上限を超えたときに全対象へ畳むと、利用者が一度も見ていない範囲を許す。
#[test]
fn memory_over_the_atom_limit_is_not_folded_and_the_call_gets_a_one_time_set()
-> Result<(), Box<dyn std::error::Error>> {
    let memory = ConfirmedEffects {
        bounds: (0..crate::benitoite::bounds::MAX_REMEMBERED_ATOMS)
            .map(|index| EffectBound {
                name: Effect::FileRead,
                scope: Scope::PathExact {
                    path: format!("/data/{index}"),
                },
            })
            .collect(),
        limits: LimitMemory::default(),
        ..ConfirmedEffects::default()
    };
    let before = memory.clone();
    let facts = ApprovalFacts {
        targets: vec!["/project/main.bnt".into()],
        effects: vec!["File.Read".into()],
        bounds: vec![crate::benitoite::bounds::BoundFact {
            name: Effect::FileRead,
            scope: Scope::PathExact {
                path: "/new".into(),
            },
            added: false,
        }],
        limits: vec![limit_limits(4_294_967_296)],
        entry_form: crate::benitoite::report::EntryForm::Project,
        ..ApprovalFacts::default()
    };
    let request = record(ApprovalKind::Effects, facts);
    let key = ConfirmKey::from_facts(ApprovalKind::Effects, &request.facts).ok_or("key")?;
    let answer = ApprovalAnswer::new(ApprovalOutcome::Approved, None);
    let mut confirmed = BTreeMap::from([(key, memory)]);
    let one_time = answer
        .remember_effects(&request, &mut confirmed)
        .ok_or("one time")?;
    assert_eq!(
        confirmed.values().next().ok_or("memory")?.bounds.len(),
        before.bounds.len()
    );
    assert_eq!(
        one_time.entry_form,
        Some(crate::benitoite::report::EntryForm::Project)
    );
    assert!(one_time.covers(&EffectBound {
        name: Effect::FileRead,
        scope: Scope::PathExact {
            path: "/new".into(),
        },
    }));
    assert_eq!(
        one_time.limits.field(LimitKind::WasmMemory),
        Some(4_294_967_296)
    );
    Ok(())
}

// 関門: 同じ実のパスでも、単一ファイルとプロジェクトの入口で確認の記憶を共有しない。
#[test]
fn confirmation_keys_separate_entry_forms_for_the_same_path()
-> Result<(), Box<dyn std::error::Error>> {
    let mut facts = ApprovalFacts {
        targets: vec!["/project/main.bnt".into()],
        ..ApprovalFacts::default()
    };
    assert_eq!(
        facts.entry_form,
        crate::benitoite::report::EntryForm::SingleFile
    );
    let single = ConfirmKey::from_facts(ApprovalKind::Effects, &facts).ok_or("single entry key")?;
    facts.entry_form = crate::benitoite::report::EntryForm::Project;
    let project =
        ConfirmKey::from_facts(ApprovalKind::Effects, &facts).ok_or("project entry key")?;
    assert_ne!(single, project);
    // 記録から読むときの既定は単一ファイルである。欄の無い古い記録も同じ鍵になる。
    let legacy: ApprovalFacts = serde_json::from_value(serde_json::json!({
        "url": null,
        "domain": null,
        "command": null,
        "cwd": null,
        "path": null,
        "sandbox_policy": null,
        "targets": ["/project/main.bnt"],
    }))?;
    assert_eq!(
        ConfirmKey::from_facts(ApprovalKind::Effects, &legacy).ok_or("legacy key")?,
        single
    );
    Ok(())
}

// 関門: 単一ファイルの入口の事実は、入口の形の欄を記録にも JSON にも足さない。
#[test]
fn single_file_facts_serialize_without_the_entry_form() -> Result<(), Box<dyn std::error::Error>> {
    let mut facts = ApprovalFacts {
        targets: vec!["/project/main.bnt".into()],
        ..ApprovalFacts::default()
    };
    let value = serde_json::to_value(&facts)?;
    assert!(value.get("entry_form").is_none(), "{value}");
    facts.entry_form = crate::benitoite::report::EntryForm::Project;
    let value = serde_json::to_value(&facts)?;
    assert_eq!(value.get("entry_form"), Some(&serde_json::json!("project")));
    let back: ApprovalFacts = serde_json::from_value(value)?;
    assert_eq!(
        back.entry_form,
        crate::benitoite::report::EntryForm::Project
    );
    Ok(())
}

// 関門: package.bnt の確認は毎回尋ね、Never でだけ拒み、どの記憶にも入れない。
#[test]
fn package_update_asks_except_never_and_is_never_remembered() {
    let facts = ApprovalFacts {
        path: Some("/project/package.bnt".into()),
        packages: vec![PackageUpdateFact {
            alias: "Text".into(),
            package: "Words".into(),
            hash_before: None,
            hash_after: "sha256:".to_owned() + &"a".repeat(64),
            effects_recorded: false,
            effects_unchanged: false,
            effects: vec!["File.Read".into()],
            added_effects: Vec::new(),
            removed_effects: Vec::new(),
            components: Vec::new(),
        }],
        ..ApprovalFacts::default()
    };
    for (approval, expected) in [
        (Approval::OnRequest, Decision::Ask),
        (Approval::Untrusted, Decision::Ask),
        (Approval::Never, Decision::Deny),
    ] {
        let policy = ApprovalPolicy {
            approval,
            sandbox: Sandbox::WorkspaceWrite,
            sandboxed: true,
        };
        assert_eq!(
            decide(
                &policy,
                ApprovalKind::PackageUpdate,
                &facts,
                &BTreeSet::new(),
                &BTreeSet::new()
            ),
            expected
        );
    }
    assert_eq!(
        decide_in_mode(
            crate::config::Mode::Restricted,
            &ApprovalPolicy {
                approval: Approval::OnRequest,
                sandbox: Sandbox::WorkspaceWrite,
                sandboxed: true,
            },
            ApprovalKind::PackageUpdate,
            &facts,
            &BTreeSet::new(),
            &BTreeSet::new(),
        ),
        Decision::Ask
    );
    assert!(ConfirmKey::from_facts(ApprovalKind::PackageUpdate, &facts).is_none());
    let answer = ApprovalAnswer::new(ApprovalOutcome::Approved, None);
    let request = ApprovalRecord {
        call_id: "call".into(),
        kind: ApprovalKind::PackageUpdate,
        facts,
        justification: None,
        summary: "summary".into(),
        decision: None,
        user_message: None,
    };
    let mut confirmed = BTreeMap::new();
    assert!(answer.remember_effects(&request, &mut confirmed).is_none());
    assert!(confirmed.is_empty());
    let mut allowed = BTreeSet::new();
    let mut domains = BTreeSet::new();
    answer.remember_command(&request, &mut allowed);
    answer.remember_domain(&request, &mut domains);
    assert!(allowed.is_empty() && domains.is_empty());
    assert_eq!(
        policy_denial_message(ApprovalKind::PackageUpdate),
        text::POLICY_PACKAGE_UPDATE_DENIED
    );
    assert_eq!(
        user_denial_message(
            ApprovalKind::PackageUpdate,
            &ApprovalFacts::default(),
            std::path::Path::new("/project"),
            None
        ),
        text::USER_PACKAGE_UPDATE_DENIED
    );
}

// 関門: 新しい事実の欄を、空のときは直列化せず、古い記録から読めるようにする。
#[test]
fn package_update_facts_are_omitted_when_empty_and_old_records_load()
-> Result<(), Box<dyn std::error::Error>> {
    let facts = ApprovalFacts::default();
    let value = serde_json::to_value(&facts)?;
    assert!(value.get("packages").is_none());
    let old: ApprovalFacts = serde_json::from_value(serde_json::json!({
        "command": "cargo test",
        "path": "/project/package.bnt"
    }))?;
    assert!(old.packages.is_empty());
    assert_eq!(old.command.as_deref(), Some("cargo test"));
    Ok(())
}

// 関門: 確認の記録の通信の方針を、三つの値で往復し、欄を三つの値に変える前の
// 真偽も読む（設計書 03-03「Confirmation in restricted mode」）。
#[test]
fn restricted_network_facts_round_trip_the_three_values_and_read_old_flags() {
    use crate::sandbox::RestrictedNetwork;
    for (value, expected) in [
        (serde_json::json!("none"), RestrictedNetwork::None),
        (serde_json::json!("relay"), RestrictedNetwork::Relay),
        (serde_json::json!("all_ip"), RestrictedNetwork::AllIp),
        (serde_json::json!(false), RestrictedNetwork::None),
        (serde_json::json!(true), RestrictedNetwork::AllIp),
    ] {
        let parsed = serde_json::from_value::<RestrictedFacts>(serde_json::json!({
            "writable": [],
            "network": value,
            "programs": [],
        }));
        assert!(parsed.is_ok(), "{value}: {:?}", parsed.err());
        let Ok(facts) = parsed else { continue };
        assert_eq!(facts.network, expected, "{value}");
    }
    for (network, expected) in [
        (RestrictedNetwork::None, serde_json::json!("none")),
        (RestrictedNetwork::Relay, serde_json::json!("relay")),
        (RestrictedNetwork::AllIp, serde_json::json!("all_ip")),
    ] {
        let facts = RestrictedFacts {
            writable: Vec::new(),
            network,
            process_run: false,
            http_connect: false,
            relay_loopback_port: None,
            programs: Vec::new(),
        };
        let value = serde_json::to_value(&facts).unwrap_or_default();
        assert_eq!(value.get("network"), Some(&expected));
        assert_eq!(
            serde_json::from_value::<RestrictedFacts>(value).ok(),
            Some(facts)
        );
    }
    // 評価の例外の口は、記録に残り、古い記録では既定のなしで読める。
    let mut with_port = RestrictedFacts {
        writable: Vec::new(),
        network: RestrictedNetwork::Relay,
        process_run: false,
        http_connect: false,
        relay_loopback_port: Some(8080),
        programs: Vec::new(),
    };
    let value = serde_json::to_value(&with_port).unwrap_or_default();
    assert_eq!(
        value.get("relay_loopback_port"),
        Some(&serde_json::json!(8080))
    );
    assert_eq!(
        serde_json::from_value::<RestrictedFacts>(value).ok(),
        Some(with_port.clone())
    );
    with_port.relay_loopback_port = None;
    let value = serde_json::to_value(&with_port).unwrap_or_default();
    assert!(value.get("relay_loopback_port").is_none());
    // 知らない値は、新しい英文を足さずに serde の既定の誤りで断る。
    for value in [
        serde_json::json!("unknown"),
        serde_json::json!(1),
        serde_json::json!(null),
    ] {
        assert!(
            serde_json::from_value::<RestrictedFacts>(serde_json::json!({
                "writable": [],
                "network": value,
                "programs": [],
            }))
            .is_err(),
            "{value}"
        );
    }
}
