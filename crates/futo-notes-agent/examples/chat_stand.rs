//! Scripted OpenRouter stand-in on 127.0.0.1 for driving the app without a key (dev tool).
//!
//! `cargo run -p futo-notes-agent --example chat_stand` prints the base URL. Start a debug app
//! with `FUTO_CHAT_BASE_URL=<url>`. Each chat turn is served in order: a read_note call, a
//! proposal that creates one note, then a streamed text reply; the script repeats three times.
#![allow(clippy::print_stdout, dead_code)]

#[path = "../tests/common/mod.rs"]
mod common;

use common::{stand, text_reply, tool_call, Script};
use serde_json::json;

fn round() -> Vec<Script> {
    let proposal = json!({"summary": "Add a smoke-test note", "operations": [
        {"op": "create", "title": "Chat smoke", "folder": "", "content": "written by the stand-in"}
    ]})
    .to_string();
    vec![
        tool_call("call_read", "read_note", &["{\"id\":", "\"Welcome\"}"]),
        tool_call("call_propose", "propose_changes", &[&proposal]),
        text_reply(&["Done. ", "I added ", "a note ", "called ", "Chat smoke."]),
    ]
}

#[tokio::main]
async fn main() {
    let scripts = (0..3).flat_map(|_| round()).collect();
    let stand = stand(scripts).await;
    println!("{}", stand.base_url);
    std::future::pending::<()>().await;
}
