//! 上限の読み方と比べ方を、欄ごとの状態の組み合わせで確かめる（設計書 04-01）。

use super::*;

fn value(kind: LimitKind, measure: u64, source: &str) -> FieldLimit {
    if kind == LimitKind::WasmFuel {
        FieldLimit::Value {
            value: measure.to_string(),
            bytes: None,
            fuel: Some(measure),
            source: source.into(),
            grown: false,
        }
    } else {
        FieldLimit::Value {
            value: measure.to_string(),
            bytes: Some(measure),
            fuel: None,
            source: source.into(),
            grown: false,
        }
    }
}

fn limits(kind: LimitKind, field: FieldLimit) -> Limits {
    let mut limits = Limits::default();
    *limits.field_mut(kind) = field;
    limits
}

// 関門: 不明を「上がっていない」と扱うと、上限を読めない報告で実行してしまう。
#[test]
fn comparison_table_treats_missing_unknown_and_values_conservatively() {
    for kind in LimitKind::ALL {
        let missing = limits(kind, FieldLimit::Missing);
        let unknown = limits(kind, FieldLimit::Unknown { grown: false });
        let none = LimitMemory::default();
        let ten = {
            let mut memory = LimitMemory::default();
            memory.absorb(&limits(kind, value(kind, 10, "entryPackage")));
            memory
        };
        assert!(!none.grew_from(&missing), "{kind:?}");
        assert!(ten.grew_from(&missing), "{kind:?}");
        assert!(none.grew_from(&unknown), "{kind:?}");
        assert!(ten.grew_from(&unknown), "{kind:?}");
        // 記憶に値が無いときは既定を基準にする。既定の値は上がったとしない。
        assert!(!none.grew_from(&limits(kind, value(kind, 64, "default"))));
        assert!(none.grew_from(&limits(kind, value(kind, 64, "entryPackage"))));
        assert!(none.grew_from(&limits(kind, value(kind, 64, "commandLine"))));
        for (current, source, remembered, expected) in [
            (5, "entryPackage", None, true),
            (5, "entryPackage", Some(10), false),
            (10, "entryPackage", Some(10), false),
            (11, "entryPackage", Some(10), true),
            // 記憶があるときは、既定の値でも記憶より大きければ上がったとする。
            (64, "default", Some(32), true),
            (64, "default", Some(64), false),
            (32, "default", Some(64), false),
        ] {
            let mut memory = LimitMemory::default();
            if let Some(remembered) = remembered {
                *memory.field_mut(kind) = Some(remembered);
            }
            assert_eq!(
                memory.grew_from(&limits(kind, value(kind, current, source))),
                expected,
                "{kind:?} {current} {source} {remembered:?}"
            );
        }
        // 欄そのものが無いときの上がりも、画面に理由を出せる形にする。
        let mut missing_grown = FieldLimit::Missing;
        missing_grown.mark_grown();
        assert_eq!(
            missing_grown.describe(kind),
            format!(
                "+ {}: the report has no limit field (default {})",
                kind.label(),
                kind.default_value()
            )
        );
        assert!(missing_grown.is_shown());
        // 既定の値のままで記憶より上がった欄は、画面に `+` を付けて示す。
        let mut default_grown = value(kind, 64, "default");
        default_grown.mark_grown();
        assert!(default_grown.is_shown());
        assert_eq!(
            default_grown.describe(kind),
            format!("+ {} 64 (default)", kind.label())
        );
    }
}

// 関門: 四つの欄を取り違えると、wasmFuel の数と大きさのバイト数を混ぜて比べる。
#[test]
fn each_field_uses_bytes_or_fuel_and_keeps_the_spelling() {
    let mut limits = Limits::default();
    for (kind, measure) in [
        (LimitKind::MaxCallStack, 1_073_741_824),
        (LimitKind::WasmMemory, 4_294_967_296),
        (LimitKind::WasmFuel, 12_000_000_000),
        (LimitKind::WasmTransfer, 268_435_456),
    ] {
        *limits.field_mut(kind) = value(kind, measure, "entryPackage");
    }
    let memory = limits.values();
    for (kind, measure) in [
        (LimitKind::MaxCallStack, 1_073_741_824),
        (LimitKind::WasmMemory, 4_294_967_296),
        (LimitKind::WasmFuel, 12_000_000_000),
        (LimitKind::WasmTransfer, 268_435_456),
    ] {
        assert_eq!(memory.field(kind), Some(measure), "{kind:?}");
    }
    assert_eq!(
        limits
            .field(LimitKind::WasmMemory)
            .describe(LimitKind::WasmMemory),
        "wasm-memory 4294967296 (package.bnt; default 64MiB)"
    );
    assert_eq!(
        limits
            .field(LimitKind::WasmFuel)
            .describe(LimitKind::WasmFuel),
        "wasm-fuel 12000000000 (package.bnt; default 10000000000)"
    );
}

// 関門: 不明の値を記憶に入れると、次の報告で上がっていても比べられない。
#[test]
fn memory_keeps_only_readable_values_and_the_maximum() {
    let mut memory = LimitMemory::default();
    memory.absorb(&limits(
        LimitKind::WasmMemory,
        FieldLimit::Unknown { grown: false },
    ));
    assert_eq!(memory.field(LimitKind::WasmMemory), None);
    memory.absorb(&limits(
        LimitKind::WasmMemory,
        value(LimitKind::WasmMemory, 10, "entryPackage"),
    ));
    memory.absorb(&limits(
        LimitKind::WasmMemory,
        value(LimitKind::WasmMemory, 5, "entryPackage"),
    ));
    assert_eq!(memory.field(LimitKind::WasmMemory), Some(10));
}

#[test]
fn unknown_and_unreported_are_the_reasons_to_refuse() {
    assert!(!Limits::default().has_unknown());
    let unknown = limits(
        LimitKind::WasmTransfer,
        FieldLimit::Unknown { grown: false },
    );
    assert!(unknown.has_unknown());
    let unreported = Limits {
        unreported: true,
        ..Limits::default()
    };
    assert!(unreported.has_unknown());
}

#[test]
fn report_limits_compare_every_target_and_absent_fields_count_as_grown() {
    let mut memory = LimitMemory::default();
    memory.absorb(&limits(
        LimitKind::MaxCallStack,
        value(LimitKind::MaxCallStack, 10, "commandLine"),
    ));
    let absent = ReportLimits::default();
    assert!(absent.grew_from(&memory));
    assert!(!absent.grew_from(&LimitMemory::default()));

    let mut present = ReportLimits {
        present: true,
        ..ReportLimits::default()
    };
    present.targets.push(limits(
        LimitKind::MaxCallStack,
        value(LimitKind::MaxCallStack, 10, "default"),
    ));
    assert!(!present.grew_from(&memory));
    present.targets.push(limits(
        LimitKind::MaxCallStack,
        value(LimitKind::MaxCallStack, 11, "default"),
    ));
    assert!(present.grew_from(&memory));
}

// 関門: テストの同じ組を対象ごとに並べると、80×24 に収まらず許す答えを受け付けない。
#[test]
fn test_facts_show_one_line_per_tuple_with_target_counts() {
    let mut first = Limits::default();
    *first.field_mut(LimitKind::WasmMemory) = value(LimitKind::WasmMemory, 4, "entryPackage");
    *first.field_mut(LimitKind::MaxCallStack) = value(LimitKind::MaxCallStack, 1, "default");
    let mut second = first.clone();
    second.field_mut(LimitKind::WasmMemory).mark_grown();
    let lines = fact_lines(&[first, second], true);
    assert_eq!(
        lines,
        ["+ wasm-memory 4 (package.bnt; default 64MiB) (2 of 2 targets)",]
    );
    assert!(!lines.iter().any(|line| line.contains("max-call-stack")));
}

#[test]
fn tool_result_line_omits_defaults_and_adds_resolved_target_paths_for_tests()
-> Result<(), Box<dyn std::error::Error>> {
    let mut limits = Limits::default();
    *limits.field_mut(LimitKind::WasmMemory) = value(LimitKind::WasmMemory, 4, "entryPackage");
    *limits.field_mut(LimitKind::WasmFuel) = value(LimitKind::WasmFuel, 12, "entryPackage");
    let report = ReportLimits {
        overall: None,
        targets: vec![limits.clone(), limits.clone()],
        present: true,
    };
    let line =
        tool_result_line(&report, &[std::path::PathBuf::from("tests")], true).ok_or("line")?;
    assert_eq!(
        line,
        "Limits: wasm-memory 4 (package.bnt; default 64MiB) (2 of 2 targets), wasm-fuel 12 (package.bnt; default 10000000000) (2 of 2 targets); targets: tests"
    );
    let single = ReportLimits {
        targets: vec![limits],
        present: true,
        ..ReportLimits::default()
    };
    assert_eq!(
        tool_result_line(&single, &[], false).ok_or("line")?,
        "Limits: wasm-memory 4 (package.bnt; default 64MiB), wasm-fuel 12 (package.bnt; default 10000000000)"
    );
    assert!(tool_result_line(&ReportLimits::default(), &[], false).is_none());
    Ok(())
}

#[test]
fn unreadable_limits_are_shown_and_refuse_execution_after_confirmation()
-> Result<(), Box<dyn std::error::Error>> {
    let mut limits = Limits {
        unreported: true,
        ..Limits::default()
    };
    for kind in LimitKind::ALL {
        *limits.field_mut(kind) = FieldLimit::Unknown { grown: false };
    }
    let report = ReportLimits {
        targets: vec![limits.clone()],
        present: true,
        ..ReportLimits::default()
    };
    assert_eq!(
        tool_result_line(&report, &[], false).ok_or("line")?,
        "Limits: the processor did not report execution limits"
    );
    assert_eq!(
        fact_lines(&[limits], false),
        ["The processor did not report execution limits."]
    );
    assert!(report.has_unknown());
    Ok(())
}

// 関門: 一時スクリプトの確認なしの経路が、既定と違う上限や不明の上限を見落とす。
#[test]
fn only_defaults_are_allowed_on_the_automatic_scratch_path() {
    let mut default = Limits::default();
    *default.field_mut(LimitKind::WasmMemory) = value(LimitKind::WasmMemory, 64, "default");
    let report = ReportLimits {
        targets: vec![default.clone()],
        present: true,
        ..ReportLimits::default()
    };
    assert!(!report.has_non_default());
    assert!(!report.has_unknown());

    let mut package = default.clone();
    *package.field_mut(LimitKind::WasmMemory) = value(LimitKind::WasmMemory, 4, "entryPackage");
    let report = ReportLimits {
        targets: vec![package],
        present: true,
        ..ReportLimits::default()
    };
    assert!(report.has_non_default());

    let unknown = limits(LimitKind::WasmMemory, FieldLimit::Unknown { grown: false });
    let report = ReportLimits {
        targets: vec![unknown],
        present: true,
        ..ReportLimits::default()
    };
    assert!(report.has_unknown());
    assert!(!report.has_non_default());
}

#[test]
fn grown_default_and_missing_fields_are_shown_with_reasons() {
    let mut default = limits(
        LimitKind::WasmMemory,
        value(LimitKind::WasmMemory, 64, "default"),
    );
    default.field_mut(LimitKind::WasmMemory).mark_grown();
    let mut missing = limits(LimitKind::WasmTransfer, FieldLimit::Missing);
    missing.field_mut(LimitKind::WasmTransfer).mark_grown();
    assert_eq!(
        fact_lines(&[default, missing], false),
        [
            "+ wasm-memory 64 (default)",
            "+ wasm-transfer: the report has no limit field (default 256MiB)",
        ]
    );
}

// 関門: 出どころの知らない綴りを既定と読み替えると、確認を飛ばして既定と違う上限で動く。
#[test]
fn unrecognized_sources_are_not_defaults() {
    for kind in LimitKind::ALL {
        let none = LimitMemory::default();
        for source in ["Default", "", "workspacePackage", "ENTRYPACKAGE"] {
            assert!(
                none.grew_from(&limits(kind, value(kind, 1, source))),
                "{kind:?} {source:?}"
            );
        }
        // `default` だけが、記憶の無い欄で確認を省ける出どころである。
        assert!(
            !none.grew_from(&limits(kind, value(kind, 1, "default"))),
            "{kind:?}"
        );
    }
}
