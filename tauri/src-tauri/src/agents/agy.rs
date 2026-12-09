//! `agy` (Antigravity CLI). Verified live with 1.5.27:
//! `agy --output-format json --json-schema <file> --add-dir <dir> --sandbox -p=<prompt>`.
//! `-p` takes its value (stdin is ignored), so the full prompt lives in `prompt.md` and the
//! argument is a short fixed pointer, which also keeps Windows under its command-line limit.
//! The envelope carries `status`, `response`, `structured_output`, and `usage`.

use std::path::PathBuf;

use serde_json::Value;

use crate::agents::analysis::extract_json;
use crate::agents::runner::{exit_detail, int_at, Invocation, Parsed, RawOutput, Usage};
use crate::agents::staging::{StagedContext, SCHEMA_FILE};
use crate::agents::{AgentId, AgentInfo, AgentSpec};
use crate::mcp::register::McpTarget;

pub static SPEC: AgentSpec = AgentSpec {
    id: AgentId::Agy,
    label: "Antigravity (agy)",
    binaries: &["agy"],
    help_args: &["--help"],
    feature_flags: &["--json-schema", "--sandbox", "--disable-slash-commands", "--add-dir"],
    supports_video: true,
    verified: true,
    model_presets: &[("", "Bawaan agy")],
    gui: Some(McpTarget::Antigravity),
    install_hint: "Pasang Antigravity CLI (agy), lalu jalankan `agy` sekali di terminal untuk masuk.",
    login_hint: "agy terpasang tapi belum terlihat masuk. Jalankan `agy` di terminal, lalu masuk.",
};

pub fn pointer(ctx: &StagedContext, repair: bool) -> String {
    let mut p = String::from(
        "Ikuti instruksi di prompt.md di folder kerja ini. Gunakan hanya file di folder ini dan jangan mengubah file apa pun.",
    );
    if ctx.has_video {
        p.push_str(" Video ada di proxy.mp4.");
    }
    if repair {
        p.push_str(" Baca juga repair.md: jawaban sebelumnya perlu diperbaiki.");
    }
    p
}

pub fn invocation(bin: PathBuf, agent: &AgentInfo, model: Option<&str>, ctx: &StagedContext, repair: Option<&str>) -> Invocation {
    let mut args: Vec<String> = vec!["--output-format".into(), "json".into()];
    if agent.has("--json-schema") {
        args.push("--json-schema".into());
        args.push(ctx.file(SCHEMA_FILE).to_string_lossy().into_owned());
    }
    if agent.has("--add-dir") {
        args.push("--add-dir".into());
        args.push(ctx.dir.to_string_lossy().into_owned());
    }
    for flag in ["--sandbox", "--disable-slash-commands"] {
        if agent.has(flag) {
            args.push(flag.into());
        }
    }
    if let Some(m) = model {
        args.extend(["--model".into(), m.into()]);
    }
    // Must be the `=` form: a bare `-p` swallows the next flag as its prompt.
    args.push(format!("-p={}", pointer(ctx, repair.is_some())));
    Invocation { program: bin, args, stdin: None, cwd: ctx.dir.clone(), output_file: None }
}

pub fn parse(out: &RawOutput) -> Result<Parsed, String> {
    let envelope: Value = serde_json::from_str(out.stdout.trim()).map_err(|_| exit_detail(out))?;
    let text = envelope.get("response").and_then(Value::as_str).unwrap_or("").to_string();
    let status = envelope.get("status").and_then(Value::as_str).unwrap_or("");
    if !status.is_empty() && !status.eq_ignore_ascii_case("SUCCESS") {
        let detail = envelope.get("error").map(|e| e.to_string()).unwrap_or_else(|| text.clone());
        return Err(format!("status {status}: {detail}"));
    }
    let usage = Usage {
        input_tokens: int_at(&envelope, &["usage", "input_tokens"]),
        output_tokens: int_at(&envelope, &["usage", "output_tokens"]),
        cost_usd: None,
    };
    let value = envelope
        .get("structured_output")
        .filter(|v| v.is_object())
        .cloned()
        .or_else(|| extract_json(&text));
    Ok(Parsed { value, text, usage })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::AgentStatus;

    fn info() -> AgentInfo {
        AgentInfo {
            id: AgentId::Agy,
            label: "Antigravity (agy)",
            status: AgentStatus::Ready,
            cli_path: Some("/bin/agy".into()),
            version: None,
            logged_in: true,
            supports_video: true,
            verified: true,
            models: vec![],
            features: SPEC.feature_flags.iter().map(|s| s.to_string()).collect(),
            gui: None,
            hint: None,
        }
    }

    #[test]
    fn prompt_is_a_short_pointer_in_equals_form() {
        let ctx = StagedContext {
            dir: "/jobs/x/ai_input".into(),
            prompt: "x".repeat(50_000),
            has_transcript: true,
            frames: vec![],
            has_video: true,
            duration: 10.0,
        };
        let inv = invocation("/bin/agy".into(), &info(), Some("gemini-4-hydrogen-low"), &ctx, None);
        let last = inv.args.last().unwrap();
        assert!(last.starts_with("-p=") && last.contains("prompt.md") && last.contains("proxy.mp4"));
        assert!(last.len() < 400);
        let a = inv.args.join(" ");
        assert!(a.contains("--json-schema /jobs/x/ai_input/schema.json") || a.contains("schema.json"));
        assert!(a.contains("--sandbox") && a.contains("--model gemini-4-hydrogen-low"));
        assert!(inv.stdin.is_none());
        let fix = invocation("/bin/agy".into(), &info(), None, &ctx, Some("r"));
        assert!(fix.args.last().unwrap().contains("repair.md"));
    }

    #[test]
    fn parses_live_envelope() {
        let ok = r#"{"conversation_id":"c","status":"SUCCESS","response":"{}","structured_output":{"clips":[],"summary":"S"},"usage":{"input_tokens":16943,"output_tokens":662}}"#;
        let p = parse(&RawOutput { code: Some(0), stdout: ok.into(), stderr: String::new(), output_file: None }).unwrap();
        assert_eq!(p.value.unwrap()["summary"], "S");
        assert_eq!(p.usage.input_tokens, Some(16943));
        let failed = r#"{"status":"ERROR","response":"quota exceeded"}"#;
        assert!(parse(&RawOutput { code: Some(1), stdout: failed.into(), stderr: String::new(), output_file: None })
            .unwrap_err()
            .contains("quota"));
        let usage_err = parse(&RawOutput { code: Some(2), stdout: String::new(), stderr: "Error: -p took".into(), output_file: None });
        assert!(usage_err.unwrap_err().contains("-p took"));
    }
}
