//! Parser fixtures for the structured outputs the command drivers consume.

use pontoon::driver::ChatResult;
use pontoon::parse::{ChatAccumulator, ChatParser};

fn run(parser: ChatParser, lines: &[&str]) -> Result<ChatResult, String> {
    let mut accumulator = ChatAccumulator::new(parser);
    let mut sink = |_: &str| {};
    for line in lines {
        accumulator.push_line(line, &mut sink);
    }
    accumulator.finish(&mut sink).map_err(|error| error.message)
}

#[test]
fn claude_stream_collects_deltas_and_usage() {
    let result = run(
        ChatParser::ClaudeStream,
        &[
            r#"{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"Hel"}}}"#,
            r#"{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"lo"}}}"#,
            r#"{"type":"result","result":"Hello","usage":{"input_tokens":10,"output_tokens":2}}"#,
        ],
    )
    .expect("claude fixture should parse");

    assert_eq!(result.text, "Hello");
    let usage = result.usage.expect("usage");
    assert_eq!((usage.prompt_tokens, usage.completion_tokens), (10, 2));
}

#[test]
fn claude_error_result_is_an_error() {
    let error = run(
        ChatParser::ClaudeStream,
        &[r#"{"type":"result","is_error":true,"result":"quota exhausted"}"#],
    )
    .expect_err("error result should fail");
    assert!(error.contains("quota exhausted"));
}

#[test]
fn gemini_stream_reads_assistant_messages() {
    let result = run(
        ChatParser::GeminiStream,
        &[
            r#"{"type":"message","role":"assistant","content":"Hi","delta":true}"#,
            r#"{"type":"result","status":"success","stats":{"input_tokens":5,"output_tokens":1}}"#,
        ],
    )
    .expect("gemini fixture should parse");

    assert_eq!(result.text, "Hi");
    let usage = result.usage.expect("usage");
    assert_eq!((usage.prompt_tokens, usage.completion_tokens), (5, 1));
}

#[test]
fn codex_uses_the_completed_agent_message() {
    let result = run(
        ChatParser::CodexJsonl,
        &[
            r#"{"type":"item.completed","item":{"type":"agent_message","text":"ok"}}"#,
            r#"{"type":"turn.completed","usage":{"input_tokens":7,"output_tokens":3}}"#,
        ],
    )
    .expect("codex fixture should parse");

    assert_eq!(result.text, "ok");
    let usage = result.usage.expect("usage");
    assert_eq!((usage.prompt_tokens, usage.completion_tokens), (7, 3));
}

#[test]
fn codex_failure_event_is_an_error() {
    let error = run(
        ChatParser::CodexJsonl,
        &[r#"{"type":"turn.failed","error":{"message":"not logged in"}}"#],
    )
    .expect_err("failed turn should fail");
    assert!(error.contains("not logged in"));
}

#[test]
fn kilo_reconciles_partial_text_parts() {
    let result = run(
        ChatParser::KiloJsonl,
        &[
            r#"{"type":"text","part":{"id":"p1","type":"text","text":"Hel"}}"#,
            r#"{"type":"text","part":{"id":"p1","type":"text","text":"Hello"}}"#,
            r#"{"type":"step_finish","part":{"reason":"stop","tokens":{"input":12,"output":2}}}"#,
        ],
    )
    .expect("kilo fixture should parse");

    assert_eq!(result.text, "Hello");
    let usage = result.usage.expect("usage");
    assert_eq!((usage.prompt_tokens, usage.completion_tokens), (12, 2));
}

#[test]
fn kilo_error_event_is_an_error() {
    let error = run(
        ChatParser::KiloJsonl,
        &[r#"{"type":"error","error":{"message":"model unavailable"}}"#],
    )
    .expect_err("kilo error should fail");
    assert!(error.contains("model unavailable"));
}
