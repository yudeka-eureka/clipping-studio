//! `gemini` (Gemini CLI). NOT verified against a real install (none on the build machine):
//! `gemini -p "<@file pointer>" --output-format json`, cwd = `ai_input/`, so `@relative` file
//! includes resolve inside the staged folder. The JSON envelope carries `response` and `stats`.

use std::path::PathBuf;

use serde_json::Value;

use crate::agents::analysis::extract_json;
use crate::agents::runner::{exit_detail, Invocation, Parsed, RawOutput, Usage};
use crate::agents::staging::{StagedContext, PROXY_FILE, TRANSCRIPT_FILE};
use crate::agents::{AgentId, AgentInfo, AgentSpec};

pub static SPEC: AgentSpec = AgentSpec {
    id: AgentId::Gemini,
    label: "Gemini CLI",
    binaries: &["gemini"],
    help_args: &["--help"],
    feature_flags: &["--output-format"],
    supports_video: true,
    verified: false,
    model_presets: &[("", "Bawaan Gemini CLI")],
    gui: None,
    install_hint: "Pasang Gemini CLI, lalu jalankan `gemini` sekali di terminal untuk masuk.",
    login_hint: "Gemini CLI terpasang tapi belum terlihat masuk. Jalankan `gemini` di terminal, lalu masuk.",
};

pub fn invocation(bin: PathBuf, agent: &AgentInfo, model: Option<&str>, ctx: &StagedContext, repair: Option<&str>) -> Invocation {
    let mut includes = vec!["@prompt.md".to_string()];
    if ctx.has_transcript {
        includes.push(format!("@{TRANSCRIPT_FILE}"));
    }
    if ctx.has_video {
        includes.push(format!("@{PROXY_FILE}"));
    } else if !ctx.frames.is_empty() {
        includes.push("@frames/".into());
    }
    if repair.is_some() {
        includes.push("@repair.md".into());
    }
    let pointer = format!("{} Ikuti instruksi di prompt.md dan jawab hanya dengan JSON.", includes.join(" "));
    let mut args: Vec<String> = vec!["-p".into(), pointer];
    if agent.has("--output-format") {
        args.extend(["--output-format".into(), "json".into()]);
    }
    if let Some(m) = model {
        args.extend(["--model".into(), m.into()]);
    }
    Invocation { program: bin, args, stdin: None, cwd: ctx.dir.clone(), output_file: None }
}

pub fn parse(out: &RawOutput) -> Result<Parsed, String> {
    let raw = out.stdout.trim();
    let (text, usage) = match serde_json::from_str::<Value>(raw) {
        Ok(envelope) if envelope.get("response").is_some() || envelope.get("error").is_some() => {
            if let Some(err) = envelope.get("error").filter(|e| !e.is_null()) {
                let msg = err.get("message").and_then(Value::as_str).map(str::to_string).unwrap_or_else(|| err.to_string());
                return Err(msg);
            }
            let mut usage = Usage::default();
            if let Some(models) = envelope.pointer("/stats/models").and_then(Value::as_object) {
                for m in models.values() {
                    let tok = |k: &str| m.pointer(&format!("/tokens/{k}")).and_then(Value::as_i64);
                    usage.input_tokens = Some(usage.input_tokens.unwrap_or(0) + tok("prompt").unwrap_or(0));
                    usage.output_tokens = Some(usage.output_tokens.unwrap_or(0) + tok("candidates").unwrap_or(0));
                }
            }
            (envelope.get("response").and_then(Value::as_str).unwrap_or("").to_string(), usage)
        }
        // Older versions print plain text.
        _ => (raw.to_string(), Usage::default()),
    };
    if text.trim().is_empty() {
        return Err(exit_detail(out));
    }
    Ok(Parsed { value: extract_json(&text), text, usage })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn envelope_and_plain_text() {
        let ok = r#"{"response":"```json\n{\"summary\":\"g\",\"clips\":[]}\n```","stats":{"models":{"gemini-x":{"tokens":{"prompt":100,"candidates":20}}}}}"#;
        let p = parse(&RawOutput { code: Some(0), stdout: ok.into(), stderr: String::new(), output_file: None }).unwrap();
        assert_eq!(p.value.unwrap()["summary"], "g");
        assert_eq!((p.usage.input_tokens, p.usage.output_tokens), (Some(100), Some(20)));
        let err = r#"{"error":{"type":"ApiError","message":"429 quota"}}"#;
        assert!(parse(&RawOutput { code: Some(1), stdout: err.into(), stderr: String::new(), output_file: None })
            .unwrap_err()
            .contains("429"));
        let plain = parse(&RawOutput { code: Some(0), stdout: "{\"summary\":\"p\",\"clips\":[]}".into(), stderr: String::new(), output_file: None });
        assert_eq!(plain.unwrap().value.unwrap()["summary"], "p");
    }
}
