//! `mojifolia-mcp-<system>.mcpb`: the MCP server, the models and the licenses in
//! one file that Claude Desktop installs. On macOS it runs on both Apple silicon
//! and Intel. Needs the models of `models/local-v6.toml`, and the two macOS
//! targets on a Mac.

use std::fs::File;
use std::io::{BufRead, BufReader, Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use serde_json::{json, Value};
use toml::Table;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::{credits, models, notice, read, read_text, root, run, text, Result};

const MACS: [&str; 2] = ["aarch64-apple-darwin", "x86_64-apple-darwin"];

fn targets() -> &'static [&'static str] {
    if cfg!(target_os = "macos") {
        &MACS
    } else {
        &[]
    }
}

/// The name of this system in the file name and in the manifest.
fn system() -> Result<(&'static str, &'static str)> {
    match std::env::consts::OS {
        "macos" => Ok(("macos", "darwin")),
        "windows" => Ok(("windows-x64", "win32")),
        "linux" => Ok(("linux-x64", "linux")),
        other => Err(format!("no bundle for {other}").into()),
    }
}

fn cargo(args: &[&str]) -> Command {
    let mut command = Command::new("cargo");
    command
        .args(args)
        .args(["--locked", "--manifest-path"])
        .arg(root().join("bindings/Cargo.toml"));
    command
}

fn output(command: &mut Command) -> Result<String> {
    let out = command.stderr(Stdio::inherit()).output()?;
    if !out.status.success() {
        return Err(format!("{command:?} failed").into());
    }
    Ok(String::from_utf8(out.stdout)?)
}

pub fn build(out: &Path) -> Result<()> {
    let (name, platform) = system()?;
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();

    let binary = format!("mojifolia-mcp{}", std::env::consts::EXE_SUFFIX);
    files.push((format!("server/{binary}"), server(&binary)?));

    let source = root().join("models");
    let text_of_models = read_text(&source.join("local-v6.toml"))?;
    let parsed: Table = text_of_models.parse()?;
    let models = models(&parsed);
    for path in models
        .iter()
        .flat_map(|m| ["path", "dict_path"].map(|key| m.get(key)))
        .flatten()
        .filter_map(|v| v.as_str())
    {
        files.push((format!("models/{path}"), read(&source.join(path))?));
    }
    files.push(("models/local-v6.toml".into(), text_of_models.clone().into()));

    let crate_: Table = read_text(&root().join("bindings/mcp/Cargo.toml"))?.parse()?;
    let version = text(crate_["package"].as_table().ok_or("no package")?, "version")?;
    let mut manifest: Value =
        serde_json::from_str(&read_text(&root().join("bindings/mcp/manifest.json"))?)?;
    manifest["version"] = json!(version);
    manifest["compatibility"]["platforms"] = json!([platform]);
    let manifest = serde_json::to_string_pretty(&manifest)?;
    files.push(("manifest.json".into(), manifest.into()));

    for name in ["LICENSE-MIT.txt", "LICENSE-APACHE.txt"] {
        files.push((name.into(), read(&root().join(name))?));
    }
    let (before, after) = notice()?;
    let notice = format!(
        "{before}The models in models/ are published by PaddlePaddle and are unchanged. Each\n\
         dict.txt is the character list taken from the model's inference.yml.\n\n{}\n{after}\n\
         The licenses of the Rust crates in the server are in THIRD-PARTY.txt.\n",
        credits(&models)?
    );
    files.push(("NOTICE".into(), notice.into()));
    files.push(("THIRD-PARTY.txt".into(), crate_licenses()?.into()));

    files.sort();
    std::fs::create_dir_all(out)?;
    let path = out.join(format!("mojifolia-mcp-{name}.mcpb"));
    let mut zip = ZipWriter::new(File::create(&path)?);
    for (name, data) in files {
        let options = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .compression_level(Some(9))
            .unix_permissions(if name.starts_with("server/") {
                0o755
            } else {
                0o644
            });
        zip.start_file(name, options)?;
        zip.write_all(&data)?;
    }
    zip.finish()?;
    println!("{}", path.display());
    Ok(())
}

fn server(binary: &str) -> Result<Vec<u8>> {
    let metadata = output(&mut cargo(&["metadata", "--format-version=1", "--no-deps"]))?;
    let metadata: Value = serde_json::from_str(&metadata)?;
    let target = PathBuf::from(metadata["target_directory"].as_str().ok_or("no target")?);
    let mut build = cargo(&["build", "--release", "-p", "mojifolia-mcp"]);
    build.args(targets().iter().map(|t| format!("--target={t}")));
    if cfg!(windows) {
        // Do not ask for the Visual C++ runtime, which not every computer has.
        build.env("RUSTFLAGS", "-C target-feature=+crt-static");
    }
    run(&mut build)?;
    if targets().is_empty() {
        return read(&target.join("release").join(binary));
    }
    let both = target.join("release").join(format!("{binary}-universal"));
    std::fs::create_dir_all(both.parent().unwrap())?;
    run(Command::new("lipo")
        .arg("-create")
        .args(
            targets()
                .iter()
                .map(|t| target.join(t).join("release").join(binary)),
        )
        .arg("-output")
        .arg(&both))?;
    read(&both)
}

/// The license texts of everything compiled in.
fn crate_licenses() -> Result<String> {
    let mut tree = cargo(&[
        "tree",
        "-p",
        "mojifolia-mcp",
        "-e",
        "normal",
        "--prefix=none",
        "--format={p}",
    ]);
    tree.args(targets().iter().map(|t| format!("--target={t}")));
    let tree = output(&mut tree)?;
    let used: Vec<(&str, &str)> = tree
        .lines()
        .filter_map(|line| {
            let mut words = line.split(' ');
            Some((words.next()?, words.next()?.strip_prefix('v')?))
        })
        .collect();
    let metadata: Value =
        serde_json::from_str(&output(&mut cargo(&["metadata", "--format-version=1"]))?)?;
    let mut out = String::new();
    for p in metadata["packages"].as_array().ok_or("no packages")? {
        let key = |name: &str| p[name].as_str().unwrap_or_default();
        if p["source"].is_null() || !used.contains(&(key("name"), key("version"))) {
            continue;
        }
        out += &format!(
            "{}\n{} {}: {}\n{}\n",
            "=".repeat(72),
            key("name"),
            key("version"),
            key("license"),
            key("repository")
        );
        let folder = Path::new(key("manifest_path"))
            .parent()
            .ok_or("no folder")?;
        let mut texts: Vec<PathBuf> = std::fs::read_dir(folder)?
            .map(|entry| Ok(entry?.path()))
            .collect::<Result<_>>()?;
        texts.retain(|path| {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let name = name.to_lowercase();
            path.is_file()
                && ["license", "licence", "copying", "notice", "unlicense"]
                    .iter()
                    .any(|start| name.starts_with(start))
        });
        texts.sort();
        for path in texts {
            let text = read(&path)?;
            out += &format!(
                "\n{}\n\n",
                String::from_utf8_lossy(&text).replace("\r\n", "\n").trim()
            );
        }
    }
    Ok(out)
}

/// A server that was started from its bundle.
struct Server(Child, BufReader<std::process::ChildStdout>);

impl Server {
    fn send(&mut self, mut message: Value) -> Result<()> {
        message["jsonrpc"] = json!("2.0");
        let input = self.0.stdin.as_mut().ok_or("no input")?;
        writeln!(input, "{message}")?;
        Ok(())
    }

    fn request(&mut self, method: &str, params: Value) -> Result<Value> {
        self.send(json!({"id": 1, "method": method, "params": params}))?;
        let mut line = String::new();
        self.1.read_line(&mut line)?;
        let mut answer: Value = serde_json::from_str(&line)?;
        if answer.get("result").is_none() {
            return Err(format!("{method}: {line}").into());
        }
        Ok(answer["result"].take())
    }

    fn call(&mut self, tool: &str, arguments: Value) -> Result<Value> {
        let result = self.request("tools/call", json!({"name": tool, "arguments": arguments}))?;
        let text = result["content"][0]["text"].as_str().unwrap_or_default();
        if result["isError"] == true {
            return Err(format!("{tool}: {text}").into());
        }
        Ok(serde_json::from_str(text)?)
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Unpack a bundle as an app would, start the server from its manifest and read
/// a stored PDF and an image.
pub fn check(file: &Path) -> Result<()> {
    let dir = std::env::temp_dir().join(format!("mojifolia-mcpb-{}", std::process::id()));
    std::fs::create_dir(&dir)?;
    let result = check_in(file, &dir);
    std::fs::remove_dir_all(&dir)?;
    result?;
    println!("ok");
    Ok(())
}

fn check_in(file: &Path, dir: &Path) -> Result<()> {
    let (unpacked, documents) = (dir.join("bundle"), dir.join("documents"));
    // This also restores the mode that makes the server executable.
    ZipArchive::new(Cursor::new(read(file)?))?.extract(&unpacked)?;
    let fixtures = root();
    std::fs::create_dir_all(documents.join("書類"))?;
    std::fs::copy(
        fixtures.join("bindings/tests/sample.pdf"),
        documents.join("書類/安全.pdf"),
    )?;
    std::fs::copy(
        fixtures.join("tests/fixtures/tables/plain-ja.png"),
        documents.join("plain-ja.png"),
    )?;

    let manifest: Value = serde_json::from_str(&read_text(&unpacked.join("manifest.json"))?)?;
    let config = &manifest["server"]["mcp_config"];
    let fill = |value: &Value| {
        value
            .as_str()
            .unwrap_or_default()
            .replace("${__dirname}", &unpacked.to_string_lossy())
            .replace("${user_config.folder}", &documents.to_string_lossy())
    };
    let mut child = Command::new(fill(&config["command"]))
        .args(config["args"].as_array().ok_or("no args")?.iter().map(fill))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let stdout = BufReader::new(child.stdout.take().ok_or("no output")?);
    let mut server = Server(child, stdout);

    let client = json!({"protocolVersion": "2025-11-25", "capabilities": {},
                        "clientInfo": {"name": "test", "version": "1"}});
    server.request("initialize", client)?;
    server.send(json!({"method": "notifications/initialized"}))?;
    let expect = |what: &str, ok: bool, got: &Value| -> Result<()> {
        ok.then_some(())
            .ok_or_else(|| format!("{what}: {got}").into())
    };
    let files = server.call("list_files", json!({}))?;
    expect("files", files["files"] == json!(["plain-ja.png"]), &files)?;
    let files = server.call("list_files", json!({"folder": "書類"}))?;
    expect("folder", files["files"] == json!(["書類/安全.pdf"]), &files)?;
    let sds = server.call("read_sds", json!({"path": "書類/安全.pdf"}))?;
    expect("sds", sds["cas_numbers"][0]["number"] == "64-17-5", &sds)?;
    let image = json!({"path": "plain-ja.png", "language": "ja", "orient": true});
    let read = server.call("read_document", image)?;
    let page = &read["pages"][0];
    let length = page["text"].as_str().unwrap_or_default().chars().count();
    expect("image", page["source"] == "ocr" && length > 20, page)?;

    // The server ends with its input.
    drop(server.0.stdin.take());
    let mut rest = Vec::new();
    server.1.read_to_end(&mut rest)?;
    let status = server.0.wait()?;
    if !status.success() {
        return Err(format!("the server ended with {status}").into());
    }
    Ok(())
}
