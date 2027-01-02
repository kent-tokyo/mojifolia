//! Talk to the built server as a client of each protocol version would.

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, Command, Stdio};

use serde_json::{json, Value};

const TEMPLATE: &str = r#"
[document]
id = "test"
title = "Test"
[detect]
keywords = ["Identification"]
[[fields]]
id = "cas"
labels = ["CAS"]
"#;

struct Client {
    child: Child,
    output: BufReader<std::process::ChildStdout>,
    /// `_meta` of every request in the stateless protocol.
    meta: Option<Value>,
    id: u64,
}

impl Client {
    fn start(meta: Option<Value>) -> Self {
        let root = std::env::temp_dir().join(format!("mojifolia-mcp-{}", std::process::id()));
        let inside = root.join("inside");
        std::fs::create_dir_all(&inside).unwrap();
        std::fs::write(root.join("secret.pdf"), sample()).unwrap();
        std::fs::write(inside.join("text.pdf"), sample()).unwrap();
        std::fs::create_dir_all(inside.join("書類")).unwrap();
        std::fs::write(inside.join("書類/写し.PDF"), sample()).unwrap();
        std::fs::write(inside.join("notes.txt"), "").unwrap();
        std::fs::write(root.join("secret.toml"), TEMPLATE).unwrap();
        std::fs::write(inside.join("form.toml"), TEMPLATE).unwrap();
        #[cfg(unix)]
        let _ = std::os::unix::fs::symlink(root.join("secret.pdf"), inside.join("link.pdf"));
        let mut child = Command::new(env!("CARGO_BIN_EXE_mojifolia-mcp"))
            .arg("--root")
            .arg(&inside)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        Self {
            child,
            output,
            meta,
            id: 0,
        }
    }

    fn send(&mut self, message: &Value) {
        writeln!(self.child.stdin.as_mut().unwrap(), "{message}").unwrap();
    }

    fn request(&mut self, method: &str, mut params: Value) -> Value {
        self.id += 1;
        if let Some(meta) = &self.meta {
            params["_meta"] = meta.clone();
        }
        self.send(&json!({"jsonrpc": "2.0", "id": self.id, "method": method, "params": params}));
        let mut line = String::new();
        self.output.read_line(&mut line).unwrap();
        let reply: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(reply["id"], self.id, "{line}");
        reply["result"].clone()
    }

    fn call(&mut self, tool: &str, path: &str) -> (bool, String) {
        self.call_with(tool, json!({ "path": path }))
    }

    fn call_with(&mut self, tool: &str, arguments: Value) -> (bool, String) {
        let result = self.request("tools/call", json!({"name": tool, "arguments": arguments}));
        (
            result["isError"] == true,
            result["content"][0]["text"].as_str().unwrap().into(),
        )
    }

    fn check_tools(&mut self) {
        let tools = self.request("tools/list", json!({}));
        let names: Vec<&str> = tools["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        let bundle: Value = serde_json::from_str(include_str!("../manifest.json")).unwrap();
        let listed = bundle["tools"].as_array().unwrap().iter();
        let mut listed: Vec<&str> = listed.map(|t| t["name"].as_str().unwrap()).collect();
        listed.sort();
        assert_eq!(names, listed, "the bundle manifest names other tools");

        let (_, text) = self.call_with("list_files", json!({}));
        let list: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(list["files"], json!(["form.toml", "text.pdf"]));
        assert_eq!(list["folders"], json!(["書類"]));
        let (_, text) = self.call_with("list_files", json!({"folder": "書類"}));
        assert!(text.contains("\"書類/写し.PDF\""), "{text}");
        let (failed, _) = self.call("read_document", "書類/写し.PDF");
        assert!(!failed);
        for outside in ["..", "/", "missing"] {
            let (failed, text) = self.call_with("list_files", json!({"folder": outside}));
            assert!(failed && text == "no such file in the allowed folder");
        }

        let (failed, text) = self.call("read_document", "text.pdf");
        assert!(!failed && text.contains("CAS 64-17-5"), "{text}");
        let (failed, text) = self.call("read_sds", "text.pdf");
        assert!(!failed && text.contains("\"64-17-5\""), "{text}");
        assert!(!self
            .call("read_document", "text.pdf")
            .1
            .contains("\"page\""));
        let (_, text) = self.call_with(
            "read_document",
            json!({"path": "text.pdf", "positions": true, "orient": true}),
        );
        assert!(text.contains("\"page\":null"), "{text}");
        let (failed, text) = self.call("read_invoice", "text.pdf");
        assert!(!failed && text.contains("\"validation\""), "{text}");
        let (failed, text) = self.call("read_trade", "text.pdf");
        assert!(failed && text.contains("not one of these"), "{text}");
        let (failed, text) = self.call("read_tax_invoice", "text.pdf");
        assert!(failed && text.contains("not one of these"), "{text}");
        let (failed, text) = self.call("read_financial_statement", "text.pdf");
        assert!(failed && text.contains("no financial statement"), "{text}");
        let mut form = |template| {
            self.call_with(
                "read_form",
                json!({"path": "text.pdf", "template": template}),
            )
        };
        let (failed, text) = form("form.toml");
        let read: Value = serde_json::from_str(&text).unwrap();
        assert!(!failed && read["detected"] == 1.0, "{text}");
        assert_eq!(read["fields"]["cas"]["raw"], "64-17-5");
        assert_eq!(
            form("../secret.toml").1,
            "no such file in the allowed folder"
        );
        assert!(form("text.pdf").0);
        for outside in ["../secret.pdf", "link.pdf", "/etc/hostname", "missing.pdf"] {
            let (failed, text) = self.call("read_document", outside);
            assert!(failed, "{outside}");
            assert_eq!(text, "no such file in the allowed folder", "{outside}");
        }
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn sample() -> Vec<u8> {
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../tests/sample_pdf.py");
    let out = std::env::temp_dir().join(format!("mojifolia-mcp-{}.pdf", std::process::id()));
    assert!(Command::new(script).arg(&out).status().unwrap().success());
    std::fs::read(out).unwrap()
}

#[test]
fn both_protocol_versions() {
    let mut old = Client::start(None);
    let init = old.request(
        "initialize",
        json!({"protocolVersion": "2025-11-25", "capabilities": {},
               "clientInfo": {"name": "test", "version": "1"}}),
    );
    assert_eq!(init["protocolVersion"], "2025-11-25");
    old.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
    old.check_tools();
    drop(old);

    let mut new = Client::start(Some(json!({
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientCapabilities": {},
    })));
    let found = new.request("server/discover", json!({}));
    assert!(found["supportedVersions"]
        .as_array()
        .unwrap()
        .contains(&json!("2026-07-28")));
    new.check_tools();
}
