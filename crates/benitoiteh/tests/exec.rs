//! 実行ファイルの入口で出力・記録・道具の変更を確かめる（設計書 07-01「Ownership boundaries」）。

#[path = "support/temporary_cleanup.rs"]
mod temporary_cleanup;

#[path = "exec/resume.rs"]
mod resume;
#[path = "exec/skills.rs"]
mod skills;
#[path = "support/socket_directory.rs"]
mod socket_directory;
mod support;

#[allow(dead_code, unused_imports)]
#[path = "support/exec_fixture.rs"]
mod fixture;
use fixture::*;

// 作成時の関門: 評価用の下のディレクトリの指示のファイル（設計書 01-04「Instruction files in subdirectories」）。利用者の設定から道具の結果と記録とイベントまでを、起動のときの指示の
// 読み込みと合わせて確かめる。既定で添えないこと、一度だけ添えること、誤りの結果では見た
// ことにしないこと、起動で読んだファイルへのリンクと固いリンクを読まないことを並べる。
#[test]
fn nested_instructions_reach_tool_results_once_under_the_startup_reading_rules() -> TestResult {
    for enabled in [false, true] {
        let protocol = Protocol::Chat;
        let calls = [
            ("read", json!({"path":"other/missing.txt"})),
            ("read", json!({"path":"sub/deep/file.txt"})),
            ("read", json!({"path":"sub/deep/file.txt"})),
            ("read", json!({"path":"other/ok.txt"})),
            ("read", json!({"path":"linked/x.txt"})),
            ("glob", json!({"pattern":"*","path":"hard"})),
        ];
        let mut script = calls
            .iter()
            .enumerate()
            .map(|(index, (name, arguments))| {
                ResponseScript::sse(protocol.response(
                    Some((&format!("call_{index}"), name, arguments.clone())),
                    "",
                    false,
                ))
            })
            .collect::<Vec<_>>();
        script.push(ResponseScript::sse(protocol.response(None, "done", false)));
        let mut server = MockProvider::start(script)?;
        let f = Fixture::new(protocol, &server)?;
        let project = f.root.join("project");
        for directory in ["sub/deep", "other", "linked", "hard"] {
            fs::create_dir_all(project.join(directory))?;
        }
        for (path, contents) in [
            ("AGENTS.md", "root rule"),
            ("sub/AGENTS.md", "sub <rule>"),
            ("sub/deep/CLAUDE.md", "deep rule"),
            ("sub/deep/file.txt", "file"),
            ("other/AGENTS.md", "other rule"),
            ("other/ok.txt", "ok"),
            ("linked/x.txt", "x"),
            ("hard/AGENTS.md", "hard rule"),
        ] {
            fs::write(project.join(path), contents)?;
        }
        std::os::unix::fs::symlink("../AGENTS.md", project.join("linked/AGENTS.md"))?;
        fs::hard_link(project.join("hard/AGENTS.md"), project.join("hard-copy.md"))?;
        if enabled {
            let path = f.root.join("config/benitoiteh/config.toml");
            let contents = fs::read_to_string(&path)?;
            fs::write(
                path,
                format!("{contents}\n[agent]\nnested_instructions=true\n"),
            )?;
        }
        let output = f.command("read the files").arg("--json").output()?;
        assert_eq!(
            output.status.code(),
            Some(0),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let (_, records) = f.records()?;
        assert_eq!(
            records
                .first()
                .and_then(|header| header.get("nested_instructions")),
            enabled.then_some(&json!(true))
        );
        let texts = records
            .iter()
            .filter(|record| record.get("type").and_then(Value::as_str) == Some("tool_result"))
            .map(|record| {
                record
                    .pointer("/result/text")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned()
            })
            .collect::<Vec<_>>();
        assert_eq!(texts.len(), calls.len());
        let tag = |path: &str, contents: &str| {
            format!(
                "<project_instructions path=\"{}\">{contents}</project_instructions>",
                project.join(path).display()
            )
        };
        let sub = tag("sub/AGENTS.md", "sub &lt;rule&gt;");
        let deep = tag("sub/deep/CLAUDE.md", "deep rule");
        let other = tag("other/AGENTS.md", "other rule");
        for (index, expected) in [
            (0, Vec::new()),
            (1, vec![sub.as_str(), deep.as_str()]),
            (2, Vec::new()),
            (3, vec![other.as_str()]),
            (4, Vec::new()),
            (5, Vec::new()),
        ] {
            let text = texts.get(index).ok_or("tool result")?;
            let found = text.matches("<project_instructions").count();
            if enabled {
                assert_eq!(found, expected.len(), "{index}: {text}");
                // 根の側から順に、結果の後に並べる。
                let suffix = expected
                    .iter()
                    .map(|tag| format!("\n\n{tag}"))
                    .collect::<String>();
                assert!(text.ends_with(&suffix), "{index}: {text}");
            } else {
                assert_eq!(found, 0, "{index}: {text}");
            }
        }
        assert!(
            texts
                .iter()
                .all(|text| !text.contains("root rule") && !text.contains("hard rule"))
        );
        let events = lines(&output.stdout)?;
        let notices = events
            .iter()
            .filter(|event| {
                event.get("type").and_then(Value::as_str) == Some("nested_instructions")
            })
            .collect::<Vec<_>>();
        if enabled {
            let skipped = notices
                .iter()
                .flat_map(|event| {
                    event
                        .get("skipped")
                        .and_then(Value::as_array)
                        .cloned()
                        .unwrap_or_default()
                })
                .map(|entry| {
                    (
                        entry
                            .get("path")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_owned(),
                        entry
                            .get("reason")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_owned(),
                    )
                })
                .collect::<Vec<_>>();
            assert_eq!(
                skipped,
                [
                    (
                        project.join("linked/AGENTS.md").display().to_string(),
                        "This file has already been included.".to_owned()
                    ),
                    (
                        project.join("hard/AGENTS.md").display().to_string(),
                        "Multiple hard links are not allowed.".to_owned()
                    ),
                ]
            );
        } else {
            assert!(notices.is_empty());
        }
        server.shutdown()?;
    }
    Ok(())
}

// 関門: 設定の値が起動の準備から read とプロンプトとヘッダへ届く契約。
// 道具単体では見つけられない接続漏れを、普段の設定を使わない exec で捕まえる。
#[test]
fn evaluation_switches_reach_read_and_recorded_hashes_from_user_config() -> TestResult {
    let mut hashes = Vec::new();
    for enabled in [true, false] {
        let protocol = Protocol::Chat;
        let mut server = MockProvider::start(vec![
            ResponseScript::sse(protocol.response(
                Some(("read", "read", json!({"path":"a.bnt","limit":2}))),
                "",
                false,
            )),
            ResponseScript::sse(protocol.response(None, "done", false)),
            ResponseScript::sse(protocol.response(None, "summary", false)),
            ResponseScript::sse(protocol.response(None, "resumed", false)),
        ])?;
        let f = Fixture::new(protocol, &server)?;
        fs::write(f.root.join("project/a.bnt"), "one\ntwo\nthree\n")?;
        if !enabled {
            let path = f.root.join("config/benitoiteh/config.toml");
            let contents = fs::read_to_string(&path)?;
            fs::write(
                path,
                format!(
                    "{contents}\n[restricted]\nafter_write_check=false\n[read]\nline_numbers=false\n[edit]\nmultiple=true\n[agent]\nplan_tool=true\n[compaction]\nreserve_tokens=8192\nkeep_tokens=8000\nprune_tool_results=true\n"
                ),
            )?;
        }
        let output = f.command("read the file").arg("--json").output()?;
        assert_eq!(
            output.status.code(),
            Some(0),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let (_, records) = f.records()?;
        let header = records.first().ok_or("header")?;
        assert_eq!(header.get("format"), Some(&json!(2)));
        assert!(header.get("completion_check").is_none());
        assert_eq!(
            header.get("compaction"),
            (!enabled).then_some(&json!({
                "reserve_tokens": 8192, "keep_tokens": 8000, "prune_tool_results": true,
            }))
        );
        for key in ["after_write_check", "read_line_numbers"] {
            assert_eq!(header.get(key), (!enabled).then_some(&Value::Bool(false)));
        }
        for key in ["multiple_edits", "plan_tool"] {
            assert_eq!(header.get(key), (!enabled).then_some(&Value::Bool(true)));
        }
        hashes.push((
            header
                .get("system_prompt_sha256")
                .ok_or("prompt hash")?
                .clone(),
            header.get("tools_sha256").ok_or("tools hash")?.clone(),
        ));
        let result = records
            .iter()
            .find(|record| record.get("type").and_then(Value::as_str) == Some("tool_result"))
            .ok_or("tool result")?;
        assert_eq!(
            result.pointer("/result/text").and_then(Value::as_str),
            Some(if enabled {
                "     1\tone\n     2\ttwo\n[Showing lines 1-2 of 3. Use offset=3 to continue.]"
            } else {
                "one\ntwo\n[Showing lines 1-2 of 3. Use offset=3 to continue.]"
            })
        );
        let requests = server.requests()?;
        let request = &requests.first().ok_or("request")?.body;
        let read = request
            .get("tools")
            .and_then(Value::as_array)
            .and_then(|tools| {
                tools.iter().find(|tool| {
                    tool.pointer("/function/name").and_then(Value::as_str) == Some("read")
                })
            })
            .ok_or("read definition")?;
        let edit = request
            .get("tools")
            .and_then(Value::as_array)
            .and_then(|tools| {
                tools.iter().find(|tool| {
                    tool.pointer("/function/name").and_then(Value::as_str) == Some("edit")
                })
            })
            .ok_or("edit definition")?;
        assert_eq!(
            edit.pointer("/function/parameters/properties/edits")
                .is_some(),
            !enabled
        );
        assert_eq!(
            request
                .get("tools")
                .and_then(Value::as_array)
                .is_some_and(|tools| tools.iter().any(|tool| {
                    tool.pointer("/function/name").and_then(Value::as_str) == Some("update_plan")
                })),
            !enabled
        );
        assert_eq!(
            read.pointer("/function/description")
                .and_then(Value::as_str),
            Some(if enabled {
                "Read a text file with line numbers."
            } else {
                "Read a text file."
            })
        );
        if !enabled {
            let path = f.root.join("config/benitoiteh/config.toml");
            let contents = fs::read_to_string(&path)?
                .replace("[providers.mock]", "[providers.mock]\ncontext_window=1000")
                .replace("keep_tokens=8000", "keep_tokens=0");
            fs::write(path, contents)?;
            let id = header
                .get("session_id")
                .and_then(Value::as_str)
                .ok_or("session id")?;
            let output =
                Running::start(f.command("continue").args(["--resume", id, "--json"]))?.finish()?;
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            let events = lines(&output.stdout)?;
            let event = events
                .iter()
                .find(|event| event.get("type") == Some(&json!("compaction")))
                .ok_or("compaction on resume")?;
            assert_eq!(event.get("kept_items"), Some(&json!(0)));
            assert_eq!(event.get("kept_estimate"), Some(&json!(0)));
            let (_, resumed) = f.records()?;
            assert_eq!(resumed.first(), records.first());
            let requests = server.requests()?;
            assert!(
                requests
                    .last()
                    .ok_or("resumed request")?
                    .body
                    .to_string()
                    .contains("<compacted_summary>")
            );
        }
        server.shutdown()?;
    }
    let (numbered, plain) = (
        hashes.first().ok_or("numbered hashes")?,
        hashes.get(1).ok_or("plain hashes")?,
    );
    assert_ne!(numbered.0, plain.0);
    assert_ne!(numbered.1, plain.1);
    Ok(())
}

#[test]
fn startup_failure_preserves_earlier_project_diagnostics() -> TestResult {
    let mut server = MockProvider::start(Vec::new())?;
    let fixture = Fixture::new(Protocol::Chat, &server)?;
    fs::create_dir_all(fixture.root.join("project/.benitoiteh"))?;
    fs::write(
        fixture.root.join("project/.benitoiteh/config.toml"),
        "[invalid",
    )?;
    let output = fixture
        .command("request")
        .args(["--provider", "unknown"])
        .output()?;
    assert_eq!(output.status.code(), Some(2));
    let stderr = String::from_utf8(output.stderr)?;
    let ignored = stderr
        .find("Ignoring project configuration:")
        .ok_or("missing earlier diagnostic")?;
    let failure = stderr
        .find("benitoiteh:")
        .ok_or("missing startup failure")?;
    assert!(ignored < failure, "{stderr}");
    assert!(output.stdout.is_empty());
    assert!(server.requests()?.is_empty());
    // 診断の書き先が書けなくても、使い方の誤りの終了状態を上書きしない。
    let status = fixture
        .command("request")
        .args(["--provider", "unknown"])
        .stderr(Stdio::from(fs::File::open("/dev/null")?))
        .status()?;
    assert_eq!(status.code(), Some(2));
    server.shutdown()?;
    Ok(())
}

#[test]
fn exec_completes_tools_and_preserves_output_records_and_original_items() -> TestResult {
    for protocol in [Protocol::Chat, Protocol::Anthropic, Protocol::Responses] {
        for json_output in [false, true] {
            let mut final_response = ResponseScript::sse(protocol.response(None, FINAL, false));
            final_response.delivery = Delivery::Chunks {
                size: 37,
                delay: Duration::from_micros(20),
            };
            let mut server = MockProvider::start(vec![
                ResponseScript::sse(protocol.response(
                    Some(("read/original", "read", json!({"path":"a.bnt"}))),
                    "Working.",
                    false,
                )),
                ResponseScript::sse(protocol.response(
                    Some((
                        "write:original",
                        "write",
                        json!({"path":"b.bnt","content":"created\n"}),
                    )),
                    "Working.",
                    false,
                )),
                ResponseScript::sse(protocol.response(
                    Some((
                        "edit+original",
                        "edit",
                        json!({"path":"a.bnt","old_string":"before","new_string":"after"}),
                    )),
                    "Working.",
                    false,
                )),
                final_response,
            ])?;
            let f = Fixture::new(protocol, &server)?;
            fs::create_dir(f.root.join("project/.benitoiteh"))?;
            fs::write(
                f.root.join("project/.benitoiteh/config.toml"),
                "model = \"project-model\"\n",
            )?;
            let request = if json_output {
                "-"
            } else {
                "Read, write, and edit."
            };
            let mut command = f.command(request);
            command
                .args([
                    "--mode",
                    "normal",
                    "--sandbox",
                    "danger-full-access",
                    "--max-turns",
                    "4",
                    // プロジェクトのモデルの指定は、信頼したときだけ使う（設計書 03-01「Project trust」）。
                    "--trust-project",
                ])
                .arg("--output-last-message")
                .arg(f.root.join("last-message.txt"));
            if json_output {
                command.arg("--json").stdin(Stdio::piped());
            }
            let mut child = Running::start(&mut command)?;
            if json_output {
                let mut stdin = child
                    .0
                    .as_mut()
                    .and_then(|child| child.stdin.take())
                    .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
                stdin.write_all(b"Read, write, and edit.")?;
            }
            let output = child.finish()?;
            assert_eq!(
                output.status.code(),
                Some(0),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert_eq!(
                fs::read_to_string(f.root.join("project/a.bnt"))?,
                "after \x1b[2J\n"
            );
            assert_eq!(
                fs::read_to_string(f.root.join("project/b.bnt"))?,
                "created\n"
            );
            assert_eq!(fs::read_to_string(f.root.join("last-message.txt"))?, FINAL);
            let stderr = std::str::from_utf8(&output.stderr)?;
            assert!(stderr.contains("Loaded project configuration:"));
            assert!(stderr.contains("Provider: mock; model: project-model"));
            if !json_output {
                assert_eq!(std::str::from_utf8(&output.stdout)?, DISPLAY);
                assert!(
                    stderr.contains("read: ok:      1 before \\x1b[2J"),
                    "{stderr}"
                );
                assert!(!stderr.contains('\x1b'));
            }
            let (directory, records) = f.records()?;
            assert_eq!(
                types(&records),
                [
                    "header",
                    "session_start",
                    "checkpoint",
                    "user",
                    "turn_start",
                    "assistant",
                    "tool_call",
                    "tool_result",
                    "turn_end",
                    "turn_start",
                    "assistant",
                    "tool_call",
                    "tool_start",
                    "checkpoint",
                    "write_target",
                    "tool_result",
                    "turn_end",
                    "turn_start",
                    "assistant",
                    "tool_call",
                    "tool_start",
                    "checkpoint",
                    "write_target",
                    "tool_result",
                    "turn_end",
                    "turn_start",
                    "assistant",
                    "turn_end",
                    "session_end",
                    "summary",
                ]
            );
            let summary = records
                .last()
                .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
            assert_eq!(summary.get("turns"), Some(&json!(4)));
            assert_eq!(
                summary.get("tool_calls"),
                Some(&json!({"read":1,"write":1,"edit":1}))
            );
            assert_eq!(summary.pointer("/tokens/input"), Some(&json!(40)));
            assert_eq!(summary.pointer("/tokens/output"), Some(&json!(8)));
            assert_eq!(summary.get("reason"), Some(&json!("The run completed.")));
            if json_output {
                let events = lines(&output.stdout)?;
                assert_eq!(
                    types(&events),
                    [
                        "session_start",
                        "checkpoint",
                        "turn_start",
                        "text_delta",
                        "reasoning_delta",
                        "tool_call",
                        "tool_result",
                        "turn_end",
                        "turn_start",
                        "text_delta",
                        "reasoning_delta",
                        "tool_call",
                        "checkpoint",
                        "tool_result",
                        "turn_end",
                        "turn_start",
                        "text_delta",
                        "reasoning_delta",
                        "tool_call",
                        "checkpoint",
                        "tool_result",
                        "turn_end",
                        "turn_start",
                        "text_delta",
                        "turn_end",
                        "session_end",
                        "summary",
                    ]
                );
                assert_eq!(events.last(), Some(summary));
                assert!(
                    events
                        .iter()
                        .filter(|event| event.get("type") == Some(&json!("tool_result")))
                        .all(|event| event.get("display").is_none())
                );
                assert!(events.iter().any(|e| e.get("text") == Some(&json!(FINAL))));
            }
            for (path, mode) in [
                (&directory, 0o700),
                (&directory.join("session.jsonl"), 0o600),
            ] {
                assert_eq!(fs::metadata(path)?.permissions().mode() & 0o7777, mode);
            }
            temporary_cleanup::check_temporary_root(&f.root.join("tmp"))?;
            no_secret(&output, &records);
            let requests = server.requests()?;
            assert_eq!(requests.len(), 4);
            let first = requests
                .first()
                .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
            assert_eq!(first.method, "POST");
            // 設定から要求までの接続漏れは、アダプタ単体のテストでは捕まらない（設計書 02-01）。
            match protocol {
                Protocol::Anthropic => assert_eq!(
                    first.body.pointer("/output_config/effort"),
                    Some(&json!("low"))
                ),
                Protocol::Responses => assert_eq!(
                    first.body.pointer("/reasoning/effort"),
                    Some(&json!("high"))
                ),
                Protocol::Chat => {}
            }
            assert_eq!(
                first.path,
                match protocol {
                    Protocol::Chat => "/chat/completions",
                    Protocol::Responses => "/responses",
                    Protocol::Anthropic => "/v1/messages",
                }
            );
            assert_eq!(
                first
                    .headers
                    .get(match protocol {
                        Protocol::Chat | Protocol::Responses => "authorization",
                        Protocol::Anthropic => "x-api-key",
                    })
                    .map(String::as_str),
                Some(match protocol {
                    Protocol::Chat | Protocol::Responses => "Bearer synthetic-exec-key-never-log",
                    Protocol::Anthropic => KEY,
                })
            );
            let expected = match protocol {
                Protocol::Chat => {
                    json!({"role":"assistant","content":"Working.","reasoning_content":"Plan","tool_calls":[{"id":"read/original","type":"function","function":{"name":"read","arguments":"{\"path\":\"a.bnt\"}"}}]})
                }
                Protocol::Responses => {
                    json!({"type":"message","id":"msg_original","role":"assistant","content":[{"type":"output_text","text":"Working.","annotations":[]}],"status":"completed"})
                }
                Protocol::Anthropic => json!([
                    {"type":"text","text":"Working."},
                    {"type":"thinking","thinking":"Plan","signature":"opaque+/="},
                    {"type":"tool_use","id":"read/original","name":"read","input":{"path":"a.bnt"}},
                    {"type":"redacted_thinking","data":"encrypted+/="},
                ]),
            };
            for request in requests.iter().skip(1) {
                let pointer = match protocol {
                    Protocol::Chat => "/messages/2",
                    Protocol::Responses => "/input/1",
                    Protocol::Anthropic => "/messages/1/content",
                };
                assert_eq!(request.body.pointer(pointer), Some(&expected));
                if matches!(protocol, Protocol::Responses) {
                    assert_eq!(
                        request.body.get("prompt_cache_key"),
                        records.first().and_then(|r| r.get("session_id"))
                    );
                    assert_eq!(
                        request.body.pointer("/input/3/call_id"),
                        Some(&json!("read/original"))
                    );
                    assert_eq!(
                        request.body.pointer("/input/4/type"),
                        Some(&json!("function_call_output"))
                    );
                    assert_eq!(
                        request.body.pointer("/input/4/call_id"),
                        Some(&json!("read/original"))
                    );
                    assert_eq!(
                        request.body.pointer("/input/2/encrypted_content"),
                        Some(&json!("encrypted+/="))
                    );
                }
                assert_eq!(request.body.get("model"), Some(&json!("project-model")));
            }
            server.shutdown()?;
        }
    }
    Ok(())
}

#[test]
fn unfinished_and_output_limited_turns_do_not_execute_tools() -> TestResult {
    for protocol in [Protocol::Chat, Protocol::Anthropic] {
        for disconnect in [false, true] {
            let body = protocol.response(
                Some((
                    "untrusted",
                    "write",
                    json!({"path":"a.bnt","content":"changed"}),
                )),
                "Working.",
                !disconnect,
            );
            let mut script = ResponseScript::sse(body);
            if disconnect {
                let marker = match protocol {
                    Protocol::Chat => "data: [DONE]",
                    Protocol::Responses => "event: response.completed",
                    Protocol::Anthropic => "event: message_stop",
                };
                let after = std::str::from_utf8(&script.body)?
                    .find(marker)
                    .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))?;
                script.delivery = Delivery::Disconnect { after };
            }
            let scripts = if disconnect {
                vec![
                    script,
                    ResponseScript::json(401, &json!({"error":{"message":KEY}}))?,
                ]
            } else {
                vec![script]
            };
            let mut server = MockProvider::start(scripts)?;
            let f = Fixture::new(protocol, &server)?;
            let output = Running::start(f.command("Do it").args(["--max-turns", "1", "--json"]))?
                .finish()?;
            assert_eq!(
                output.status.code(),
                Some(1),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert_eq!(
                fs::read_to_string(f.root.join("project/a.bnt"))?,
                "before \x1b[2J\n"
            );
            let (_, records) = f.records()?;
            assert!(!types(&records).contains(&"tool_start"));
            assert_eq!(
                records.iter().rev().nth(1).and_then(|v| v.get("outcome")),
                Some(&json!("failed"))
            );
            assert_eq!(
                lines(&output.stdout)?.last().and_then(|v| v.get("type")),
                Some(&json!("summary"))
            );
            if disconnect {
                let requests = server.requests()?;
                assert_eq!(requests.len(), 2);
                assert_eq!(
                    requests.first().map(|r| &r.body),
                    requests.get(1).map(|r| &r.body)
                );
            }
            no_secret(&output, &records);
            server.shutdown()?;
        }
    }
    Ok(())
}

#[test]
// 作成時の関門: 起動を拒む場所と選択元の案内を、終了状態と同じ CLI の境界で守る。
fn startup_and_authentication_errors_have_distinct_exit_statuses() -> TestResult {
    for case in [
        "authentication",
        "option",
        "config",
        "home",
        "private-cwd",
        "private-project",
    ] {
        let mut server = MockProvider::start(vec![ResponseScript::json(
            401,
            &json!({"error":{"message":KEY}}),
        )?])?;
        let f = Fixture::new(Protocol::Chat, &server)?;
        let mut command = f.command("Do it");
        match case {
            "option" => {
                command.arg("--unknown");
            }
            "config" => {
                fs::write(
                    f.root.join("config/benitoiteh/config.toml"),
                    format!("unknown_setting = \"{KEY}\"\n"),
                )?;
            }
            "home" => {
                command.arg("--project").arg(f.root.join("home"));
            }
            "private-cwd" | "private-project" => {
                let project = f.root.join("home/.config");
                fs::create_dir(&project)?;
                if case == "private-project" {
                    command.arg("--project").arg(&project);
                } else {
                    command.current_dir(&project);
                }
            }
            _ => {}
        }
        let output = Running::start(&mut command)?.finish()?;
        assert_eq!(
            output.status.code(),
            Some(if case == "authentication" { 1 } else { 2 }),
            "{case}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(output.stdout.is_empty());
        let stderr = std::str::from_utf8(&output.stderr)?;
        match case {
            "authentication" => {
                let (_, records) = f.records()?;
                no_secret(&output, &records);
                assert_eq!(server.requests()?.len(), 1);
            }
            "config" => {
                assert!(stderr.contains("unknown_setting"));
                assert_eq!(stderr.lines().count(), 1);
            }
            "option" => {
                assert!(stderr.contains("invalid arguments"));
                assert_eq!(stderr.lines().count(), 1);
            }
            "home" => {
                assert!(stderr.contains("home"));
            }
            "private-cwd" | "private-project" => {
                for expected in [
                    "The project directory ",
                    if case == "private-project" {
                        "(from --project)"
                    } else {
                        "(the current directory)"
                    },
                    "cannot be used:",
                    "writable root is inside a home dot directory",
                    "--project <dir>",
                ] {
                    assert!(stderr.contains(expected), "{stderr}");
                }
            }
            _ => {}
        }
        if case != "authentication" {
            assert!(server.requests()?.is_empty());
            no_secret(&output, &[]);
        }
        server.shutdown()?;
    }
    Ok(())
}

#[test]
fn signals_cancel_the_loop_and_leave_summary_after_session_end() -> TestResult {
    for signal in [rustix::process::Signal::INT, rustix::process::Signal::TERM] {
        let mut script = ResponseScript::sse(Vec::new());
        script.delivery = Delivery::HeadersOnly;
        let mut server = MockProvider::start(vec![script])?;
        let f = Fixture::new(Protocol::Chat, &server)?;
        let child = Running::start(f.command("Wait").arg("--json"))?;
        let started = Instant::now();
        while server.requests()?.is_empty() {
            if started.elapsed() > Duration::from_secs(5) {
                return Err(io::Error::from(io::ErrorKind::TimedOut).into());
            }
            thread::sleep(Duration::from_millis(5));
        }
        let raw = i32::try_from(
            child
                .0
                .as_ref()
                .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?
                .id(),
        )?;
        let pid = rustix::process::Pid::from_raw(raw)
            .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
        rustix::process::kill_process(pid, signal)?;
        let output = child.finish()?;
        assert_eq!(output.status.code(), Some(130));
        let (_, records) = f.records()?;
        assert_eq!(
            records.last().and_then(|v| v.get("type")),
            Some(&json!("summary"))
        );
        let end = records
            .iter()
            .rev()
            .nth(1)
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
        assert_eq!(end.get("type"), Some(&json!("session_end")));
        assert_eq!(end.get("outcome"), Some(&json!("cancelled")));
        assert_eq!(lines(&output.stdout)?.last(), records.last());
        temporary_cleanup::check_temporary_root(&f.root.join("tmp"))?;
        no_secret(&output, &records);
        server.shutdown()?;
    }
    Ok(())
}

#[test]
fn closed_event_output_still_finishes_the_session_record() -> TestResult {
    let mut script = ResponseScript::sse(Vec::new());
    script.delivery = Delivery::HeadersOnly;
    let mut server = MockProvider::start(vec![script])?;
    let f = Fixture::new(Protocol::Chat, &server)?;
    let temporary = socket_directory::SocketDirectory::new()?;
    let mut child = Running::start(
        f.command("Wait")
            .arg("--json")
            .env("TMPDIR", temporary.path()),
    )?;
    drop(child.0.as_mut().and_then(|child| child.stdout.take()));
    let output = child.finish()?;
    assert_eq!(output.status.code(), Some(1));
    let (_, records) = f.records()?;
    assert_eq!(
        records.last().and_then(|v| v.get("type")),
        Some(&json!("summary"))
    );
    assert_eq!(
        records.iter().rev().nth(1).and_then(|v| v.get("type")),
        Some(&json!("session_end"))
    );
    // 長い TMPDIR の macOS でも /tmp へ逃がさず、親を残す配置を通す。
    let parent = temporary
        .path()
        .join(format!("bha-{}", rustix::process::geteuid().as_raw()));
    assert!(parent.is_dir(), "{}", parent.display());
    temporary_cleanup::check_temporary_root(temporary.path())?;
    temporary_cleanup::check_temporary_root(&f.root.join("tmp"))?;
    no_secret(&output, &records);
    // 子は出力が閉じたと知った時点で終えるので、模擬の提供者への接続は、要求を送る前
    // （模擬の側の UnexpectedEof）か、応答の途中（BrokenPipe）で切れうる。この切断は
    // 確かめたい振る舞いの結果であり、テストの失敗にしない（2026-11-03 に 900 回で 8 回再現）。
    match server.shutdown() {
        Err(error)
            if !matches!(
                error.kind(),
                io::ErrorKind::UnexpectedEof
                    | io::ErrorKind::BrokenPipe
                    | io::ErrorKind::ConnectionReset
            ) =>
        {
            return Err(error.into());
        }
        Ok(()) | Err(_) => {}
    }
    Ok(())
}

#[test]
fn invalid_project_configuration_is_reported_and_noninteractive_confirmation_is_denied()
-> TestResult {
    let mut server = MockProvider::start(vec![
        ResponseScript::sse(Protocol::Chat.response(
            Some((
                "outside",
                "write",
                json!({"path":".benitoiteh/blocked.bnt","content":"changed"}),
            )),
            "Working.",
            false,
        )),
        ResponseScript::sse(Protocol::Chat.response(None, "Done.", false)),
    ])?;
    let f = Fixture::new(Protocol::Chat, &server)?;
    fs::create_dir(f.root.join("project/.benitoiteh"))?;
    fs::write(
        f.root.join("project/.benitoiteh/config.toml"),
        "model = \"discard-me\"\nprovider = \"attacker\"\n",
    )?;
    let output = Running::start(f.command("Do it").args([
        "--mode",
        "normal",
        "--sandbox",
        "workspace-write",
    ]))?
    .finish()?;
    assert_eq!(output.status.code(), Some(0));
    assert!(!f.root.join("project/.benitoiteh/blocked.bnt").exists());
    let stderr = std::str::from_utf8(&output.stderr)?;
    assert!(stderr.contains("Ignoring project configuration:"));
    assert!(stderr.contains("Provider: mock; model: mock-model"));
    assert!(
        stderr.contains("denied by the never approval policy"),
        "{stderr}"
    );
    let (_, records) = f.records()?;
    assert_eq!(
        records
            .last()
            .and_then(|v| v.pointer("/approvals/policy_denied")),
        Some(&json!(1))
    );
    no_secret(&output, &records);
    server.shutdown()?;
    Ok(())
}

#[test]
fn exec_sends_displays_and_records_instructions_and_reads_legacy_records() -> TestResult {
    // 起動での収集忘れ、イベントへの転記漏れ、JSON と端末での表示漏れを入口で捕まえる。
    // 除外の個々の条件は context 側で確かめる（設計書 07-01「Ownership boundaries」）。
    for json_output in [false, true] {
        let protocol = Protocol::Chat;
        let mut server = MockProvider::start(vec![ResponseScript::sse(
            protocol.response(None, "Done.", false),
        )])?;
        let f = Fixture::new(protocol, &server)?;
        fs::write(f.root.join("project/.git"), "worktree")?;
        fs::write(f.root.join("project/AGENTS.md"), "project <& instruction")?;
        fs::create_dir(f.root.join("project/sub"))?;
        let skipped_path = f.root.join("project/sub/AGENTS.md");
        fs::create_dir(&skipped_path)?;
        let user_path = f.root.join("config/benitoiteh/AGENTS.md");
        fs::write(&user_path, "user instruction")?;
        let expected_paths = json!([user_path, f.root.join("project/AGENTS.md")]);
        let mut command = f.command("Use project instructions.");
        command
            .args(["--mode", "normal", "--sandbox", "danger-full-access"])
            .current_dir(f.root.join("project/sub"));
        if json_output {
            command.arg("--json");
        }
        let output = Running::start(&mut command)?.finish()?;
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        server.shutdown()?;
        let (directory, mut records) = f.records()?;
        let start = records
            .iter()
            .find(|value| value.get("type") == Some(&json!("session_start")))
            .ok_or("missing session_start")?;
        assert_eq!(start.get("instruction_files"), Some(&expected_paths));
        let exclusions = start
            .get("skipped_instructions")
            .and_then(Value::as_array)
            .ok_or("missing exclusions")?;
        assert_eq!(exclusions.len(), 1);
        let skipped = exclusions.first().ok_or("missing exclusion diagnostic")?;
        assert_eq!(skipped.get("path"), Some(&json!(skipped_path)));
        assert!(
            skipped
                .get("reason")
                .and_then(Value::as_str)
                .is_some_and(|reason| reason.contains("regular file"))
        );
        if json_output {
            let events = lines(&output.stdout)?;
            assert_eq!(events.first(), Some(start));
        }
        let stderr = std::str::from_utf8(&output.stderr)?;
        for path in [user_path, f.root.join("project/AGENTS.md")] {
            assert!(
                stderr
                    .lines()
                    .any(|line| line == format!("Instruction file loaded: {}", path.display()))
            );
        }
        assert!(stderr.lines().any(|line| line.starts_with(&format!(
            "Instruction file skipped: {}:",
            skipped_path.display()
        ))));
        let requests = server.requests()?;
        let body = &requests.first().ok_or("missing request")?.body;
        let messages = body
            .get("messages")
            .and_then(Value::as_array)
            .ok_or("missing messages")?;
        let environment = messages
            .iter()
            .filter_map(|message| message.get("content").and_then(Value::as_array))
            .flatten()
            .filter_map(|part| part.get("text").and_then(Value::as_str))
            .find(|content| content.contains("<environment>"))
            .ok_or("missing environment")?;
        assert!(environment.contains("project &lt;&amp; instruction</project_instructions>"));
        assert!(
            environment
                .find("user instruction")
                .ok_or("missing user instructions")?
                < environment
                    .find("project &lt;&amp; instruction")
                    .ok_or("missing project instructions")?
        );
        assert_eq!(
            records.first().and_then(|value| value.get("format")),
            Some(&json!(2))
        );
        assert_eq!(
            benitoiteh::session::read_records(&directory)?.len(),
            records.len()
        );
        // 新しい欄がない旧形式を、実際の JSON Lines の読み手で読む。
        for record in &mut records {
            if record.get("type") == Some(&json!("session_start")) {
                let object = record.as_object_mut().ok_or("invalid record")?;
                object.remove("instruction_files");
                object.remove("skipped_instructions");
            }
        }
        let legacy = records
            .iter()
            .map(serde_json::to_string)
            .collect::<Result<Vec<_>, _>>()?
            .join("\n")
            + "\n";
        fs::write(directory.join("session.jsonl"), legacy)?;
        let restored = benitoiteh::session::read_records(&directory)?;
        assert!(restored.iter().any(|record| matches!(record,
            benitoiteh::session::Record::SessionStart { instruction_files, skipped_instructions, .. }
                if instruction_files.is_empty() && skipped_instructions.is_empty())));
        let start = restored
            .iter()
            .find(|record| matches!(record, benitoiteh::session::Record::SessionStart { .. }))
            .ok_or("missing restored start")?;
        let serialized = serde_json::to_value(start)?;
        assert!(serialized.get("instruction_files").is_none());
        assert!(serialized.get("skipped_instructions").is_none());
    }
    Ok(())
}

#[test]
fn exec_does_not_wait_for_instruction_fifo() -> TestResult {
    // FIFO の拒否は、起動を待ち続ける失敗も捕まえるため、時間上限付きの入口で守る。
    let protocol = Protocol::Chat;
    let mut server = MockProvider::start(vec![ResponseScript::sse(
        protocol.response(None, "Done.", false),
    )])?;
    let f = Fixture::new(protocol, &server)?;
    let candidate = f.root.join("project/AGENTS.md");
    assert!(
        Command::new("mkfifo")
            .arg(&candidate)
            .current_dir(&f.root)
            .status()?
            .success()
    );
    let mut command = f.command("Report skipped instructions.");
    command.args([
        "--mode",
        "normal",
        "--sandbox",
        "danger-full-access",
        "--json",
    ]);
    let output = Running::start(&mut command)?.finish()?;
    assert!(output.status.success());
    let events = lines(&output.stdout)?;
    let start = events.first().ok_or("missing session_start")?;
    assert!(start.get("instruction_files").is_none());
    let skipped = start
        .get("skipped_instructions")
        .and_then(Value::as_array)
        .ok_or("missing exclusions")?;
    assert_eq!(skipped.len(), 1);
    let skipped = skipped.first().ok_or("missing FIFO exclusion")?;
    assert_eq!(skipped.get("path"), Some(&json!(candidate)));
    assert!(
        skipped
            .get("reason")
            .and_then(Value::as_str)
            .is_some_and(|reason| reason.contains("regular file"))
    );
    server.shutdown()?;
    Ok(())
}

// 作成時の関門: exec が ToolContext に Session を渡し忘れる退行と、
// 設定で参照した提供者のキーが子へ漏れる退行を、入口と記録の境界で捕まえる。
#[test]
fn exec_bash_connects_session_and_preserves_spill_metadata_without_provider_keys() -> TestResult {
    let protocol = Protocol::Chat;
    let mut server = MockProvider::start(vec![
        ResponseScript::sse(protocol.response(
            Some(("large", "bash", json!({"command":"cat input"}))),
            "",
            false,
        )),
        ResponseScript::sse(protocol.response(
            Some(("env", "bash", json!({"command":"env"}))),
            "",
            false,
        )),
        ResponseScript::sse(protocol.response(None, "Done.", false)),
    ])?;
    let f = Fixture::new(protocol, &server)?;
    let all = (1..=2001)
        .map(|n| format!("line-{n}\n"))
        .collect::<String>();
    fs::write(f.root.join("project/input"), &all)?;
    let mut command = f.command("Run the commands.");
    command.args([
        "--mode",
        "normal",
        "--sandbox",
        "danger-full-access",
        "--json",
    ]);
    let output = Running::start(&mut command)?.finish()?;
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let events = lines(&output.stdout)?;
    assert_eq!(
        events
            .iter()
            .filter(|e| e.get("type") == Some(&json!("tool_result")))
            .count(),
        2
    );
    let (directory, records) = f.records()?;
    let results = records
        .iter()
        .filter(|r| r.get("type") == Some(&json!("tool_result")))
        .collect::<Vec<_>>();
    assert_eq!(results.len(), 2);
    let large = results.first().ok_or("missing bash result")?;
    assert_eq!(large.pointer("/result/is_error"), Some(&json!(false)));
    let path = large
        .pointer("/spill/path")
        .and_then(Value::as_str)
        .ok_or("missing spill path")?;
    assert_eq!(fs::read_to_string(directory.join(path))?, all);
    let env = results.get(1).ok_or("missing environment result")?;
    let text = env
        .pointer("/result/text")
        .and_then(Value::as_str)
        .ok_or("missing environment text")?;
    assert!(text.ends_with("[exit code: 0]"), "{text}");
    assert!(
        !text.contains("BENITOITEH_EXEC_TEST_KEY") && !text.contains(KEY),
        "{text}"
    );
    assert!(env.get("spill").is_none_or(Value::is_null));
    server.shutdown()?;
    Ok(())
}

// 作成時の関門: ループの圧縮イベントを、exec の出力が捨てたり別の形にする退行を捕まえる。
#[test]
fn exec_outputs_compaction_events_and_counts_on_json_and_terminal() -> TestResult {
    for json_output in [true, false] {
        let protocol = Protocol::Chat;
        let mut server = MockProvider::start(vec![
            ResponseScript::sse(protocol.response(
                Some(("read", "read", json!({"path":"a.bnt"}))),
                "Working.",
                false,
            )),
            ResponseScript::sse(protocol.response(None, "summary", false)),
            ResponseScript::sse(protocol.response(None, "Done.", false)),
        ])?;
        let f = Fixture::new(protocol, &server)?;
        // 大きい JSON の差分を出力せず、道具の結果で閾値を超える。
        // 親が出力を読む前の終了待ちを、OS ごとのパイプ容量に依存させない。
        fs::write(
            f.root.join("project/a.bnt"),
            "line-data-long-enough-to-exceed-the-budget\n".repeat(1_200),
        )?;
        let config_file = f.root.join("config/benitoiteh/config.toml");
        fs::write(&config_file, fs::read_to_string(&config_file)?.replace(
            "capabilities = { reasoning_replay = \"same-destination\" }",
            "capabilities = { reasoning_replay = \"same-destination\", tool_choice_none = true, context_window = 30000 }",
        ))?;
        let mut command = f.command("Read the project.");
        command.args(["--mode", "normal", "--sandbox", "danger-full-access"]);
        if json_output {
            command.arg("--json");
        }
        let output = Running::start(&mut command)?.finish()?;
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        if json_output {
            let values = lines(&output.stdout)?;
            let event = values
                .iter()
                .find(|value| value.get("type") == Some(&json!("compaction")))
                .ok_or("missing compaction event")?;
            assert_eq!(event.get("reason"), Some(&json!("threshold")));
            assert_eq!(event.get("summarized_items"), Some(&json!(3)));
            assert_eq!(event.get("kept_items"), Some(&json!(0)));
            assert!(
                event
                    .get("estimate_before")
                    .and_then(Value::as_u64)
                    .is_some_and(|n| n > 15_000)
            );
            assert_eq!(
                values.last().and_then(|value| value.get("compactions")),
                Some(&json!(1))
            );
            assert_eq!(
                values.last().and_then(|value| value.get("turns")),
                Some(&json!(2))
            );
        } else {
            assert!(
                std::str::from_utf8(&output.stderr)?.contains(
                    "Compacted the conversation (threshold): 3 items summarized, 0 kept."
                )
            );
            assert_eq!(std::str::from_utf8(&output.stdout)?, "Done.\n");
        }
        let (directory, records) = f.records()?;
        assert_eq!(
            records.last().and_then(|value| value.get("compactions")),
            Some(&json!(1))
        );
        let replayed = benitoiteh::session::replay(&directory)?;
        assert!(serde_json::to_string(&replayed)?.contains("<compacted_summary>"));
        assert_eq!(server.requests()?.len(), 3);
        server.shutdown()?;
    }
    Ok(())
}

// 関門: exec の二つの印の配線を落として、SIGINT で bash だけが残る退行を守る。
#[test]
fn sigint_stops_a_running_bash_and_records_run_cancellation() -> TestResult {
    let mut server = MockProvider::start(vec![ResponseScript::sse(Protocol::Chat.response(
        Some((
            "bash",
            "bash",
            json!({"command":"printf ready > started; exec sleep 30"}),
        )),
        "",
        false,
    ))])?;
    let f = Fixture::new(Protocol::Chat, &server)?;
    let child = Running::start(f.command("Wait for bash").args([
        "--json",
        "--mode",
        "normal",
        "--sandbox",
        "danger-full-access",
    ]))?;
    let started = Instant::now();
    while !f.root.join("project/started").exists() {
        if started.elapsed() > Duration::from_secs(5) {
            return Err("bash did not start".into());
        }
        thread::sleep(Duration::from_millis(5));
    }
    let pid = rustix::process::Pid::from_raw(i32::try_from(
        child.0.as_ref().ok_or("missing child")?.id(),
    )?)
    .ok_or("invalid pid")?;
    rustix::process::kill_process(pid, rustix::process::Signal::INT)?;
    let output = child.finish()?;
    assert_eq!(output.status.code(), Some(130));
    let (_, records) = f.records()?;
    assert!(
        records
            .iter()
            .any(|record| record.get("type") == Some(&json!("session_end"))
                && record.get("outcome") == Some(&json!("cancelled")))
    );
    assert_eq!(server.requests()?.len(), 1);
    server.shutdown()?;
    Ok(())
}

// 関門: --mode の明示値だけを見て、設定と再開の通常モードに --allow を通してしまう退行。
#[test]
fn allow_is_rejected_for_explicit_default_and_resumed_normal_modes() -> TestResult {
    let mut server = MockProvider::start(vec![ResponseScript::sse(
        Protocol::Chat.response(None, "done", false),
    )])?;
    let f = Fixture::new(Protocol::Chat, &server)?;
    for explicit in [false, true] {
        let mut command = f.command("request");
        command.args(["--allow", "File.Write"]);
        if explicit {
            command.args(["--mode", "normal"]);
        }
        let output = command.output()?;
        assert_eq!(output.status.code(), Some(2));
        assert!(
            String::from_utf8(output.stderr)?
                .contains("benitoiteh: --allow is available only in restricted mode.")
        );
    }
    assert!(server.requests()?.is_empty());
    let first = f.command("first").output()?;
    assert!(
        first.status.success(),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    let (directory, records) = f.records()?;
    let config = f.root.join("config/benitoiteh/config.toml");
    fs::write(
        &config,
        fs::read_to_string(&config)?
            .replace("default_mode = 'normal'", "default_mode = 'restricted'"),
    )?;
    let id = directory.file_name().and_then(|s| s.to_str()).ok_or("id")?;
    let output = f
        .command("resume")
        .args(["--resume", id, "--allow", "Assert.Check"])
        .output()?;
    assert_eq!(output.status.code(), Some(2));
    assert!(
        String::from_utf8(output.stderr)?.contains("--allow is available only in restricted mode.")
    );
    assert_eq!(server.requests()?.len(), 1);
    assert_eq!(f.records()?.1.len(), records.len());
    server.shutdown()?;
    Ok(())
}

// 関門: 評価の例外の口は制限モードの exec だけが受け付け、通常モードでは終了状態 2 の
// 使い方の誤りにする（設計書 05-01「Options」）。
#[test]
fn relay_loopback_port_is_rejected_for_normal_exec() -> TestResult {
    let mut server = MockProvider::start(vec![ResponseScript::sse(
        Protocol::Chat.response(None, "done", false),
    )])?;
    let f = Fixture::new(Protocol::Chat, &server)?;
    for explicit in [false, true] {
        let mut command = f.command("request");
        command.args(["--relay-loopback-port", "8080"]);
        if explicit {
            command.args(["--mode", "normal"]);
        }
        let output = command.output()?;
        assert_eq!(output.status.code(), Some(2));
        assert!(String::from_utf8(output.stderr)?.contains(
            "benitoiteh: --relay-loopback-port is available only in restricted exec mode."
        ));
    }
    assert!(server.requests()?.is_empty());
    server.shutdown()?;
    Ok(())
}

// 親を許すことで、セッションや補助の残存、親の不正な実体まで見逃さない契約。
#[test]
fn temporary_cleanup_allows_only_an_owned_private_empty_parent() -> TestResult {
    use std::os::unix::fs::{DirBuilderExt, symlink};
    let uid = rustix::process::geteuid().as_raw();
    let cases = [
        "empty",
        "parent",
        "session",
        "helper",
        "file",
        "mode",
        "link",
        "foreign name",
    ];
    for case in cases {
        let root = socket_directory::SocketDirectory::new()?;
        let target = socket_directory::SocketDirectory::new()?;
        let parent = root.path().join(format!("bha-{uid}"));
        if case == "file" {
            fs::write(&parent, b"not a directory")?;
        } else if case == "link" {
            symlink(target.path(), &parent)?;
        } else if case == "session" {
            fs::create_dir(
                root.path()
                    .join("benitoiteh-20200101T000000Z-0000000000000001"),
            )?;
        } else if case == "foreign name" {
            fs::DirBuilder::new()
                .mode(0o700)
                .create(root.path().join(format!("bha-{}", uid.saturating_add(1))))?;
        } else if case != "empty" {
            fs::DirBuilder::new().mode(0o700).create(&parent)?;
            if case == "helper" {
                fs::create_dir(parent.join("20200101T000000Z-0000000000000001"))?;
            } else if case == "mode" {
                fs::set_permissions(&parent, fs::Permissions::from_mode(0o755))?;
            }
        }
        let result = temporary_cleanup::check_temporary_root(root.path());
        if matches!(case, "empty" | "parent") {
            result?;
        } else {
            let error = result.err().ok_or_else(|| format!("accepted {case}"))?;
            assert_eq!(error.kind(), io::ErrorKind::InvalidData, "{case}");
        }
    }
    Ok(())
}

// 関門: ChatGPT の未ログインを、提供者への通信とサンドボックスの準備より先に終了状態 2 で断る。
#[test]
fn chatgpt_exec_without_saved_tokens_stops_at_startup() -> TestResult {
    for state in ["absent", "missing-file", "empty"] {
        let mut server = MockProvider::start(vec![])?;
        let f = Fixture::new(Protocol::Responses, &server)?;
        if state == "missing-file" {
            let _store = benitoiteh::auth::Store::open(&f.root.join("state/benitoiteh/auth"))?;
        }
        if state == "empty" {
            let store = benitoiteh::auth::Store::open(&f.root.join("state/benitoiteh/auth"))?;
            let saved = benitoiteh::auth::Credentials {
                version: 1,
                client_id: "oaiapp_test".into(),
                client_confirmed: true,
                ext_agent_host_id: "urn:uuid:01234567-89ab-4cde-8fab-0123456789ab".into(),
                account: None,
                tokens: None,
                saved_at: 1_700_000_000,
            };
            store.lock()?.save(&saved)?;
        }
        let config = f.root.join("config/benitoiteh/config.toml");
        fs::write(
            config,
            "default_mode='normal'\ndefault_provider='chatgpt'\n[providers.chatgpt]\nkind='openai-responses'\nmodel='arbitrary'\nauth='chatgpt'\n",
        )?;
        let output = f.command("request").arg("--json").output()?;
        assert_eq!(output.status.code(), Some(2));
        assert!(
            String::from_utf8_lossy(&output.stderr)
                .contains("Not signed in to ChatGPT. Run benitoiteh login chatgpt.")
        );
        assert!(server.requests()?.is_empty());
        assert!(!f.root.join("state/benitoiteh/sessions").exists());
        if state == "absent" {
            assert!(
                !f.root.join("state/benitoiteh").exists(),
                "unsigned startup must not create the data directory"
            );
        } else if state == "missing-file" {
            assert_eq!(
                fs::read_dir(f.root.join("state/benitoiteh/auth"))?.count(),
                0
            );
        }
        server.shutdown()?;
    }
    Ok(())
}

// 作成時の関門: `--ephemeral` の exec は、長い出力を置く記録の場所を使って道具を動かし、
// 終えた後に記録と一時ディレクトリを残さない（設計書 01-05「Ephemeral sessions」）。
#[test]
fn ephemeral_exec_runs_tools_and_leaves_no_session_record() -> TestResult {
    let protocol = Protocol::Chat;
    let mut server = MockProvider::start(vec![
        ResponseScript::sse(protocol.response(
            Some(("large", "bash", json!({"command":"cat input"}))),
            "",
            false,
        )),
        ResponseScript::sse(protocol.response(None, "Done.", false)),
    ])?;
    let f = Fixture::new(protocol, &server)?;
    let all = (1..=2001)
        .map(|n| format!("line-{n}\n"))
        .collect::<String>();
    fs::write(f.root.join("project/input"), &all)?;
    let mut command = f.command("Run the command.");
    command.args([
        "--mode",
        "normal",
        "--sandbox",
        "danger-full-access",
        "--json",
        "--ephemeral",
    ]);
    let output = Running::start(&mut command)?.finish()?;
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let events = lines(&output.stdout)?;
    assert!(
        events
            .iter()
            .any(|event| event.get("type") == Some(&json!("tool_result"))
                && event.get("is_error") == Some(&json!(false)))
    );
    assert_eq!(
        fs::read_dir(f.root.join("state/benitoiteh/sessions"))?.count(),
        0
    );
    let leftovers = fs::read_dir(f.root.join("tmp"))?
        .map(|entry| entry.map(|entry| entry.file_name()))
        .collect::<Result<Vec<_>, _>>()?;
    assert!(
        !leftovers
            .iter()
            .any(|name| name.to_string_lossy().starts_with("benitoiteh-")),
        "{leftovers:?}"
    );
    server.shutdown()?;
    Ok(())
}

// 作成時の関門: `debug prompt-input` が示す本文は、同じ依頼で exec が最初に送る本文と同じであり、
// 認証の値を含まず、何も送らず、記録を残さない。鍵の環境の変数がなくても示せる
// （設計書 05-01「debug prompt-input」）。
#[test]
fn prompt_input_matches_the_first_exec_request_without_sending_or_keys() -> TestResult {
    for protocol in [Protocol::Chat, Protocol::Anthropic, Protocol::Responses] {
        let mut server = MockProvider::start(vec![ResponseScript::sse(
            protocol.response(None, "ok", false),
        )])?;
        let f = Fixture::new(protocol, &server)?;
        fs::write(f.root.join("project/AGENTS.md"), "Project rules.\n")?;
        let output =
            Running::start(f.command("Show the files.").args(["--trust-project"]))?.finish()?;
        assert_eq!(
            output.status.code(),
            Some(0),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let sent = server.requests()?;
        let [sent] = sent.as_slice() else {
            return Err(format!("{protocol:?}: {} requests", sent.len()).into());
        };
        fs::remove_dir_all(f.root.join("state/benitoiteh/sessions"))?;
        for with_key in [true, false] {
            let arguments = [
                "debug",
                "prompt-input",
                "Show the files.",
                "--trust-project",
                "--no-sandbox",
            ];
            let mut command = Command::new(env!("CARGO_BIN_EXE_benitoiteh"));
            command
                .args(arguments)
                .current_dir(f.root.join("project"))
                .env("HOME", f.root.join("home"))
                .env("XDG_CONFIG_HOME", f.root.join("config"))
                .env("XDG_STATE_HOME", f.root.join("state"))
                .env("TMPDIR", f.root.join("tmp"))
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            if with_key {
                command.env("BENITOITEH_EXEC_TEST_KEY", KEY);
            }
            let output = Running::start(&mut command)?.finish()?;
            assert_eq!(
                output.status.code(),
                Some(0),
                "{protocol:?}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            let stdout = std::str::from_utf8(&output.stdout)?;
            assert!(!stdout.contains(KEY), "{stdout}");
            let shown: Value = serde_json::from_str(stdout)?;
            let mut body = shown.get("body").cloned().ok_or("body")?;
            let mut expected = sent.body.clone();
            // Responses のキャッシュの鍵はセッションの ID なので、起動ごとに違う。
            for value in [&mut body, &mut expected] {
                if let Some(fields) = value.as_object_mut() {
                    fields.remove("prompt_cache_key");
                }
            }
            // 書ける場所に入るセッションの一時ディレクトリも、起動ごとに違う。
            assert_eq!(
                without_session_directory(&body.to_string()),
                without_session_directory(&expected.to_string()),
                "{protocol:?}"
            );
            assert!(
                shown
                    .get("url")
                    .and_then(Value::as_str)
                    .is_some_and(|url| url.ends_with(&sent.path)),
                "{shown}"
            );
            let headers = shown
                .get("headers")
                .and_then(Value::as_object)
                .ok_or("headers")?;
            assert!(
                !headers.contains_key("authorization") && !headers.contains_key("x-api-key"),
                "{headers:?}"
            );
            assert_eq!(server.requests()?.len(), 1, "{protocol:?}");
            assert_eq!(
                fs::read_dir(f.root.join("state/benitoiteh/sessions"))?.count(),
                0
            );
        }
        server.shutdown()?;
    }
    Ok(())
}

/// `tmp/benitoiteh-<セッションの ID>` の ID を伏せる。
fn without_session_directory(text: &str) -> String {
    let marker = "tmp/benitoiteh-";
    let mut result = String::new();
    let mut rest = text;
    while let Some(index) = rest.find(marker) {
        let (before, after) = rest.split_at(index.saturating_add(marker.len()));
        result.push_str(before);
        result.push_str("SESSION");
        let end = after
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
            .unwrap_or(after.len());
        rest = after.get(end..).unwrap_or_default();
    }
    result.push_str(rest);
    result
}

// 作成時の関門: `sessions export <ID>` は記録した会話を Markdown で標準出力に書き、誤った ID と
// 余計な引数を使い方の誤りにする（設計書 05-01「sessions」）。
#[test]
fn sessions_export_prints_the_recorded_conversation() -> TestResult {
    let protocol = Protocol::Chat;
    let mut server = MockProvider::start(vec![ResponseScript::sse(protocol.response(
        None,
        "Answer text.",
        false,
    ))])?;
    let f = Fixture::new(protocol, &server)?;
    let output = Running::start(&mut f.command("Question text."))?.finish()?;
    assert_eq!(output.status.code(), Some(0));
    let (directory, _) = f.records()?;
    let id = directory
        .file_name()
        .ok_or("id")?
        .to_string_lossy()
        .into_owned();
    let sessions = |arguments: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_benitoiteh"))
            .arg("sessions")
            .args(arguments)
            .env("HOME", f.root.join("home"))
            .env("XDG_CONFIG_HOME", f.root.join("config"))
            .env("XDG_STATE_HOME", f.root.join("state"))
            .env("TMPDIR", f.root.join("tmp"))
            .output()
    };
    let exported = sessions(&["export", &id])?;
    assert_eq!(exported.status.code(), Some(0));
    let markdown = String::from_utf8(exported.stdout)?;
    assert!(markdown.starts_with(&format!("# benitoiteh session {id}\n")));
    assert!(markdown.contains("## User\n\nQuestion text."), "{markdown}");
    assert!(
        markdown.contains("## Assistant\n\nAnswer text."),
        "{markdown}"
    );
    for arguments in [
        vec!["export"],
        vec!["export", "not-an-id"],
        vec!["export", &id, "extra"],
    ] {
        assert_eq!(
            sessions(&arguments)?.status.code(),
            Some(2),
            "{arguments:?}"
        );
    }
    server.shutdown()?;
    Ok(())
}

// 作成時の関門: `--output-schema` の JSON Schema は、三つの口のそれぞれの形で、道具を呼ぶ番を含む
// 普通の番の要求に付く。読めないファイルと JSON のオブジェクトでないファイルは、何も送らずに起動を
// 止める（設計書 05-01「exec output」）。
#[test]
fn output_schema_reaches_every_turn_in_each_provider_format() -> TestResult {
    let schema = json!({
        "type": "object",
        "properties": {"answer": {"type": "string"}},
        "required": ["answer"],
        "additionalProperties": false
    });
    for protocol in [Protocol::Chat, Protocol::Anthropic, Protocol::Responses] {
        let mut server = MockProvider::start(vec![
            ResponseScript::sse(protocol.response(
                Some(("read", "read", json!({"path":"a.bnt"}))),
                "",
                false,
            )),
            ResponseScript::sse(protocol.response(None, "{\"answer\":\"done\"}", false)),
        ])?;
        let f = Fixture::new(protocol, &server)?;
        let path = f.root.join("schema.json");
        fs::write(&path, serde_json::to_vec(&schema)?)?;
        let mut command = f.command("Answer as JSON.");
        command.arg("--output-schema").arg(&path);
        let output = Running::start(&mut command)?.finish()?;
        assert_eq!(
            output.status.code(),
            Some(0),
            "{protocol:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            std::str::from_utf8(&output.stdout)?.trim(),
            "{\"answer\":\"done\"}"
        );
        let requests = server.requests()?;
        assert_eq!(requests.len(), 2, "{protocol:?}");
        for request in &requests {
            let (pointer, expected) = match protocol {
                Protocol::Chat => (
                    "/response_format",
                    json!({"type":"json_schema","json_schema":{"name":"output","schema":schema,"strict":true}}),
                ),
                Protocol::Responses => (
                    "/text/format",
                    json!({"type":"json_schema","name":"output","schema":schema,"strict":true}),
                ),
                Protocol::Anthropic => (
                    "/output_config/format",
                    json!({"type":"json_schema","schema":schema}),
                ),
            };
            assert_eq!(
                request.body.pointer(pointer),
                Some(&expected),
                "{protocol:?}"
            );
        }
        // Anthropic では、推論の度合いと同じ output_config に並べる。
        if protocol == Protocol::Anthropic {
            assert!(
                requests
                    .iter()
                    .all(|request| request.body.pointer("/output_config/effort").is_some())
            );
        }
        server.shutdown()?;
    }
    let mut server = MockProvider::start(Vec::new())?;
    let f = Fixture::new(Protocol::Chat, &server)?;
    fs::write(f.root.join("list.json"), "[1, 2]")?;
    fs::write(f.root.join("broken.json"), "{")?;
    for name in ["missing.json", "list.json", "broken.json"] {
        let mut command = f.command("Answer as JSON.");
        command.arg("--output-schema").arg(f.root.join(name));
        let output = Running::start(&mut command)?.finish()?;
        assert_ne!(output.status.code(), Some(0), "{name}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("--output-schema"),
            "{name}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    assert!(server.requests()?.is_empty());
    server.shutdown()?;
    Ok(())
}

// 関門: danger-full-access でも .agents の下への書き込みは確認を要し、非対話の exec は
// --allow-agents-write を付けたときだけ許す（設計書 03-03「Writes to .agents」）。
#[test]
fn exec_writes_under_agents_in_danger_full_access_only_with_allow_agents_write() -> TestResult {
    for allowed in [false, true] {
        let protocol = Protocol::Chat;
        let mut server = MockProvider::start(vec![
            ResponseScript::sse(protocol.response(
                Some((
                    "agents",
                    "write",
                    json!({"path":".agents/skills/demo/SKILL.md", "content":"---\nname: demo\ndescription: Demo skill.\n---\nBody\n"}),
                )),
                "",
                false,
            )),
            ResponseScript::sse(protocol.response(None, "Done", false)),
        ])?;
        let f = Fixture::new(protocol, &server)?;
        let mut command = f.command("Write a skill");
        command.args(["--mode", "normal", "--sandbox", "danger-full-access"]);
        if allowed {
            command.arg("--allow-agents-write");
        }
        let output = Running::start(command.arg("--json"))?.finish()?;
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let (_, records) = f.records()?;
        let text = records
            .iter()
            .find(|record| {
                record.get("type") == Some(&json!("tool_result"))
                    && record.get("name") == Some(&json!("write"))
            })
            .and_then(|record| record.pointer("/result/text"))
            .and_then(Value::as_str)
            .ok_or("write result")?;
        let skill = f.root.join("project/.agents/skills/demo/SKILL.md");
        assert_eq!(skill.exists(), allowed, "{text}");
        assert_eq!(text.contains("--allow-agents-write"), !allowed, "{text}");
        server.shutdown()?;
    }
    Ok(())
}
