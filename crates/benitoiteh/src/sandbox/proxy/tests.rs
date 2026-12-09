//! 中継の判断と転送を、本物のソケットと手元の模擬の宛先で確かめる（設計書 03-02「Network relay」）。

use super::*;
use crate::approval::ApprovalAnswer;
use std::error::Error;
use std::sync::mpsc;

type TestResult = Result<(), Box<dyn Error>>;
/// 宛先の待ち受けのポートと、受け取った頭を受ける口。
type Upstream = (u16, mpsc::Receiver<Vec<u8>>);

/// 一回だけ受け付け、受け取った頭を返して、決まった応答を返す宛先。
fn upstream(response: &'static [u8]) -> Result<Upstream, Box<dyn Error>> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let _timeout = stream.set_read_timeout(Some(Duration::from_secs(5)));
            let mut received = Vec::new();
            let mut chunk = [0_u8; 1024];
            while !received.windows(4).any(|window| window == b"\r\n\r\n") {
                match stream.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(count) => received.extend_from_slice(chunk.get(..count).unwrap_or_default()),
                }
            }
            let _sent = sender.send(received);
            let _written = stream.write_all(response);
        }
    });
    Ok((port, receiver))
}

/// 名前を手元の宛先へ向ける門。
fn gate(allowed: &[&str], port: u16, ask: bool) -> NetworkGate {
    NetworkGate::new(allowed.iter().map(|&name| name.to_owned()).collect(), ask).with_upstream(
        Arc::new(move |_, _| Ok(vec![SocketAddr::from(([127, 0, 0, 1], port))])),
        |_| true,
    )
}

fn start(run: &Arc<ProxyRun>) -> Result<(u16, ProxyServer), Box<dyn Error>> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    Ok((port, serve(vec![listener], Arc::clone(run))?))
}

fn exchange(port: u16, request: &str) -> Result<String, Box<dyn Error>> {
    let mut stream = TcpStream::connect(("127.0.0.1", port))?;
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    stream.write_all(request.as_bytes())?;
    stream.shutdown(Shutdown::Write)?;
    let mut response = String::new();
    stream.read_to_string(&mut response)?;
    Ok(response)
}

// 作成時の関門: 許したドメインの CONNECT は中身を覗かずに渡し、平文の HTTP は要求の行と
// ヘッダを直して渡す。宛先は、プロキシの合言葉と接続を保つ指定を受け取らない。
#[test]
fn allowed_domains_tunnel_connect_and_rewrite_plain_http() -> TestResult {
    let (upstream_port, received) = upstream(b"tunneled-reply")?;
    let run = ProxyRun::new(
        Arc::new(gate(&["example.com"], upstream_port, false)),
        "curl".into(),
        PathBuf::from("/project"),
    );
    let (port, _server) = start(&run)?;
    let response = exchange(
        port,
        "CONNECT example.com:443 HTTP/1.1\r\nHost: example.com:443\r\n\r\nGET / HTTP/1.1\r\n\r\n",
    )?;
    assert!(
        response.starts_with("HTTP/1.1 200 Connection Established\r\n\r\n"),
        "{response}"
    );
    assert!(response.ends_with("tunneled-reply"), "{response}");
    assert_eq!(
        received.recv_timeout(Duration::from_secs(5))?,
        b"GET / HTTP/1.1\r\n\r\n"
    );
    let (upstream_port, received) = upstream(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok")?;
    let run = ProxyRun::new(
        Arc::new(gate(&["example.com"], upstream_port, false)),
        "curl".into(),
        PathBuf::from("/project"),
    );
    let (port, _server) = start(&run)?;
    let response = exchange(
        port,
        "GET http://example.com/path?q=1 HTTP/1.1\r\nHost: other.test\r\nProxy-Authorization: Basic x\r\nProxy-Connection: keep-alive\r\nUser-Agent: t\r\n\r\n",
    )?;
    assert!(response.ends_with("\r\n\r\nok"), "{response}");
    assert_eq!(
        String::from_utf8(received.recv_timeout(Duration::from_secs(5))?)?,
        "GET /path?q=1 HTTP/1.1\r\nHost: example.com\r\nUser-Agent: t\r\nConnection: close\r\n\r\n"
    );
    assert!(run.denials().is_empty());
    Ok(())
}

// 作成時の関門: 一覧にないドメインは、尋ねられなければ断り、尋ねたときは答えの範囲
// （このコマンド・このセッション・断る）だけを許す。断った宛先と理由を結果に残す。
#[test]
fn unknown_domains_follow_the_users_answer_and_record_denials() -> TestResult {
    let gate = Arc::new(gate(&[], 9, true));
    let run = ProxyRun::new(
        Arc::clone(&gate),
        "npm install".into(),
        PathBuf::from("/project"),
    );
    let (port, server) = start(&run)?;
    let response = exchange(port, "CONNECT registry.example.com:443 HTTP/1.1\r\n\r\n")?;
    assert!(response.starts_with("HTTP/1.1 403"), "{response}");
    assert!(response.contains(text::NETWORK_NOT_ALLOWED), "{response}");
    assert_eq!(
        run.denials(),
        [text::network_denied(
            "registry.example.com",
            443,
            text::NETWORK_NOT_ALLOWED
        )]
    );
    drop(server);
    let (prompts, requests) = mpsc::channel::<ApprovalPrompt>();
    gate.connect_prompts(prompts);
    // 三つの確認にだけ答える。待ちに期限を付け、取り違えても止まらないようにする。
    let answers = std::thread::spawn(move || {
        let mut seen = Vec::new();
        for outcome in [
            ApprovalOutcome::Approved,
            ApprovalOutcome::ApprovedForSession,
            ApprovalOutcome::Denied,
        ] {
            let Ok(prompt) = requests.recv_timeout(Duration::from_secs(10)) else {
                break;
            };
            seen.push((
                prompt.request.kind,
                prompt.request.facts.domain.clone(),
                prompt.request.facts.command.clone(),
            ));
            let _sent = prompt.reply.send(ApprovalAnswer::new(outcome, None));
        }
        seen
    });
    // 宛先はつながらないが、判断は接続の前に済む。502 は許した印として扱う。
    let first = ProxyRun::new(
        Arc::clone(&gate),
        "npm install".into(),
        PathBuf::from("/project"),
    );
    let (port, server) = start(&first)?;
    for _ in 0..2 {
        let response = exchange(port, "CONNECT once.example.com:443 HTTP/1.1\r\n\r\n")?;
        assert!(!response.starts_with("HTTP/1.1 403"), "{response}");
    }
    let response = exchange(port, "CONNECT session.example.com:443 HTTP/1.1\r\n\r\n")?;
    assert!(!response.starts_with("HTTP/1.1 403"), "{response}");
    drop(server);
    let second = ProxyRun::new(
        Arc::clone(&gate),
        "git fetch".into(),
        PathBuf::from("/project"),
    );
    let (port, server) = start(&second)?;
    // この起動だけに許したドメインは次のコマンドで尋ね直し、断られる。セッションに許したものは尋ねない。
    let response = exchange(port, "CONNECT session.example.com:443 HTTP/1.1\r\n\r\n")?;
    assert!(!response.starts_with("HTTP/1.1 403"), "{response}");
    let response = exchange(port, "CONNECT once.example.com:443 HTTP/1.1\r\n\r\n")?;
    assert!(response.contains(text::NETWORK_USER_DECLINED), "{response}");
    // 同じコマンドの中で断ったドメインは、再試行でも尋ね直さずに断る（答える糸は三つで終わる）。
    let response = exchange(port, "CONNECT once.example.com:443 HTTP/1.1\r\n\r\n")?;
    assert!(response.contains(text::NETWORK_USER_DECLINED), "{response}");
    drop(server);
    let seen = answers.join().map_err(|_| "answers")?;
    assert_eq!(
        seen,
        [
            (
                ApprovalKind::Network,
                Some("once.example.com".into()),
                Some("npm install".into())
            ),
            (
                ApprovalKind::Network,
                Some("session.example.com".into()),
                Some("npm install".into())
            ),
            (
                ApprovalKind::Network,
                Some("once.example.com".into()),
                Some("git fetch".into())
            ),
        ]
    );
    Ok(())
}

// 作成時の関門: 許したドメインでも、私的なアドレスに解決されれば中継しない。IP アドレスの宛先、
// 暗号化の前の https:// の要求、利用者の情報を含む URL も断る。合言葉を求める門は、ない要求を 407 で断る。
#[test]
fn private_addresses_ip_literals_and_missing_tokens_are_refused() -> TestResult {
    let gate = Arc::new(
        NetworkGate::new(
            ["internal.example.com".to_owned()].into_iter().collect(),
            false,
        )
        .with_upstream(
            Arc::new(|_, _| Ok(vec![SocketAddr::from(([10, 0, 0, 5], 443))])),
            crate::tools::address_allowed,
        ),
    );
    let run = ProxyRun::new(Arc::clone(&gate), "curl".into(), PathBuf::from("/project"));
    let (port, _server) = start(&run)?;
    for (request, reason) in [
        (
            "CONNECT internal.example.com:443 HTTP/1.1\r\n\r\n",
            text::NETWORK_PRIVATE_ADDRESS,
        ),
        (
            "CONNECT 93.184.216.34:443 HTTP/1.1\r\n\r\n",
            text::NETWORK_INVALID_HOST,
        ),
        (
            "GET https://internal.example.com/ HTTP/1.1\r\n\r\n",
            text::NETWORK_TLS_WITHOUT_CONNECT,
        ),
        (
            "GET http://u:p@internal.example.com/ HTTP/1.1\r\n\r\n",
            text::NETWORK_CREDENTIALS,
        ),
    ] {
        let response = exchange(port, request)?;
        assert!(
            response.starts_with("HTTP/1.1 403"),
            "{request}: {response}"
        );
        assert!(response.contains(reason), "{request}: {response}");
    }
    let (upstream_port, _received) = upstream(b"secured")?;
    let run = ProxyRun::with_token(
        Arc::new(self::gate(&["example.com"], upstream_port, false)),
        "curl".into(),
        PathBuf::from("/project"),
        "token".into(),
    );
    let (port, _server) = start(&run)?;
    let response = exchange(port, "CONNECT example.com:443 HTTP/1.1\r\n\r\n")?;
    assert!(response.starts_with("HTTP/1.1 407"), "{response}");
    // 合言葉のない要求は、解釈で断る形でも 407 で断り、断った記録（道具の結果に載る文）を残さない。
    let response = exchange(port, "GET https://injected.example/ HTTP/1.1\r\n\r\n")?;
    assert!(response.starts_with("HTTP/1.1 407"), "{response}");
    assert!(run.denials().is_empty(), "{:?}", run.denials());
    let response = exchange(
        port,
        &format!(
            "CONNECT example.com:443 HTTP/1.1\r\nProxy-Authorization: Basic {}\r\n\r\n",
            "YmVuaXRvaXRlaDp0b2tlbg=="
        ),
    )?;
    assert!(response.starts_with("HTTP/1.1 200"), "{response}");
    Ok(())
}

// 作成時の関門: コマンドが終わった後は、答えを待っていた接続も断り、遅れて届いた答えをどの許可にも
// 加えない。終わった後に来た接続は尋ねない（設計書 03-02「Network relay」）。
#[test]
fn finished_runs_drop_pending_confirmations_and_late_answers() -> TestResult {
    let gate = Arc::new(gate(&[], 9, true));
    let (prompts, requests) = mpsc::channel::<ApprovalPrompt>();
    gate.connect_prompts(prompts);
    let run = ProxyRun::new(Arc::clone(&gate), "curl".into(), PathBuf::from("/project"));
    let (port, _server) = start(&run)?;
    let client = std::thread::spawn(move || {
        exchange(port, "CONNECT late.example.com:443 HTTP/1.1\r\n\r\n").map_err(|e| e.to_string())
    });
    let prompt = requests.recv_timeout(Duration::from_secs(10))?;
    run.finish();
    let response = client.join().map_err(|_| "client")??;
    assert!(response.starts_with("HTTP/1.1 403"), "{response}");
    let _late = prompt.reply.send(ApprovalAnswer::new(
        ApprovalOutcome::ApprovedForSession,
        None,
    ));
    let response = exchange(port, "CONNECT late.example.com:443 HTTP/1.1\r\n\r\n")?;
    assert!(response.starts_with("HTTP/1.1 403"), "{response}");
    assert!(requests.try_recv().is_err());
    assert!(
        !gate
            .session
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains("late.example.com")
    );
    Ok(())
}

// 作成時の関門: コマンド終了（finish）の直後に返事チャネルへセッション許可が届く競合でも、
// 終わった呼び出しを拒否し、同じ NetworkGate を使う次の ProxyRun にセッション許可を広げない
// （設計書 03-02「Network relay」、05-03「Network relay and secret input handling」）。
#[test]
fn finish_before_session_approval_answer_never_grants_session_permission() -> TestResult {
    let gate = Arc::new(gate(&[], 9, true));
    let (prompts, requests) = mpsc::channel::<ApprovalPrompt>();
    gate.connect_prompts(prompts);
    let first = ProxyRun::new(Arc::clone(&gate), "curl".into(), PathBuf::from("/project"));
    let (port, server) = start(&first)?;
    let client = std::thread::spawn(move || {
        exchange(port, "CONNECT race.example.com:443 HTTP/1.1\r\n\r\n").map_err(|e| e.to_string())
    });
    let prompt = requests.recv_timeout(Duration::from_secs(10))?;
    // 終了の確定直後に、decide の待ちが終わる前へ ApprovedForSession を届かせる。
    first.finish();
    let _late = prompt.reply.send(ApprovalAnswer::new(
        ApprovalOutcome::ApprovedForSession,
        None,
    ));
    let response = client.join().map_err(|_| "client")??;
    assert!(response.starts_with("HTTP/1.1 403"), "{response}");
    assert!(response.contains(text::NETWORK_NOT_ALLOWED), "{response}");
    drop(server);
    assert!(
        !gate
            .session
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains("race.example.com")
    );
    // 同じ NetworkGate の次のコマンドでも、そのドメインは許可されておらず再び確認になる。
    let second = ProxyRun::new(
        Arc::clone(&gate),
        "git fetch".into(),
        PathBuf::from("/project"),
    );
    let (port, _server) = start(&second)?;
    let next_client = std::thread::spawn(move || {
        exchange(port, "CONNECT race.example.com:443 HTTP/1.1\r\n\r\n").map_err(|e| e.to_string())
    });
    let next_prompt = requests.recv_timeout(Duration::from_secs(10))?;
    assert_eq!(
        next_prompt.request.facts.domain.as_deref(),
        Some("race.example.com")
    );
    next_prompt
        .reply
        .send(ApprovalAnswer::new(ApprovalOutcome::Denied, None))?;
    let next_response = next_client.join().map_err(|_| "next_client")??;
    assert!(next_response.starts_with("HTTP/1.1 403"), "{next_response}");
    assert!(
        next_response.contains(text::NETWORK_USER_DECLINED),
        "{next_response}"
    );
    Ok(())
}

// 作成時の関門: 承認の方針が尋ねることを許さない門は、画面につながっていても尋ねずに断る。
#[test]
fn gates_that_must_not_ask_refuse_without_prompting() -> TestResult {
    let gate = Arc::new(gate(&[], 9, false));
    let (prompts, requests) = mpsc::channel::<ApprovalPrompt>();
    gate.connect_prompts(prompts);
    let run = ProxyRun::new(Arc::clone(&gate), "curl".into(), PathBuf::from("/project"));
    let (port, _server) = start(&run)?;
    let response = exchange(port, "CONNECT unknown.example.com:443 HTTP/1.1\r\n\r\n")?;
    assert!(response.contains(text::NETWORK_NOT_ALLOWED), "{response}");
    assert!(requests.try_recv().is_err());
    Ok(())
}

// 関門: 解決できない名前でも、尋ねる門は名前を解決する前に確認を出す。解決の失敗は、
// 利用者が許した後にだけ記録する（設計書 03-02「Network relay」）。
#[test]
fn asking_gates_prompt_before_resolving_names() -> TestResult {
    let gate = Arc::new(
        NetworkGate::restricted(Default::default(), true, None).with_upstream(
            Arc::new(|_, _| Err(io::Error::other("no such name"))),
            |_| true,
        ),
    );
    let (prompts, requests) = mpsc::channel::<ApprovalPrompt>();
    gate.connect_prompts(prompts);
    let run = ProxyRun::new(
        Arc::clone(&gate),
        "benitoite_run main.bnt".into(),
        PathBuf::from("/project"),
    );
    let (port, _server) = start(&run)?;
    let client = std::thread::spawn(move || {
        exchange(port, "CONNECT delayed.invalid:80 HTTP/1.1\r\n\r\n").map_err(|e| e.to_string())
    });
    let prompt = requests.recv_timeout(Duration::from_secs(10))?;
    assert_eq!(
        prompt.request.facts.domain.as_deref(),
        Some("delayed.invalid")
    );
    prompt
        .reply
        .send(ApprovalAnswer::new(ApprovalOutcome::Approved, None))?;
    let response = client.join().map_err(|_| "client")??;
    assert!(response.starts_with("HTTP/1.1 502"), "{response}");
    assert!(response.contains(text::NETWORK_UNRESOLVED), "{response}");
    assert_eq!(
        run.denials(),
        [text::network_denied(
            "delayed.invalid",
            80,
            text::NETWORK_UNRESOLVED
        )]
    );
    Ok(())
}

/// 名前を手元の宛先へ向ける制限モードの門。
fn restricted_gate(allowed: &[&str], port: u16, ask: bool) -> NetworkGate {
    NetworkGate::restricted(
        allowed.iter().map(|&name| name.to_owned()).collect(),
        ask,
        None,
    )
    .with_upstream(
        Arc::new(move |_, _| Ok(vec![SocketAddr::from(([127, 0, 0, 1], port))])),
        |_| true,
    )
}

// 関門: 制限モードの門は、IP の宛先と正規化できない名前を断り、一覧にない名前と私的な
// アドレスに解ける名前も断る。断った宛先と理由は、制限モードの文で記録する
// （設計書 03-02「Network relay」）。
#[test]
fn restricted_gate_refuses_ip_literals_and_unnamed_names_with_its_own_reasons() -> TestResult {
    let gate = Arc::new(
        NetworkGate::restricted(
            ["allowed.example".to_owned()].into_iter().collect(),
            false,
            None,
        )
        .with_upstream(
            Arc::new(|_, _| Ok(vec![SocketAddr::from(([10, 0, 0, 5], 443))])),
            crate::tools::address_allowed,
        ),
    );
    let run = ProxyRun::new(
        Arc::clone(&gate),
        "benitoite_run main.bnt".into(),
        PathBuf::from("/project"),
    );
    let (port, _server) = start(&run)?;
    for (request, reason) in [
        (
            "CONNECT 192.0.2.1:443 HTTP/1.1\r\n\r\n",
            text::RESTRICTED_NETWORK_IP_NOT_NAMED,
        ),
        (
            "CONNECT [::1]:443 HTTP/1.1\r\n\r\n",
            text::RESTRICTED_NETWORK_IP_NOT_NAMED,
        ),
        (
            "CONNECT localhost:443 HTTP/1.1\r\n\r\n",
            text::RESTRICTED_NETWORK_INVALID_HOST,
        ),
        (
            "CONNECT unknown.example:443 HTTP/1.1\r\n\r\n",
            text::RESTRICTED_NETWORK_NOT_ALLOWED,
        ),
        (
            "CONNECT allowed.example:443 HTTP/1.1\r\n\r\n",
            text::RESTRICTED_NETWORK_PRIVATE_ADDRESS,
        ),
    ] {
        let response = exchange(port, request)?;
        assert!(
            response.starts_with("HTTP/1.1 403"),
            "{request}: {response}"
        );
        assert!(response.contains(reason), "{request}: {response}");
    }
    let denials = run.denials();
    assert!(
        denials.iter().any(|line| line.contains("[::1]:443")
            && line.contains(text::RESTRICTED_NETWORK_IP_NOT_NAMED)),
        "{denials:?}"
    );
    assert!(
        denials
            .iter()
            .any(|line| line.contains("unknown.example:443")
                && line.contains(text::RESTRICTED_NETWORK_NOT_ALLOWED)),
        "{denials:?}"
    );
    Ok(())
}

// 関門: 尋ねる制限モードの門でも、IP の宛先と正規化できない名前は確認を出さずに断る。
// この順が崩れると、対話の利用者が `127.0.0.1` などを一押しで通せてしまう
// （設計書 03-02「Network relay」）。
#[test]
fn restricted_gate_never_asks_about_ip_destinations_or_unnamed_names() -> TestResult {
    let gate = Arc::new(restricted_gate(&[], 9, true));
    let (prompts, requests) = mpsc::channel::<ApprovalPrompt>();
    gate.connect_prompts(prompts);
    let run = ProxyRun::new(
        Arc::clone(&gate),
        "benitoite_run main.bnt".into(),
        PathBuf::from("/project"),
    );
    let (port, _server) = start(&run)?;
    for (request, reason) in [
        (
            "CONNECT 127.0.0.1:443 HTTP/1.1\r\n\r\n",
            text::RESTRICTED_NETWORK_IP_NOT_NAMED,
        ),
        (
            "CONNECT 127.1:443 HTTP/1.1\r\n\r\n",
            text::RESTRICTED_NETWORK_INVALID_HOST,
        ),
        (
            "CONNECT [::ffff:127.0.0.1]:443 HTTP/1.1\r\n\r\n",
            text::RESTRICTED_NETWORK_IP_NOT_NAMED,
        ),
        (
            "CONNECT localhost:443 HTTP/1.1\r\n\r\n",
            text::RESTRICTED_NETWORK_INVALID_HOST,
        ),
    ] {
        let response = exchange(port, request)?;
        assert!(
            response.starts_with("HTTP/1.1 403"),
            "{request}: {response}"
        );
        assert!(response.contains(reason), "{request}: {response}");
    }
    assert!(
        requests.try_recv().is_err(),
        "the restricted gate asked about a destination it must refuse"
    );
    Ok(())
}

// 関門: 制限モードの門でも、一覧にある名前は中継して通し、尋ねるときはスクリプトの
// コマンドと制限モードの要約を示す。通常モードの門は、角括弧の v6 を IP の宛先として
// 記録付きで断る（設計書 03-02「Network relay」）。
#[test]
fn restricted_gate_relays_allowed_names_and_asks_with_the_script_command() -> TestResult {
    let (upstream_port, received) = upstream(b"restricted-reply")?;
    let restricted = Arc::new(restricted_gate(&["allowed.example"], upstream_port, true));
    let (prompts, requests) = mpsc::channel::<ApprovalPrompt>();
    restricted.connect_prompts(prompts);
    let run = ProxyRun::new(
        Arc::clone(&restricted),
        "benitoite_run main.bnt".into(),
        PathBuf::from("/project"),
    );
    let (port, server) = start(&run)?;
    let response = exchange(port, "CONNECT allowed.example:443 HTTP/1.1\r\n\r\n")?;
    assert!(response.starts_with("HTTP/1.1 200"), "{response}");
    assert!(response.ends_with("restricted-reply"), "{response}");
    assert!(requests.try_recv().is_err());
    let asked = std::thread::spawn(move || {
        let prompt = requests.recv_timeout(Duration::from_secs(10));
        assert!(prompt.is_ok(), "the restricted gate did not ask");
        let Ok(prompt) = prompt else { return };
        assert_eq!(prompt.request.kind, ApprovalKind::Network);
        assert_eq!(
            prompt.request.facts.command.as_deref(),
            Some("benitoite_run main.bnt")
        );
        assert!(prompt.request.facts.restricted_network);
        assert_eq!(
            prompt.request.summary,
            text::restricted_network_summary("unknown.example", 443)
        );
        let _sent = prompt
            .reply
            .send(ApprovalAnswer::new(ApprovalOutcome::Denied, None));
    });
    let response = exchange(port, "CONNECT unknown.example:443 HTTP/1.1\r\n\r\n")?;
    assert!(response.starts_with("HTTP/1.1 403"), "{response}");
    assert!(response.contains(text::NETWORK_USER_DECLINED), "{response}");
    asked.join().map_err(|_| "asked")?;
    drop(server);
    let _received = received.recv_timeout(Duration::from_secs(5))?;

    let normal = Arc::new(gate(&["example.com"], upstream_port, false));
    let normal_run = ProxyRun::new(normal, "curl".into(), PathBuf::from("/project"));
    let (normal_port, _normal_server) = start(&normal_run)?;
    let response = exchange(normal_port, "CONNECT [::1]:443 HTTP/1.1\r\n\r\n")?;
    assert!(response.starts_with("HTTP/1.1 403"), "{response}");
    assert!(response.contains(text::NETWORK_INVALID_HOST), "{response}");
    assert_eq!(
        normal_run.denials(),
        [text::network_denied("::1", 443, text::NETWORK_INVALID_HOST)]
    );
    Ok(())
}

// 関門: 宛先の正規化と名指しの被覆を、ポート・名前の大小文字と末尾の点・ラベル・IPv4・
// IPv6 の各行で固定する。v4 を写した v6 は v6 として扱い、v4 の原子には覆われない
// （設計書 03-02「Network relay」）。
#[test]
fn named_destinations_normalize_names_ports_and_ip_families() -> TestResult {
    use crate::benitoite::bounds::{
        Family, HostIpKind, HostNameKind, Ports, Scope, ip_host, name_host,
    };
    let endpoint = |host: &str, port: u16| destination_scope(host, port);
    let name = |kind, host: &str, port: u16| {
        name_host(kind, host).map(|host| Scope::Endpoint {
            host,
            ports: Ports {
                minimum: port,
                maximum: port,
            },
        })
    };
    let ip = |kind, family, address: &str, prefix, port: u16| {
        ip_host(kind, family, address, prefix).map(|host| Scope::Endpoint {
            host,
            ports: Ports {
                minimum: port,
                maximum: port,
            },
        })
    };

    // 名前は小文字にし、末尾の点を一つ除き、ポートは一点の閉区間で比べる。
    let exact = name(HostNameKind::Exact, "api.example.com", 443).ok_or("exact")?;
    assert!(exact.covers(&endpoint("API.Example.COM.", 443).ok_or("upper")?));
    assert!(!exact.covers(&endpoint("API.Example.COM.", 444).ok_or("port")?));
    assert!(!exact.covers(&endpoint("a.b.example.com", 443).ok_or("depth")?));
    assert!(
        name(HostNameKind::Exact, "localhost", 80)
            .ok_or("localhost")?
            .covers(&endpoint("LOCALHOST.", 80).ok_or("local")?)
    );
    // ラベルは ASCII の小文字・数字・- だけを比べる。
    assert!(destination_scope("a_b.example", 80).is_none());
    assert!(destination_scope("a..example", 80).is_none());
    assert!(destination_scope("fe80::1%25en0", 80).is_none());
    // 一つのラベルの名前（localhost）は名前として比べるが、最後のラベルが数字だけか
    // `0x` で始まる名前は、OS が IPv4 の別表記として読むので名前として比べない。
    for numeric in [
        "127.1",
        "10.1",
        "192.168.1",
        "2130706433",
        "0x7f000001",
        "0x7f.0.0.1",
        "foo.0x10",
    ] {
        assert!(
            destination_scope(numeric, 80).is_none(),
            "{numeric} must not be a name destination"
        );
    }
    // 一段と一段以上の名前の範囲。
    let one = name(HostNameKind::One, "example.com", 443).ok_or("one")?;
    assert!(one.covers(&endpoint("a.example.com", 443).ok_or("below")?));
    assert!(!one.covers(&endpoint("example.com", 443).ok_or("stem")?));
    assert!(!one.covers(&endpoint("a.b.example.com", 443).ok_or("deep")?));
    let many = name(HostNameKind::Many, "example.com", 443).ok_or("many")?;
    assert!(many.covers(&endpoint("a.example.com", 443).ok_or("below many")?));
    assert!(many.covers(&endpoint("a.b.example.com", 443).ok_or("deep many")?));
    assert!(!many.covers(&endpoint("example.com", 443).ok_or("stem many")?));

    // IPv4 の完全一致と CIDR。`Ipv4Addr` が読めない形は名前として比べない。
    let v4 = ip(HostIpKind::Exact, Family::V4, "127.0.0.1", None, 80).ok_or("v4")?;
    assert!(v4.covers(&endpoint("127.0.0.1", 80).ok_or("v4 target")?));
    assert!(!v4.covers(&endpoint("127.0.0.2", 80).ok_or("v4 other")?));
    let cidr = ip(HostIpKind::Cidr, Family::V4, "192.0.2.0", Some(24), 80).ok_or("cidr")?;
    assert!(cidr.covers(&endpoint("192.0.2.1", 80).ok_or("cidr inside")?));
    assert!(!cidr.covers(&endpoint("192.0.3.1", 80).ok_or("cidr outside")?));

    // IPv6 は書き方によらず値で比べる。v4 を写した v6 は v6 のままで、v4 の原子に覆われない。
    let loopback = ip(HostIpKind::Exact, Family::V6, "::1", None, 443).ok_or("v6")?;
    assert!(loopback.covers(&endpoint("0:0:0:0:0:0:0:1", 443).ok_or("v6 long")?));
    assert!(!loopback.covers(&endpoint("::2", 443).ok_or("v6 other")?));
    let mapped =
        ip(HostIpKind::Exact, Family::V6, "::ffff:127.0.0.1", None, 443).ok_or("mapped")?;
    assert!(mapped.covers(&endpoint("::ffff:127.0.0.1", 443).ok_or("mapped target")?));
    assert!(!mapped.covers(&endpoint("127.0.0.1", 443).ok_or("mapped v4")?));
    assert!(
        !ip(HostIpKind::Exact, Family::V4, "127.0.0.1", None, 443)
            .ok_or("v4 mapped")?
            .covers(&endpoint("::ffff:127.0.0.1", 443).ok_or("mapped target 2")?)
    );
    Ok(())
}

/// 一つの接続を受けたら、読まずに決まった応答を書く宛先。名指しの IP は中継が直につなぐ。
fn eager_destination(response: &'static [u8]) -> Result<u16, Box<dyn Error>> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    std::thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let _written = stream.write_all(response);
        }
    });
    Ok(port)
}

/// IPv6 のループバックで、一つの接続を受けたら決まった応答を書く宛先。
fn eager_ipv6_destination(response: &'static [u8]) -> Result<u16, Box<dyn Error>> {
    let listener = TcpListener::bind("[::1]:0")?;
    let port = listener.local_addr()?.port();
    std::thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let _written = stream.write_all(response);
        }
    });
    Ok(port)
}

// 関門: 名指しの原子が覆う名前と IP の宛先は、尋ねずに通し、名前が私的なアドレスに解けても
// 断らない。ポートが区間の外なら門の規則へ回る（設計書 03-02「Network relay」）。
#[test]
fn named_atoms_pass_private_names_and_ip_destinations_without_asking() -> TestResult {
    use crate::benitoite::bounds::{HostNameKind, Ports, Scope, name_host};
    let named = |host: &str, port: u16| {
        name_host(HostNameKind::Exact, host).map(|host| Scope::Endpoint {
            host,
            ports: Ports {
                minimum: port,
                maximum: port,
            },
        })
    };

    // 名前は私的なアドレスに解けるが、名指しなので断らず、解決した先へつなぐ。
    let upstream_port = eager_destination(b"named-reply")?;
    let gate = Arc::new(
        NetworkGate::restricted(Default::default(), true, None).with_upstream(
            Arc::new(move |_, _| Ok(vec![SocketAddr::from(([127, 0, 0, 1], upstream_port))])),
            |_| false,
        ),
    );
    let (prompts, requests) = mpsc::channel::<ApprovalPrompt>();
    gate.connect_prompts(prompts);
    let run = ProxyRun::with_named(
        Arc::clone(&gate),
        "benitoite_run main.bnt".into(),
        PathBuf::from("/project"),
        vec![named("internal.example", 443).ok_or("internal.example")?],
    );
    let (port, _server) = start(&run)?;
    let response = exchange(port, "CONNECT internal.example:443 HTTP/1.1\r\n\r\n")?;
    assert!(response.starts_with("HTTP/1.1 200"), "{response}");
    assert!(response.ends_with("named-reply"), "{response}");
    assert!(requests.try_recv().is_err(), "the named name was asked");
    assert!(run.denials().is_empty(), "{:?}", run.denials());

    // 名指しの IP も尋ねずに、そのアドレスへ直につなぐ。
    let destination = eager_destination(b"named-ip-reply")?;
    let ip = crate::benitoite::bounds::ip_host(
        crate::benitoite::bounds::HostIpKind::Exact,
        crate::benitoite::bounds::Family::V4,
        "127.0.0.1",
        None,
    )
    .map(|host| Scope::Endpoint {
        host,
        ports: Ports {
            minimum: destination,
            maximum: destination,
        },
    })
    .ok_or("127.0.0.1")?;
    let run = ProxyRun::with_named(
        Arc::clone(&gate),
        "benitoite_run main.bnt".into(),
        PathBuf::from("/project"),
        vec![ip],
    );
    let (port, _server) = start(&run)?;
    let response = exchange(
        port,
        &format!("CONNECT 127.0.0.1:{destination} HTTP/1.1\r\n\r\n"),
    )?;
    assert!(response.starts_with("HTTP/1.1 200"), "{response}");
    assert!(response.ends_with("named-ip-reply"), "{response}");
    assert!(requests.try_recv().is_err(), "the named IP was asked");
    assert!(run.denials().is_empty(), "{:?}", run.denials());

    // ポートが原子の区間の外なら、名指しにしない。名前は門の規則（尋ねない門）で断る。
    let closed = Arc::new(
        NetworkGate::restricted(Default::default(), false, None).with_upstream(
            Arc::new(|_, _| Ok(vec![SocketAddr::from(([127, 0, 0, 1], 9))])),
            |_| true,
        ),
    );
    let run = ProxyRun::with_named(
        closed,
        "benitoite_run main.bnt".into(),
        PathBuf::from("/project"),
        vec![named("internal.example", 443).ok_or("internal.example")?],
    );
    let (port, _server) = start(&run)?;
    let response = exchange(port, "CONNECT internal.example:444 HTTP/1.1\r\n\r\n")?;
    assert!(response.starts_with("HTTP/1.1 403"), "{response}");
    assert!(
        response.contains(text::RESTRICTED_NETWORK_NOT_ALLOWED),
        "{response}"
    );
    Ok(())
}

// 関門: 数字だけの最後のラベルを持つ名前は、名指しの範囲が覆う形でも名指しにせず、
// 一覧や確認へ回さずに断る。利用者が `*.1:80` を確認しても、`127.1` などは尋ねずに通らない
// （設計書 03-02「Network relay」）。
#[test]
fn named_ranges_do_not_cover_numeric_last_labels() -> TestResult {
    use crate::benitoite::bounds::{HostNameKind, Ports, Scope, name_host};
    let named = |kind, host: &str| {
        name_host(kind, host).map(|host| Scope::Endpoint {
            host,
            ports: Ports {
                minimum: 80,
                maximum: 80,
            },
        })
    };
    let named = vec![
        named(HostNameKind::One, "1").ok_or("one label below 1")?,
        named(HostNameKind::Many, "1").ok_or("many labels below 1")?,
        named(HostNameKind::Exact, "2130706433").ok_or("decimal number")?,
        named(HostNameKind::Exact, "0x7f000001").ok_or("hexadecimal number")?,
        named(HostNameKind::Exact, "foo.0x10").ok_or("hexadecimal label")?,
    ];
    let (prompts, requests) = mpsc::channel::<ApprovalPrompt>();
    let gate = Arc::new(NetworkGate::restricted(Default::default(), true, None));
    gate.connect_prompts(prompts);
    let run = ProxyRun::with_named(
        gate,
        "benitoite_run main.bnt".into(),
        PathBuf::from("/project"),
        named,
    );
    let (port, _server) = start(&run)?;
    for host in [
        "127.1",
        "10.1",
        "192.168.1",
        "2130706433",
        "0x7f000001",
        "foo.0x10",
    ] {
        let response = exchange(port, &format!("CONNECT {host}:80 HTTP/1.1\r\n\r\n"))?;
        assert!(response.starts_with("HTTP/1.1 403"), "{host}: {response}");
        assert!(
            response.contains(text::RESTRICTED_NETWORK_INVALID_HOST),
            "{host}: {response}"
        );
    }
    assert!(requests.try_recv().is_err(), "a numeric name was asked");
    Ok(())
}

// 関門: 名指しの v6 の原子は、角括弧の `CONNECT [::1]:<口>` を尋ねずに通し、中継がその
// アドレスへ直につなぐ（設計書 03-02「Network relay」）。
#[test]
fn named_ipv6_destination_passes_without_asking() -> TestResult {
    use crate::benitoite::bounds::{Family, HostIpKind, Ports, Scope, ip_host};
    let destination = eager_ipv6_destination(b"named-v6-reply")?;
    let atom = ip_host(HostIpKind::Exact, Family::V6, "::1", None)
        .map(|host| Scope::Endpoint {
            host,
            ports: Ports {
                minimum: destination,
                maximum: destination,
            },
        })
        .ok_or("::1")?;
    let (prompts, requests) = mpsc::channel::<ApprovalPrompt>();
    let gate = Arc::new(NetworkGate::restricted(Default::default(), true, None));
    gate.connect_prompts(prompts);
    let run = ProxyRun::with_named(
        gate,
        "benitoite_run main.bnt".into(),
        PathBuf::from("/project"),
        vec![atom],
    );
    let (port, _server) = start(&run)?;
    let response = exchange(
        port,
        &format!("CONNECT [::1]:{destination} HTTP/1.1\r\n\r\n"),
    )?;
    assert!(response.starts_with("HTTP/1.1 200"), "{response}");
    assert!(response.ends_with("named-v6-reply"), "{response}");
    assert!(requests.try_recv().is_err(), "the named IPv6 was asked");
    assert!(run.denials().is_empty(), "{:?}", run.denials());
    Ok(())
}

// 関門: 評価の例外の口は、IPv4 の `127.0.0.1` の指定のポートだけを、名指しなしで通す。
// `localhost`、`[::1]`、ほかのポートには効かない（設計書 03-02「Network relay」）。
#[test]
fn loopback_exception_passes_only_the_configured_ipv4_address_and_port() -> TestResult {
    let destination = eager_destination(b"loopback-reply")?;
    let gate = Arc::new(
        NetworkGate::restricted(Default::default(), false, Some(destination)).with_upstream(
            Arc::new(|_, _| Ok(vec![SocketAddr::from(([127, 0, 0, 1], 9))])),
            |_| true,
        ),
    );
    let run = ProxyRun::new(
        Arc::clone(&gate),
        "benitoite_run main.bnt".into(),
        PathBuf::from("/project"),
    );
    let (port, _server) = start(&run)?;
    let response = exchange(
        port,
        &format!("CONNECT 127.0.0.1:{destination} HTTP/1.1\r\n\r\n"),
    )?;
    assert!(response.starts_with("HTTP/1.1 200"), "{response}");
    assert!(response.ends_with("loopback-reply"), "{response}");
    assert!(run.denials().is_empty(), "{:?}", run.denials());

    // 例外の口とは違うポートを、実際に待ち受けを立てて得る。`saturating_add` では、
    // 宛先が 65535 のときに同じポートになる（設計書 07-01「Ownership boundaries」）。
    let other = TcpListener::bind("127.0.0.1:0")?;
    let other_port = other.local_addr()?.port();
    assert_ne!(other_port, destination);

    for (request, reason) in [
        (
            format!("CONNECT 127.0.0.1:{other_port} HTTP/1.1\r\n\r\n"),
            text::RESTRICTED_NETWORK_IP_NOT_NAMED,
        ),
        (
            format!("CONNECT localhost:{destination} HTTP/1.1\r\n\r\n"),
            text::RESTRICTED_NETWORK_INVALID_HOST,
        ),
        (
            format!("CONNECT [::1]:{destination} HTTP/1.1\r\n\r\n"),
            text::RESTRICTED_NETWORK_IP_NOT_NAMED,
        ),
    ] {
        let response = exchange(port, &request)?;
        assert!(
            response.starts_with("HTTP/1.1 403"),
            "{request}: {response}"
        );
        assert!(response.contains(reason), "{request}: {response}");
    }
    // 例外の口がない門では、同じ宛先も名指しの IP として断る。
    let run = ProxyRun::new(
        Arc::new(
            NetworkGate::restricted(Default::default(), false, None).with_upstream(
                Arc::new(|_, _| Ok(vec![SocketAddr::from(([127, 0, 0, 1], 9))])),
                |_| true,
            ),
        ),
        "benitoite_run main.bnt".into(),
        PathBuf::from("/project"),
    );
    let (port, _server) = start(&run)?;
    let response = exchange(
        port,
        &format!("CONNECT 127.0.0.1:{destination} HTTP/1.1\r\n\r\n"),
    )?;
    assert!(response.starts_with("HTTP/1.1 403"), "{response}");
    assert!(
        response.contains(text::RESTRICTED_NETWORK_IP_NOT_NAMED),
        "{response}"
    );
    Ok(())
}
// 関門: 子の環境には六つのプロキシの変数を同じ URL で入れ、受け継いだ例外の変数を除く
// （設計書 03-02「Network relay」）。
#[test]
fn proxy_environment_sets_six_variables_and_removes_the_exceptions() {
    let mut env = std::collections::BTreeMap::new();
    env.insert("NO_PROXY".into(), "localhost".into());
    env.insert("no_proxy".into(), "localhost".into());
    env.insert("KEEP".into(), "value".into());
    set_proxy_environment(&mut env, "http://127.0.0.1:3128");
    for name in [
        "HTTP_PROXY",
        "HTTPS_PROXY",
        "ALL_PROXY",
        "http_proxy",
        "https_proxy",
        "all_proxy",
    ] {
        assert_eq!(
            env.get(std::ffi::OsStr::new(name)),
            Some(&std::ffi::OsString::from("http://127.0.0.1:3128")),
            "{name}"
        );
    }
    assert!(!env.contains_key(std::ffi::OsStr::new("NO_PROXY")));
    assert!(!env.contains_key(std::ffi::OsStr::new("no_proxy")));
    assert_eq!(
        env.get(std::ffi::OsStr::new("KEEP")),
        Some(&std::ffi::OsString::from("value"))
    );
}
