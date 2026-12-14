//! The hook side of approvals: `rd-ai-provider hook claude-code ...` is what Claude Code runs before a tool call.
//! It forwards the call to the local agent (`POST /api/hooks/<plugin>/permission`), waits for the answer from the
//! panel and prints Claude Code's hook output. When the agent is not running or has no panel to ask, it prints
//! nothing, so Claude Code asks in its own terminal as usual.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::PathBuf;
use std::time::Duration;

use serde_json::{json, Value};

/// Longer than the agent's approval timeout (60 s) so the agent always answers first.
pub const WAIT: Duration = Duration::from_secs(125);

#[derive(Debug, Default, PartialEq, Eq)]
pub struct HookArgs {
    pub port: u16,
    pub token_file: PathBuf,
}

pub fn parse_args(args: &[String]) -> HookArgs {
    let mut out = HookArgs {
        port: 47600,
        token_file: PathBuf::new(),
    };
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--port" => {
                if let Some(p) = it.next().and_then(|p| p.parse().ok()) {
                    out.port = p;
                }
            }
            "--token-file" => {
                if let Some(p) = it.next() {
                    out.token_file = PathBuf::from(p);
                }
            }
            _ => {}
        }
    }
    out
}

/// Minimal HTTP/1.1 POST to the loopback agent. Returns the status and the body.
pub fn post_json(
    port: u16,
    path: &str,
    token: &str,
    body: &str,
    timeout: Duration,
) -> std::io::Result<(u16, String)> {
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_secs(3))?;
    s.set_read_timeout(Some(timeout))?;
    s.set_write_timeout(Some(Duration::from_secs(5)))?;
    let req = format!(
        "POST {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    s.write_all(req.as_bytes())?;
    let mut raw = Vec::new();
    s.read_to_end(&mut raw)?;
    let text = String::from_utf8_lossy(&raw);
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let status = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|c| c.parse().ok())
        .ok_or_else(|| std::io::Error::other("bad HTTP answer"))?;
    Ok((status, body.to_string()))
}

/// What Claude Code expects from a `PreToolUse` hook. `None` means "no opinion".
pub fn claude_output(decision: &str, reason: &str) -> Option<String> {
    let d = match decision {
        "allow" | "deny" => decision,
        _ => return None,
    };
    Some(
        json!({"hookSpecificOutput": {
            "hookEventName": "PreToolUse",
            "permissionDecision": d,
            "permissionDecisionReason": reason,
        }})
        .to_string(),
    )
}

/// Body for the agent from Claude Code's hook input.
pub fn agent_request(hook_input: &Value) -> Value {
    json!({
        "tool": hook_input.get("tool_name").and_then(Value::as_str).unwrap_or("tool"),
        "input": hook_input.get("tool_input").cloned().unwrap_or(Value::Null),
        "session": hook_input.get("session_id").and_then(Value::as_str),
    })
}

/// Run the hook. `stdin_text` is what Claude Code sent. Returns the text to print, if any.
pub fn run_claude(args: &HookArgs, stdin_text: &str, wait: Duration) -> Option<String> {
    let input: Value = serde_json::from_str(stdin_text).ok()?;
    if input
        .get("hook_event_name")
        .and_then(Value::as_str)
        .is_some_and(|e| e != "PreToolUse")
    {
        return None;
    }
    let token = std::fs::read_to_string(&args.token_file).ok()?;
    let body = agent_request(&input).to_string();
    let (status, resp) = post_json(
        args.port,
        "/api/hooks/ai-claude-code/permission",
        token.trim(),
        &body,
        wait,
    )
    .ok()?;
    if status != 200 {
        return None;
    }
    let v: Value = serde_json::from_str(&resp).ok()?;
    claude_output(
        v.get("decision").and_then(Value::as_str).unwrap_or("ask"),
        v.get("reason").and_then(Value::as_str).unwrap_or_default(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    fn fake_agent(
        answer: &'static str,
        status: &'static str,
    ) -> (u16, std::thread::JoinHandle<String>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let h = std::thread::spawn(move || {
            let (mut c, _) = l.accept().unwrap();
            let mut buf = [0u8; 4096];
            let n = c.read(&mut buf).unwrap();
            let req = String::from_utf8_lossy(&buf[..n]).into_owned();
            let resp = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}",
                answer.len()
            );
            c.write_all(resp.as_bytes()).unwrap();
            req
        });
        (port, h)
    }

    #[test]
    fn allow_roundtrip_sends_token_and_tool() {
        let (port, h) = fake_agent(
            r#"{"decision":"allow","reason":"allowed on the panel"}"#,
            "200 OK",
        );
        let d = tempfile::tempdir().unwrap();
        let tf = d.path().join("local-token");
        std::fs::write(&tf, "tok123\n").unwrap();
        let out = run_claude(
            &HookArgs { port, token_file: tf },
            r#"{"hook_event_name":"PreToolUse","tool_name":"Bash","tool_input":{"command":"ls"},"session_id":"s1"}"#,
            Duration::from_secs(5),
        )
        .unwrap();
        let v: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(v["hookSpecificOutput"]["permissionDecision"], "allow");
        let req = h.join().unwrap();
        assert!(req.starts_with("POST /api/hooks/ai-claude-code/permission"));
        assert!(req.contains("Authorization: Bearer tok123"));
        assert!(req.contains(r#""tool":"Bash""#));
    }

    #[test]
    fn ask_error_and_unreachable_agent_print_nothing() {
        let (port, h) = fake_agent(r#"{"decision":"ask","reason":"no panel"}"#, "200 OK");
        let d = tempfile::tempdir().unwrap();
        let tf = d.path().join("t");
        std::fs::write(&tf, "x").unwrap();
        let a = HookArgs {
            port,
            token_file: tf.clone(),
        };
        let input = r#"{"tool_name":"Bash","tool_input":{}}"#;
        assert_eq!(run_claude(&a, input, Duration::from_secs(5)), None);
        h.join().unwrap();
        let (port, h) = fake_agent("{}", "500 Internal Server Error");
        assert_eq!(
            run_claude(
                &HookArgs {
                    port,
                    token_file: tf.clone()
                },
                input,
                Duration::from_secs(5)
            ),
            None
        );
        h.join().unwrap();
        // nothing listens on port 1
        assert_eq!(
            run_claude(
                &HookArgs {
                    port: 1,
                    token_file: tf
                },
                input,
                Duration::from_secs(1)
            ),
            None
        );
    }

    #[test]
    fn deny_output_and_other_events_and_args() {
        assert!(claude_output("deny", "x").unwrap().contains("\"deny\""));
        assert_eq!(claude_output("ask", ""), None);
        let a = parse_args(&[
            "hook".into(),
            "--port".into(),
            "47691".into(),
            "--token-file".into(),
            "C:\\t".into(),
        ]);
        assert_eq!(
            a,
            HookArgs {
                port: 47691,
                token_file: PathBuf::from("C:\\t")
            }
        );
        assert_eq!(
            run_claude(
                &a,
                r#"{"hook_event_name":"PostToolUse"}"#,
                Duration::from_secs(1)
            ),
            None
        );
    }
}
