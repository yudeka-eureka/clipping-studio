//! `codex` (OpenAI Codex CLI). NOT verified against a real install (none on the build machine):
//! built from the documented `codex exec` flags and gated on what `codex exec --help` lists.
//! `--output-schema` uses the strict schema because OpenAI structured outputs require it.

use std::path::PathBuf;

use crate::agents::analysis::extract_json;
use crate::agents::runner::{exit_detail, Invocation, Parsed, RawOutput, Usage};
use crate::agents::staging::{StagedContext, STRICT_SCHEMA_FILE};
use crate::agents::{AgentId, AgentInfo, AgentSpec};
use crate::mcp::register::McpTarget;

/// Images attached with `--image`; more slows the CLI down for little gain.
const MAX_IMAGES: usize = 10;

pub static SPEC: AgentSpec = AgentSpec {
    id: AgentId::Codex,
    label: "Codex",
    binaries: &["codex"],
    help_args: &["exec", "--help"],
    feature_flags: &["--output-schema", "--output-last-message", "--sandbox", "--skip-git-repo-check", "--image", "--cd"],
    supports_video: false,
    verified: false,
    model_presets: &[("", "Bawaan Codex")],
    gui: Some(McpTarget::Codex),
    install_hint: "Pasang Codex CLI, lalu jalankan `codex` sekali di terminal untuk masuk.",
    login_hint: "Codex terpasang tapi belum terlihat masuk. Jalankan `codex` di terminal, lalu masuk.",
};

pub fn invocation(bin: PathBuf, agent: &AgentInfo, model: Option<&str>, ctx: &StagedContext, repair: Option<&str>) -> Invocation {
    let output_file = ctx.dir.parent().unwrap_or(&ctx.dir).join("ai_output.txt");
    let mut args: Vec<String> = vec!["exec".into()];
    if agent.has("--cd") {
        args.push(format!("--cd={}", ctx.dir.to_string_lossy()));
    }
    args.push("--sandbox=read-only".into());
    if agent.has("--skip-git-repo-check") {
        args.push("--skip-git-repo-check".into());
    }
    if agent.has("--output-schema") {
        args.push(format!("--output-schema={}", ctx.file(STRICT_SCHEMA_FILE).to_string_lossy()));
    }
    args.push(format!("--output-last-message={}", output_file.to_string_lossy()));
    if agent.has("--image") {
        // `=` form so a multi-value `--image` cannot swallow the trailing `-`.
        for frame in crate::agents::staging::spread(&ctx.frames, MAX_IMAGES) {
            args.push(format!("--image={}", ctx.file(&frame.file).to_string_lossy()));
        }
    }
    if let Some(m) = model {
        args.push(format!("--model={m}"));
    }
    args.push("-".into());
    let mut prompt = ctx.prompt.clone();
    if let Some(fix) = repair {
        prompt.push_str("\n\n");
        prompt.push_str(fix);
    }
    Invocation { program: bin, args, stdin: Some(prompt), cwd: ctx.dir.clone(), output_file: Some(output_file) }
}

pub fn parse(out: &RawOutput) -> Result<Parsed, String> {
    let text = out.output_file.clone().unwrap_or_default();
    if text.trim().is_empty() {
        return Err(exit_detail(out));
    }
    Ok(Parsed { value: extract_json(&text), text, usage: Usage::default() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::staging::StagedFrame;
    use crate::agents::AgentStatus;

    #[test]
    fn read_only_sandbox_strict_schema_and_capped_images() {
        let info = AgentInfo {
            id: AgentId::Codex,
            label: "Codex",
            status: AgentStatus::Ready,
            cli_path: Some("/bin/codex".into()),
            version: None,
            logged_in: true,
            supports_video: false,
            verified: false,
            models: vec![],
            features: SPEC.feature_flags.iter().map(|s| s.to_string()).collect(),
            gui: None,
            hint: None,
        };
        let ctx = StagedContext {
            dir: "/jobs/x/ai_input".into(),
            prompt: "P".into(),
            has_transcript: true,
            frames: (1..=15).map(|i| StagedFrame { file: format!("frames/f_{i:03}.jpg"), t: i as f64 }).collect(),
            has_video: false,
            duration: 60.0,
        };
        let inv = invocation("/bin/codex".into(), &info, None, &ctx, None);
        let a = inv.args.join(" ");
        assert!(a.starts_with("exec --cd=/jobs/x/ai_input --sandbox=read-only --skip-git-repo-check"));
        assert!(a.contains("schema.strict.json"));
        let images: Vec<&String> = inv.args.iter().filter(|x| x.starts_with("--image=")).collect();
        assert_eq!(images.len(), MAX_IMAGES);
        // Spread over the whole video, not just the first frames.
        assert!(images[0].ends_with("f_001.jpg") && images[MAX_IMAGES - 1].ends_with("f_014.jpg"));
        assert_eq!(inv.args.last().map(String::as_str), Some("-"));
        assert_eq!(inv.output_file, Some(PathBuf::from("/jobs/x/ai_output.txt")));
        assert_eq!(inv.stdin.as_deref(), Some("P"));
    }

    #[test]
    fn parses_last_message_file() {
        let out = RawOutput { code: Some(0), stdout: String::new(), stderr: String::new(), output_file: Some("{\"summary\":\"s\",\"clips\":[]}".into()) };
        assert_eq!(parse(&out).unwrap().value.unwrap()["summary"], "s");
        let none = RawOutput { code: Some(1), stdout: String::new(), stderr: "not logged in".into(), output_file: None };
        assert!(parse(&none).unwrap_err().contains("not logged in"));
    }
}
