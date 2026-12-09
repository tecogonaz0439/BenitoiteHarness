//! 報告を不完全な集合として使わない契約を守る（設計書 04-01）。

use benitoiteh::benitoite::{
    Effect,
    report::{self, EntryForm, ReportError, ReportKind},
};
use serde_json::{Value, json};

fn valid() -> Value {
    json!({"schemaVersion":1,"kind":"checkReport","status":"ok","complete":true,"executed":false,
        "aggregateEffects":{"basis":"declaredUpperBound","expanded":["State","Console.Write","Assert.Check"]},
        "diagnostics":[{"not":"a diagnostic; ignored when ok"}],
        "targets":[{"main":{"processShellReference":"present"}}],
        "sources":[{"kind":"prelude"},{"kind":"user","displayPath":"main.bnt","contentHash":{"algorithm":"sha256","value":"hash"}}]})
}

// 関門: 純粋な入力境界で条件を一つずつ壊す。エフェクトを空へ読み替える退行は
// サンドボックスが全拒否しただけのテストでは検出できない。
#[test]
fn reports_require_every_authoritative_condition_and_preserve_evidence()
-> Result<(), Box<dyn std::error::Error>> {
    let bytes = serde_json::to_vec_pretty(&valid())?;
    let r = report::parse(&bytes, Some(0), ReportKind::Run).map_err(|e| format!("{e:?}"))?;
    assert_eq!(
        r.effects,
        [Effect::State, Effect::ConsoleWrite, Effect::AssertCheck]
            .into_iter()
            .collect()
    );
    assert!(r.shell_reference);
    assert_eq!(r.sources.len(), 1);
    assert_eq!(
        r.sources
            .first()
            .map(|s| (&*s.display_path, &*s.content_hash.value)),
        Some(("main.bnt", "hash"))
    );
    for (key, value) in [
        ("schemaVersion", json!(2)),
        ("kind", json!("testCheckReport")),
        ("status", json!("unknown")),
        ("complete", json!(false)),
        ("executed", json!(true)),
        ("aggregateEffects", Value::Null),
        (
            "aggregateEffects",
            json!({"basis":"observed","expanded":[]}),
        ),
        (
            "aggregateEffects",
            json!({"basis":"declaredUpperBound","expanded":["IO.All"]}),
        ),
        (
            "aggregateEffects",
            json!({"basis":"declaredUpperBound","expanded":["Fail"]}),
        ),
        (
            "aggregateEffects",
            json!({"basis":"declaredUpperBound","expanded":["File.Write","Future.New"]}),
        ),
    ] {
        let mut object = valid();
        *object.get_mut(key).ok_or("field")? = value;
        assert!(
            report::parse(&serde_json::to_vec(&object)?, Some(0), ReportKind::Run).is_err(),
            "{key}: {object}"
        );
    }
    // 局所の分析範囲は、型とエフェクトの検査が完全かの条件を変えない。
    for (complete, coverage, accepted) in [(true, "some", true), (false, "all", false)] {
        let mut object = valid();
        *object.get_mut("complete").ok_or("complete")? = json!(complete);
        object.as_object_mut().ok_or("report")?.insert(
            "intervalAnalysis".into(),
            json!({"basis":"localIntervals","coverage":coverage}),
        );
        let parsed = report::parse(&serde_json::to_vec(&object)?, Some(0), ReportKind::Run);
        assert_eq!(parsed.is_ok(), accepted, "{object}");
    }
    for status in [None, Some(1), Some(2), Some(130)] {
        assert!(report::parse(&bytes, status, ReportKind::Run).is_err());
    }
    for bytes in [
        b"".as_slice(),
        b"{} {}",
        b"[]",
        b"null",
        b"{\"schemaVersion\":",
    ] {
        assert!(report::parse(bytes, Some(0), ReportKind::Run).is_err());
    }
    let mut usage = valid();
    *usage.get_mut("status").ok_or("status")? = json!("usageError");
    *usage.get_mut("diagnostics").ok_or("diagnostics")? =
        json!([{"message":"first reason.\nsecond line"},{"message":"other"}]);
    assert!(
        matches!(report::parse(&serde_json::to_vec(&usage)?, Some(2), ReportKind::Run), Err(ReportError::Invalid(reason)) if reason == "first reason")
    );
    let mut failed = valid();
    *failed.get_mut("status").ok_or("status")? = json!("checkError");
    *failed.get_mut("diagnostics").ok_or("diagnostics")? = json!([{"kind":"check","severity":"error","code":"E0101","message":"missing","primary":null,"secondary":[],"notes":[],"helps":[]}]);
    assert!(
        matches!(report::parse(&serde_json::to_vec(&failed)?, Some(2), ReportKind::Run), Err(ReportError::Check(d)) if d.len() == 1)
    );
    let mut tests = valid();
    *tests.get_mut("kind").ok_or("kind")? = json!("testCheckReport");
    *tests.get_mut("targets").ok_or("targets")? =
        json!([{"processShellReference":"absent"},{"processShellReference":"present"}]);
    let r = report::parse(&serde_json::to_vec(&tests)?, Some(0), ReportKind::Test)
        .map_err(|e| format!("{e:?}"))?;
    assert!(r.shell_reference);
    // 状態ごとに使わない欄は、型を付けて読んだ後も受け入れ条件に加えない。
    let mut loose = valid();
    *loose.get_mut("diagnostics").ok_or("diagnostics")? = json!([0, false, {"unused":[1,2,3]}]);
    loose
        .get_mut("targets")
        .and_then(Value::as_array_mut)
        .ok_or("targets")?
        .extend([
            Value::Null,
            json!(42),
            json!({"main":[0]}),
            json!({"main":{"processShellReference":false}}),
        ]);
    loose
        .get_mut("sources")
        .and_then(Value::as_array_mut)
        .ok_or("sources")?
        .extend([
            Value::Null,
            json!(42),
            json!({"kind":"prelude","displayPath":false,"contentHash":{"algorithm":[]}}),
        ]);
    let r = report::parse(&serde_json::to_vec(&loose)?, Some(0), ReportKind::Run)
        .map_err(|e| format!("{e:?}"))?;
    assert!(r.shell_reference);
    assert_eq!(r.sources.len(), 1);
    for key in [
        "complete",
        "executed",
        "aggregateEffects",
        "targets",
        "sources",
    ] {
        *failed.get_mut(key).ok_or("field")? = json!([0, 1, 2]);
        *usage.get_mut(key).ok_or("field")? = json!([0, 1, 2]);
    }
    assert!(
        matches!(report::parse(&serde_json::to_vec(&failed)?,Some(2),ReportKind::Run),Err(ReportError::Check(d)) if d.len()==1)
    );
    assert!(
        matches!(report::parse(&serde_json::to_vec(&usage)?,Some(2),ReportKind::Run),Err(ReportError::Invalid(reason)) if reason=="first reason")
    );
    // 最上位の欄の並びと、最後の値を採る既存の扱いも変えない。
    let duplicate = valid().to_string().replacen(
        "{",
        "{\"schemaVersion\":0,\"kind\":null,\"status\":false,",
        1,
    );
    assert!(report::parse(duplicate.as_bytes(), Some(0), ReportKind::Run).is_ok());
    Ok(())
}

fn report_with_bounds(bounds: Value, expanded: Value) -> Value {
    json!({"schemaVersion":1,"kind":"checkReport","status":"ok","complete":true,"executed":false,
        "aggregateEffects":{"basis":"declaredUpperBound","expanded":expanded,"bounds":bounds},
        "targets":[{"main":{"processShellReference":"absent"}}],
        "sources":[]})
}

// 関門: 範囲を読めない原子を狭い範囲として受け入れると、確認していない対象を実行する。
#[test]
fn bounds_keep_the_four_shapes_and_fall_back_to_all_targets()
-> Result<(), Box<dyn std::error::Error>> {
    use benitoiteh::benitoite::bounds::Scope;
    let bounds = json!([
        {"name":"File.Read","scope":{"kind":"pathTree","path":"/data"}},
        {"name":"File.Write","scope":{"kind":"pathExact","path":"/etc/hosts"}},
        {"name":"Http.Connect","scope":{"kind":"endpoint","host":{"kind":"exact","name":"api.example.com"},"ports":{"minimum":443,"maximum":445}}},
        {"name":"Console.Write","scope":{"kind":"all"}},
        {"name":"Assert.Check","scope":{"kind":"all"}}
    ]);
    let expanded = json!([
        "File.Read",
        "File.Write",
        "Http.Connect",
        "Console.Write",
        "Assert.Check"
    ]);
    let parsed = report::parse(
        &serde_json::to_vec(&report_with_bounds(bounds, expanded))?,
        Some(0),
        ReportKind::Run,
    )
    .map_err(|e| format!("{e:?}"))?;
    assert!(!parsed.bounds.contains_key(&Effect::AssertCheck));
    assert_eq!(
        parsed.bounds.get(&Effect::FileRead),
        Some(&vec![Scope::PathTree {
            path: "/data".into()
        }])
    );
    assert_eq!(
        parsed.bounds.get(&Effect::HttpConnect),
        Some(&vec![Scope::Endpoint {
            host: benitoiteh::benitoite::bounds::Host::Name(
                benitoiteh::benitoite::bounds::HostName {
                    kind: benitoiteh::benitoite::bounds::HostNameKind::Exact,
                    name: "api.example.com".into(),
                }
            ),
            ports: benitoiteh::benitoite::bounds::Ports {
                minimum: 443,
                maximum: 445,
            },
        }])
    );
    // 範囲の欄が無い・配列でないときは、名前ごとに全対象とする。
    for report in [
        json!({"schemaVersion":1,"kind":"checkReport","status":"ok","complete":true,"executed":false,
            "aggregateEffects":{"basis":"declaredUpperBound","expanded":["File.Read"]},
            "targets":[{"main":{"processShellReference":"absent"}}],"sources":[]}),
        json!({"schemaVersion":1,"kind":"checkReport","status":"ok","complete":true,"executed":false,
            "aggregateEffects":{"basis":"declaredUpperBound","expanded":["File.Read"],"bounds":"x"},
            "targets":[{"main":{"processShellReference":"absent"}}],"sources":[]}),
    ] {
        let parsed = report::parse(&serde_json::to_vec(&report)?, Some(0), ReportKind::Run)
            .map_err(|e| format!("{e:?}"))?;
        assert_eq!(
            parsed.bounds.get(&Effect::FileRead),
            Some(&vec![Scope::All])
        );
    }
    // 読めない原子と名前と種類の食い違いは、その原子だけ全対象へ倒す。
    for (name, scope) in [
        ("File.Read", json!({"kind":"unknown"})),
        (
            "File.Read",
            json!({"kind":"pathTree","path":"/data/../etc"}),
        ),
        ("File.Read", json!({"kind":"pathExact","path":"/data/./x"})),
        ("File.Read", json!({"kind":"pathExact","path":"/data//x"})),
        ("File.Read", json!({"kind":"pathExact","path":"/data/"})),
        ("File.Read", json!({"kind":"pathExact","path":"data"})),
        (
            "File.Read",
            json!({"kind":"endpoint","host":{"kind":"exact","name":"a.example"},"ports":{"minimum":1,"maximum":65535}}),
        ),
        ("File.Write", json!({"kind":"pathTree","path":5})),
        ("Http.Connect", json!({"kind":"pathTree","path":"/x"})),
        ("Console.Write", json!({"kind":"pathTree","path":"/x"})),
        (
            "Http.Connect",
            json!({"kind":"endpoint","host":{"kind":"exact","name":"a.example"},"ports":{"minimum":9,"maximum":1}}),
        ),
        (
            "Http.Connect",
            json!({"kind":"endpoint","host":{"kind":"exact","name":"a.example"},"ports":{"minimum":1,"maximum":65536}}),
        ),
        (
            "Http.Connect",
            json!({"kind":"endpoint","host":{"kind":"exact","name":"a.example"},"ports":{"minimum":"1","maximum":2}}),
        ),
    ] {
        let parsed = report::parse(
            &serde_json::to_vec(&report_with_bounds(
                json!([{"name":name,"scope":scope}]),
                json!([name]),
            ))?,
            Some(0),
            ReportKind::Run,
        )
        .map_err(|e| format!("{e:?}"))?;
        let expected = Scope::All;
        assert_eq!(
            parsed.bounds.get(&Effect::from_name(name).ok_or("name")?),
            Some(&vec![expected]),
            "{name} {scope}"
        );
    }
    // expanded に無い名前・知らない名前は、報告ごと拒む。
    for (name, expanded) in [
        ("File.Read", json!(["File.Write"])),
        ("Future.New", json!(["Future.New"])),
    ] {
        let report = report_with_bounds(json!([{"name":name,"scope":{"kind":"all"}}]), expanded);
        assert!(
            report::parse(&serde_json::to_vec(&report)?, Some(0), ReportKind::Run).is_err(),
            "{name}"
        );
    }
    Ok(())
}

#[test]
fn too_many_bounds_collapse_every_name_to_all_targets() -> Result<(), Box<dyn std::error::Error>> {
    use benitoiteh::benitoite::bounds::Scope;
    let atoms = (0..1_001)
        .map(|index| json!({"name":"File.Read","scope":{"kind":"pathExact","path":format!("/data/{index}")}}))
        .collect::<Vec<_>>();
    let parsed = report::parse(
        &serde_json::to_vec(&report_with_bounds(
            Value::Array(atoms),
            json!(["File.Read"]),
        ))?,
        Some(0),
        ReportKind::Run,
    )
    .map_err(|e| format!("{e:?}"))?;
    assert_eq!(
        parsed.bounds.get(&Effect::FileRead),
        Some(&vec![Scope::All])
    );
    Ok(())
}

fn report_with_limits(top: Value, target: Value) -> Value {
    json!({"schemaVersion":1,"kind":"checkReport","status":"ok","complete":true,"executed":false,
        "aggregateEffects":{"basis":"declaredUpperBound","expanded":["State"],"bounds":[{"name":"State","scope":{"kind":"all"}}]},
        "limits":top,
        "targets":[{"main":{"processShellReference":"absent"},"limits":target}],
        "sources":[]})
}

// 関門: 最上位と対象の食い違いや u64 を超える値を読めた値として比べると、上限を偽れる。
#[test]
fn limits_are_read_from_the_top_and_target_and_inconsistent_values_are_rejected()
-> Result<(), Box<dyn std::error::Error>> {
    use benitoiteh::benitoite::limits::{FieldLimit, LimitKind};
    let limits = json!({
        "maxCallStack":{"value":"1GiB","bytes":1073741824,"source":"default"},
        "wasmMemory":{"value":"4GiB","bytes":4294967296u64,"source":"entryPackage"},
        "wasmFuel":{"value":12000000000u64,"source":"entryPackage"},
        "wasmTransfer":{"value":"256MiB","bytes":268435456,"source":"default"}
    });
    let parsed = report::parse(
        &serde_json::to_vec(&report_with_limits(limits.clone(), limits.clone()))?,
        Some(0),
        ReportKind::Run,
    )
    .map_err(|e| format!("{e:?}"))?;
    assert!(parsed.limits.present);
    let target = parsed.limits.targets.first().ok_or("target")?;
    assert_eq!(
        target.field(LimitKind::WasmMemory).measure(),
        Some(4_294_967_296)
    );
    assert_eq!(
        target.field(LimitKind::WasmFuel).measure(),
        Some(12_000_000_000)
    );
    assert!(matches!(
        target.field(LimitKind::WasmMemory),
        FieldLimit::Value { source, .. } if source == "entryPackage"
    ));
    assert!(!parsed.limits.has_unknown());
    let mut memory = benitoiteh::benitoite::limits::LimitMemory::default();
    for target in &parsed.limits.targets {
        memory.absorb(target);
    }
    assert!(!parsed.limits.grew_from(&memory));

    // 最上位と対象が違えば報告を無効にする。
    let mut different = limits.clone();
    *different.get_mut("wasmMemory").ok_or("memory")? =
        json!({"value":"8GiB","bytes":8589934592u64,"source":"entryPackage"});
    assert!(
        report::parse(
            &serde_json::to_vec(&report_with_limits(limits.clone(), different))?,
            Some(0),
            ReportKind::Run
        )
        .is_err()
    );

    // 欄が無い報告は、古い処理系として何も示さず、無効にもしない。
    let mut absent = report_with_limits(limits.clone(), limits.clone());
    absent.as_object_mut().ok_or("object")?.remove("limits");
    absent
        .get_mut("targets")
        .and_then(Value::as_array_mut)
        .and_then(|targets| targets.first_mut())
        .and_then(Value::as_object_mut)
        .ok_or("target")?
        .remove("limits");
    let parsed = report::parse(&serde_json::to_vec(&absent)?, Some(0), ReportKind::Run)
        .map_err(|e| format!("{e:?}"))?;
    assert!(!parsed.limits.present);
    assert!(parsed.limits.facts().is_empty());
    assert!(!parsed.limits.has_unknown());

    // null は「報告しなかった」として不明のまま残し、報告は無効にしない。
    let parsed = report::parse(
        &serde_json::to_vec(&report_with_limits(Value::Null, Value::Null))?,
        Some(0),
        ReportKind::Run,
    )
    .map_err(|e| format!("{e:?}"))?;
    assert!(parsed.limits.present);
    assert!(parsed.limits.has_unknown());
    assert!(
        parsed
            .limits
            .targets
            .first()
            .is_some_and(|limits| limits.unreported)
    );

    // u64 を超える値・bytes の無い値・型の違う値は、その欄だけ不明にする。
    for wasm_memory in [
        json!({"value":"8GiB","bytes":18446744073709551616.0,"source":"entryPackage"}),
        json!({"value":"8GiB","source":"entryPackage"}),
        json!({"value":8,"bytes":8589934592u64,"source":"entryPackage"}),
    ] {
        let limits = json!({
            "maxCallStack":{"value":"1GiB","bytes":1073741824,"source":"default"},
            "wasmMemory":wasm_memory,
            "wasmFuel":{"value":1,"source":"default"},
            "wasmTransfer":{"value":"1MiB","bytes":1048576,"source":"default"}
        });
        let parsed = report::parse(
            &serde_json::to_vec(&report_with_limits(limits.clone(), limits.clone()))?,
            Some(0),
            ReportKind::Run,
        )
        .map_err(|e| format!("{e:?}"))?;
        let target = parsed.limits.targets.first().ok_or("target")?;
        assert!(target.field(LimitKind::WasmMemory).is_unknown(), "{limits}");
    }
    Ok(())
}

// 関門: テストの対象ごとの上限を最上位だけから読むと、package.bnt の値を示しそこなう。
#[test]
fn test_reports_read_limits_from_each_target() -> Result<(), Box<dyn std::error::Error>> {
    use benitoiteh::benitoite::limits::LimitKind;
    let report = json!({"schemaVersion":1,"kind":"testCheckReport","status":"ok","complete":true,"executed":false,
        "aggregateEffects":{"basis":"declaredUpperBound","expanded":["State"],"bounds":[{"name":"State","scope":{"kind":"all"}}]},
        "targets":[
            {"processShellReference":"absent","limits":{"wasmMemory":{"value":"4GiB","bytes":4294967296u64,"source":"entryPackage"},"maxCallStack":{"value":"1GiB","bytes":1073741824,"source":"default"},"wasmFuel":{"value":1,"source":"default"},"wasmTransfer":{"value":"1MiB","bytes":1048576,"source":"default"}}},
            {"processShellReference":"absent","limits":{"wasmMemory":{"value":"8GiB","bytes":8589934592u64,"source":"entryPackage"},"maxCallStack":{"value":"1GiB","bytes":1073741824,"source":"default"},"wasmFuel":{"value":1,"source":"default"},"wasmTransfer":{"value":"1MiB","bytes":1048576,"source":"default"}}}
        ],
        "sources":[]});
    let parsed = report::parse(&serde_json::to_vec(&report)?, Some(0), ReportKind::Test)
        .map_err(|e| format!("{e:?}"))?;
    assert_eq!(parsed.limits.targets.len(), 2);
    assert_eq!(
        parsed
            .limits
            .targets
            .first()
            .and_then(|limits| limits.field(LimitKind::WasmMemory).measure()),
        Some(4_294_967_296)
    );
    let mut memory = benitoiteh::benitoite::limits::LimitMemory::default();
    memory.absorb(parsed.limits.targets.first().ok_or("first")?);
    assert!(parsed.limits.grew_from(&memory));
    Ok(())
}

// 関門: 処理系の入口の形がハーネスの渡した形と違う報告を、同じ確認として使わない。
#[test]
fn entry_form_must_match_the_form_the_harness_passed() -> Result<(), Box<dyn std::error::Error>> {
    for (name, expected) in [
        ("singleFile", EntryForm::SingleFile),
        ("project", EntryForm::Project),
    ] {
        let mut report = valid();
        report
            .get_mut("targets")
            .and_then(Value::as_array_mut)
            .and_then(|targets| targets.first_mut())
            .and_then(Value::as_object_mut)
            .ok_or("target")?
            .insert("entryForm".into(), json!(name));
        let bytes = serde_json::to_vec(&report)?;
        assert!(
            report::parse_with_entry_form(&bytes, Some(0), ReportKind::Run, expected).is_ok(),
            "{name}"
        );
        let other = if expected == EntryForm::SingleFile {
            EntryForm::Project
        } else {
            EntryForm::SingleFile
        };
        assert!(
            report::parse_with_entry_form(&bytes, Some(0), ReportKind::Run, other).is_err(),
            "{name}"
        );
    }
    // 欄の無い報告（古い処理系）は、ハーネスが渡した形を使う。
    for expected in [EntryForm::SingleFile, EntryForm::Project] {
        let bytes = serde_json::to_vec(&valid())?;
        assert!(report::parse_with_entry_form(&bytes, Some(0), ReportKind::Run, expected).is_ok());
    }
    // 照合するときは、知らない綴りと、文字列でない値を報告の無効にする。
    for value in [
        json!("directory"),
        json!(7),
        json!({"form": "project"}),
        json!(["project"]),
    ] {
        let mut report = valid();
        report
            .get_mut("targets")
            .and_then(Value::as_array_mut)
            .and_then(|targets| targets.first_mut())
            .and_then(Value::as_object_mut)
            .ok_or("target")?
            .insert("entryForm".into(), value.clone());
        let bytes = serde_json::to_vec(&report)?;
        assert!(
            report::parse_with_entry_form(&bytes, Some(0), ReportKind::Run, EntryForm::SingleFile)
                .is_err(),
            "{value}"
        );
        // 照合しない `parse` は入口の形の欄を読まない。
        assert!(
            report::parse(&bytes, Some(0), ReportKind::Run).is_ok(),
            "{value}"
        );
    }
    // `null` は欄が無いときと同じに扱い、照合するときも渡した形を使う。
    let mut report = valid();
    report
        .get_mut("targets")
        .and_then(Value::as_array_mut)
        .and_then(|targets| targets.first_mut())
        .and_then(Value::as_object_mut)
        .ok_or("target")?
        .insert("entryForm".into(), Value::Null);
    let bytes = serde_json::to_vec(&report)?;
    assert!(
        report::parse_with_entry_form(&bytes, Some(0), ReportKind::Run, EntryForm::Project).is_ok()
    );
    // テストの報告は Target ごとに入口の形を持つ。照合しないので、知らない綴りと
    // 文字列でない値があっても読める。
    let mut tests = valid();
    *tests.get_mut("kind").ok_or("kind")? = json!("testCheckReport");
    *tests.get_mut("targets").ok_or("targets")? = json!([
        {"processShellReference":"absent", "entryForm":"directory"},
        {"processShellReference":"absent", "entryForm":7},
        {"processShellReference":"absent", "entryForm":{"form":"project"}}
    ]);
    assert!(report::parse(&serde_json::to_vec(&tests)?, Some(0), ReportKind::Test).is_ok());
    Ok(())
}

// 関門: 出どころ（source）の欠け・型違い・知らない綴りを、既定の値として確認を省かない。
#[test]
fn limit_sources_without_a_known_spelling_are_conservative()
-> Result<(), Box<dyn std::error::Error>> {
    let limits_for = |memory: Value| -> Result<Value, Box<dyn std::error::Error>> {
        let mut report = valid();
        let limits = json!({"wasmMemory": memory});
        report
            .as_object_mut()
            .ok_or("report")?
            .insert("limits".into(), limits.clone());
        *report
            .get_mut("targets")
            .and_then(Value::as_array_mut)
            .and_then(|targets| targets.first_mut())
            .and_then(Value::as_object_mut)
            .ok_or("target")?
            .entry("limits")
            .or_insert(Value::Null) = limits;
        Ok(report)
    };
    for memory in [
        json!({"value":"64MiB","bytes":67108864u64}),
        json!({"value":"64MiB","bytes":67108864u64,"source":null}),
        json!({"value":"64MiB","bytes":67108864u64,"source":7}),
        json!({"value":"64MiB","bytes":67108864u64,"source":""}),
        json!({"value":"64MiB","bytes":67108864u64,"source":"Default"}),
        json!({"value":"64MiB","bytes":67108864u64,"source":"workspacePackage"}),
    ] {
        let report = limits_for(memory.clone())?;
        let parsed = report::parse(&serde_json::to_vec(&report)?, Some(0), ReportKind::Run)
            .map_err(|error| format!("{error:?}"))?;
        let field = parsed
            .limits
            .overall
            .as_ref()
            .ok_or("limits")?
            .field(benitoiteh::benitoite::limits::LimitKind::WasmMemory);
        if memory.get("source").and_then(Value::as_str).is_some() {
            assert!(field.is_shown(), "{memory}");
            assert!(parsed.limits.has_non_default(), "{memory}");
        } else {
            assert!(field.is_unknown(), "{memory}");
            assert!(parsed.limits.has_unknown(), "{memory}");
        }
        let memory = benitoiteh::benitoite::limits::LimitMemory::default();
        assert!(parsed.limits.grew_from(&memory), "{memory:?}");
    }
    Ok(())
}
