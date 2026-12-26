use anyhow::{Context, Result};
use serde_json::{Value, json};
use std::io::{self, BufRead, Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::time::{Duration, Instant};
use vweapons_core::WeaponPackProject;

const BATCH_VERSION: &str = "2025-03-26";
const LATEST_VERSION: &str = "2025-11-25";

fn supported_version(version: &str) -> bool {
    matches!(
        version,
        "2024-11-05" | BATCH_VERSION | "2025-06-18" | LATEST_VERSION
    )
}

pub fn serve() -> Result<()> {
    serve_stdio(io::stdin().lock(), io::stdout().lock())
}

fn serve_stdio(input: impl BufRead, mut output: impl Write) -> Result<()> {
    let mut batches = false;
    for line in input.lines() {
        if let Some(reply) = dispatch(line?.as_bytes(), batches) {
            if let Some(version) = reply["result"]["protocolVersion"].as_str() {
                batches = version == BATCH_VERSION;
            }
            serde_json::to_writer(&mut output, &reply)?;
            writeln!(output)?;
            output.flush()?;
        }
    }
    Ok(())
}

fn rpc_error(id: &Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}

fn dispatch(frame: &[u8], batches: bool) -> Option<Value> {
    match serde_json::from_slice(frame) {
        Ok(request) => respond(&request, batches),
        Err(_) => Some(rpc_error(&Value::Null, -32700, "Parse error")),
    }
}

fn respond(request: &Value, batches: bool) -> Option<Value> {
    let Some(batch) = request.as_array() else {
        return respond_one(request, false);
    };
    if !batches || batch.is_empty() {
        return Some(rpc_error(&Value::Null, -32600, "Invalid Request"));
    }
    let replies: Vec<_> = batch
        .iter()
        .filter_map(|item| respond_one(item, true))
        .collect();
    (!replies.is_empty()).then_some(Value::Array(replies))
}

fn respond_one(request: &Value, in_batch: bool) -> Option<Value> {
    let id = request.get("id");
    if id.is_some_and(|id| !id.is_string() && !id.is_i64() && !id.is_u64()) {
        return Some(rpc_error(&Value::Null, -32600, "Invalid Request"));
    }
    let method = request["method"].as_str();
    if request["jsonrpc"] != "2.0"
        || method.is_none()
        || request
            .get("params")
            .is_some_and(|params| !params.is_object())
        || request.get("result").is_some()
        || request.get("error").is_some()
        || (in_batch && method == Some("initialize"))
    {
        return Some(rpc_error(
            id.unwrap_or(&Value::Null),
            -32600,
            "Invalid Request",
        ));
    }
    // Only a valid envelope without an ID is a notification.
    let id = id?;
    let params = &request["params"];
    let result = match method {
        Some("initialize") => {
            let version = params["protocolVersion"]
                .as_str()
                .filter(|v| supported_version(v))
                .unwrap_or(LATEST_VERSION);
            json!({"protocolVersion":version,"capabilities":{"tools":{}},"serverInfo":{"name":"vweapons-studio","version":env!("CARGO_PKG_VERSION")}})
        }
        Some("ping") => json!({}),
        Some("tools/list") => json!({"tools":[
            {
                "name":"inspect_project",
                "description":"Read a saved project summary, validation diagnostics and default resource text file list. Excludes the destination-specific INSTALL.md, stream assets and optional exports.",
                "inputSchema":{"type":"object","properties":{"folder":{"type":"string"}},"required":["folder"]},
                "annotations":{"readOnlyHint":true}
            },
            {
                "name":"preview_file",
                "description":"Preview the default fxmanifest.lua, client script or metadata from a saved project. Excludes the destination-specific INSTALL.md, stream assets and optional exports.",
                "inputSchema":{"type":"object","properties":{"folder":{"type":"string"},"file":{"type":"string"}},"required":["folder","file"]},
                "annotations":{"readOnlyHint":true}
            }
        ]}),
        Some("tools/call") => {
            let tool = match params["name"].as_str() {
                Some("inspect_project") => Tool::Inspect,
                Some("preview_file") => Tool::Preview,
                _ => return Some(rpc_error(id, -32602, "Unknown tool")),
            };
            match call(tool, &params["arguments"]) {
                Ok(text) => json!({"content":[{"type":"text","text":text}]}),
                Err(error) => {
                    json!({"isError":true,"content":[{"type":"text","text":format!("{error:#}")}]})
                }
            }
        }
        _ => return Some(rpc_error(id, -32601, "Method not found")),
    };
    Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
}

enum Tool {
    Inspect,
    Preview,
}

fn call(tool: Tool, arguments: &Value) -> Result<String> {
    let folder = arguments["folder"]
        .as_str()
        .context("Specify a saved project folder")?;
    // Keep only the last successful build on this worker. Refresh asset warnings on every inspection.
    type Build = (
        std::path::PathBuf,
        crate::project_tools::Stamp,
        WeaponPackProject,
        std::collections::BTreeMap<String, String>,
    );
    thread_local! {static LAST:std::cell::RefCell<Option<std::rc::Rc<Build>>>=const{std::cell::RefCell::new(None)};}
    let path = Path::new(folder).canonicalize()?;
    let stamp = crate::project_tools::stamp(&path);
    let cached = LAST
        .with(|last| last.borrow().clone())
        .filter(|b| stamp.is_some() && b.0 == path && b.1 == stamp);
    let mut failure = None;
    let build = if let Some(build) = cached {
        build
    } else {
        let project = WeaponPackProject::load(&path)?;
        let files = project.preview_files().unwrap_or_else(|e| {
            failure = Some(format!("{e:#}"));
            Default::default()
        });
        let build = std::rc::Rc::new((path, stamp, project, files));
        // A concurrent save between stamping and loading must not poison the cache.
        if failure.is_none() && stamp.is_some() && crate::project_tools::stamp(&build.0) == stamp {
            LAST.with(|last| last.replace(Some(build.clone())));
        }
        build
    };
    let (_, _, project, files) = build.as_ref();
    match tool {
        Tool::Inspect => {
            let result = json!({
                "name":project.name,
                "weapons":project.weapons.iter().map(|entry| entry.info.field("Name")).collect::<Vec<_>>(),
                "components":project.components.iter().map(|entry| entry.info.field("Name")).collect::<Vec<_>>(),
                "assets":project.assets,
                "warnings":project.validation_warnings(Path::new(folder)),
                "files":failure.is_none().then(||files.keys().collect::<Vec<_>>()),
                "buildError":failure,
            });
            Ok(serde_json::to_string_pretty(&result)?)
        }
        Tool::Preview => {
            let file = arguments["file"]
                .as_str()
                .context("Specify a generated file")?;
            if let Some(error) = failure {
                anyhow::bail!(error);
            }
            files
                .get(file)
                .cloned()
                .context("Generated file does not exist")
        }
    }
}

pub struct LocalServer {
    server: std::sync::Arc<tiny_http::Server>,
    listener: Option<std::thread::JoinHandle<()>>,
}

impl LocalServer {
    pub fn start(port: u16) -> Result<Self> {
        // tiny_http's accept thread releases its socket asynchronously.
        let deadline = Instant::now() + Duration::from_millis(250);
        let socket = loop {
            match TcpListener::bind(("127.0.0.1", port)) {
                Ok(socket) => break socket,
                Err(e) if e.kind() == io::ErrorKind::AddrInUse && Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(e) => {
                    return Err(e).with_context(|| format!("Could not start MCP on port {port}"));
                }
            }
        };
        let port = socket.local_addr()?.port();
        let server = std::sync::Arc::new(
            // On Windows a cloned listener can be inherited by a concurrently launched helper.
            tiny_http::Server::from_listener(socket, None)
                .map_err(|error| anyhow::anyhow!("Could not start MCP on port {port}: {error}"))?,
        );
        let incoming = server.clone();
        // Keep slow request bodies off the listener so shutdown never joins a client read.
        let (send, receive) = std::sync::mpsc::sync_channel(4);
        std::thread::Builder::new()
            .name("mcp-worker".into())
            .spawn(move || {
                for request in receive {
                    handle_http(request, port);
                }
            })?;
        let listener = std::thread::Builder::new()
            .name("mcp-listener".into())
            .spawn(move || {
                while let Ok(request) = incoming.recv() {
                    if let Err(e) = send.try_send(request) {
                        let request = match e {
                            std::sync::mpsc::TrySendError::Full(r) => r,
                            std::sync::mpsc::TrySendError::Disconnected(_) => break,
                        };
                        let _ = request.respond(tiny_http::Response::empty(503));
                    }
                }
            })?;
        Ok(Self {
            server,
            listener: Some(listener),
        })
    }
}

impl Drop for LocalServer {
    fn drop(&mut self) {
        self.server.unblock();
        if let Some(listener) = self.listener.take() {
            let _ = listener.join();
        }
    }
}

#[test]
fn immediate_restart_reuses_port() -> Result<()> {
    let server = LocalServer::start(0)?;
    let port = server.server.server_addr().to_ip().unwrap().port();
    // A helper launched while MCP is enabled must not keep the port open.
    #[cfg(windows)]
    let mut helper = crate::updates::system(r"WindowsPowerShell\v1.0\powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "[Console]::ReadLine() | Out-Null",
        ])
        .stdin(std::process::Stdio::piped())
        .spawn()?;
    drop(server);
    for _ in 0..20 {
        drop(LocalServer::start(port)?);
    }
    #[cfg(windows)]
    {
        assert!(helper.try_wait()?.is_none());
        assert!(helper.wait()?.success());
    }
    Ok(())
}

fn handle_http(mut request: tiny_http::Request, port: u16) {
    use tiny_http::{Header, Method, Response};
    let expected_host = format!("127.0.0.1:{port}");
    if request
        .headers()
        .iter()
        .any(|header| header.field.equiv("Origin"))
        || !request.headers().iter().any(|header| {
            header.field.equiv("Host")
                && (header.value.as_str() == expected_host
                    || header.value.as_str() == format!("localhost:{port}"))
        })
    {
        let _ = request.respond(Response::empty(403));
        return;
    }
    if request.url() != "/mcp" {
        let _ = request.respond(Response::empty(404));
        return;
    }
    if request.method() != &Method::Post {
        let _ = request.respond(Response::empty(405));
        return;
    }
    let mut versions = request
        .headers()
        .iter()
        .filter(|h| h.field.equiv("MCP-Protocol-Version"))
        .map(|h| h.value.as_str());
    // Stateless HTTP uses the March protocol when older clients omit the header.
    let version = versions.next().unwrap_or(BATCH_VERSION);
    if !supported_version(version) || versions.next().is_some() {
        let _ = request.respond(Response::empty(400));
        return;
    }
    let batches = version == BATCH_VERSION;
    let mut body = Vec::new();
    let read = io::Read::take(request.as_reader(), 65_537).read_to_end(&mut body);
    if read.is_err() || body.len() > 65_536 {
        let _ = request.respond(Response::empty(413));
        return;
    }
    if let Some(reply) = dispatch(&body, batches) {
        let content_type = Header::from_bytes("Content-Type", "application/json").unwrap();
        let _ = request.respond(Response::from_string(reply.to_string()).with_header(content_type));
    } else {
        let _ = request.respond(Response::empty(202));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::net::TcpStream;

    fn initialize(version: &str) -> Value {
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
            "protocolVersion":version,"capabilities":{},"clientInfo":{"name":"test","version":"1"}
        }})
    }

    #[test]
    fn negotiates_only_supported_protocol_versions() {
        for (requested, expected) in [("2025-03-26", "2025-03-26"), ("unknown", "2025-11-25")] {
            let reply = respond(&initialize(requested), false).unwrap();
            assert_eq!(reply["result"]["protocolVersion"], expected);
        }
    }

    #[test]
    fn stdio_negotiation_controls_batches_and_preserves_framing() -> Result<()> {
        let ping = json!({"jsonrpc":"2.0","method":"ping","id":4});
        let notification = json!({"jsonrpc":"2.0","method":"notifications/initialized"});
        let batch = json!([{"jsonrpc":"2.0","method":"ping","id":2},{"jsonrpc":"2.0","method":"ping","id":3}]);
        for version in ["2025-03-26", "2025-11-25"] {
            let init = initialize(version);
            let input = format!("{init}\n{notification}\n{batch}\n{{\n{ping}\n");
            let mut output = Vec::new();
            serve_stdio(input.as_bytes(), &mut output)?;
            let replies: Vec<Value> = String::from_utf8(output)?
                .lines()
                .map(serde_json::from_str)
                .collect::<serde_json::Result<_>>()?;
            assert_eq!(replies.len(), 4);
            assert_eq!(replies[0]["result"]["protocolVersion"], version);
            if version == "2025-03-26" {
                assert_eq!(
                    replies[1],
                    json!([{"jsonrpc":"2.0","id":2,"result":{}},{"jsonrpc":"2.0","id":3,"result":{}}])
                );
            } else {
                assert_eq!(replies[1]["error"]["code"], -32600);
            }
            assert_eq!(replies[2]["error"]["code"], -32700);
            assert_eq!(replies[3]["id"], 4);
        }
        Ok(())
    }

    #[test]
    fn distinguishes_invalid_requests_from_notifications() {
        for request in [
            json!({}),
            json!(null),
            json!([]),
            json!({"method":"ping","id":1}),
            json!({"jsonrpc":"1.0","method":"ping"}),
            json!({"jsonrpc":"2.0","method":5,"id":1}),
            json!({"jsonrpc":"2.0","method":"ping","params":false}),
            json!({"jsonrpc":"2.0","method":"ping","id":null}),
            json!({"jsonrpc":"2.0","method":"ping","id":[]}),
            json!({"jsonrpc":"2.0","method":"ping","id":1.5}),
        ] {
            let reply = respond(&request, true).unwrap();
            assert_eq!(reply["error"]["code"], -32600, "{request}");
            assert!(reply.get("result").is_none());
        }
        assert!(
            respond(
                &json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
                false
            )
            .is_none()
        );
        let missing = respond(
            &json!({"jsonrpc":"2.0","method":"missing","id":"abc"}),
            false,
        )
        .unwrap();
        assert_eq!(missing["id"], "abc");
        assert_eq!(missing["error"]["code"], -32601);
    }

    #[test]
    fn batch_replies_only_to_requests_and_invalid_members() {
        let notification = json!({"jsonrpc":"2.0","method":"notifications/initialized"});
        let reply = respond(
            &json!([
                {"jsonrpc":"2.0","id":5,"method":"ping"}, notification,
                {"jsonrpc":"2.0","id":"6","method":"ping"}, {}, [1], initialize("2025-03-26")
            ]),
            true,
        )
        .unwrap();
        assert_eq!(reply.as_array().unwrap().len(), 5);
        for (i, id) in [json!(5), json!("6")].into_iter().enumerate() {
            assert_eq!(reply[i], json!({"jsonrpc":"2.0","id":id,"result":{}}));
        }
        for i in 2..5 {
            assert_eq!(reply[i]["error"]["code"], -32600);
        }
        assert_eq!(reply[2]["id"], Value::Null);
        assert!(respond(&json!([notification, notification]), true).is_none());
    }

    #[test]
    fn unknown_tool_is_a_protocol_error_before_folder_lookup() {
        for arguments in [json!({}), json!({"folder":"missing-project"})] {
            let reply = respond(
                &json!({"jsonrpc":"2.0","id":9,"method":"tools/call",
                "params":{"name":"unknown","arguments":arguments}}),
                false,
            )
            .unwrap();
            assert_eq!(reply["id"], 9);
            assert_eq!(reply["error"]["code"], -32602);
            assert!(
                reply["error"]["message"]
                    .as_str()
                    .unwrap()
                    .contains("Unknown tool")
            );
            assert!(reply.get("result").is_none());
        }
    }

    #[test]
    fn http_checks_supplied_version_and_accepts_legacy_clients() -> Result<()> {
        let server = LocalServer::start(0)?;
        let addr = server.server.server_addr().to_ip().unwrap();
        let post = |headers: &str, body: &str| -> Result<(u16, String)> {
            let timeout = Duration::from_secs(3);
            let mut client = TcpStream::connect_timeout(&addr, timeout)?;
            client.set_read_timeout(Some(timeout))?;
            client.set_write_timeout(Some(timeout))?;
            write!(
                client,
                "POST /mcp HTTP/1.1\r\nHost: {addr}\r\n{headers}Connection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )?;
            let mut response = String::new();
            client.read_to_string(&mut response)?;
            let (head, body) = response.split_once("\r\n\r\n").unwrap();
            Ok((
                head.split_whitespace().nth(1).unwrap().parse()?,
                body.into(),
            ))
        };
        let (status, body) = post("", "{")?;
        assert_eq!(status, 200);
        assert_eq!(
            serde_json::from_str::<Value>(&body)?,
            json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"Parse error"}})
        );
        let ping = r#"{"jsonrpc":"2.0","method":"ping","id":42}"#;
        for headers in ["", "MCP-Protocol-Version: 2025-11-25\r\n"] {
            let (status, body) = post(headers, ping)?;
            assert_eq!(status, 200);
            assert_eq!(
                serde_json::from_str::<Value>(&body)?,
                json!({"jsonrpc":"2.0","id":42,"result":{}})
            );
        }
        assert_eq!(post("mcp-protocol-version: invalid\r\n", ping)?.0, 400);
        let batch = format!("[{ping}]");
        for headers in ["", "MCP-Protocol-Version: 2025-03-26\r\n"] {
            let (status, body) = post(headers, &batch)?;
            assert_eq!(status, 200);
            assert_eq!(serde_json::from_str::<Value>(&body)?[0]["id"], 42);
        }
        let notice = r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#;
        assert_eq!(post("", notice)?, (202, String::new()));
        assert_eq!(post("", &format!("[{notice}]"))?, (202, String::new()));
        Ok(())
    }

    #[test]
    fn occupied_port_does_not_start_a_second_server() -> Result<()> {
        let socket = TcpListener::bind(("127.0.0.1", 0))?;
        let port = socket.local_addr()?.port();
        let err = LocalServer::start(port).err().unwrap();
        assert_eq!(
            err.downcast_ref::<io::Error>().unwrap().kind(),
            io::ErrorKind::AddrInUse
        );
        Ok(())
    }

    fn invoke(folder: &Path, name: &str, file: &str) -> Value {
        respond(
            &json!({"jsonrpc":"2.0","id":5,"method":"tools/call",
            "params":{"name":name,"arguments":{"folder":folder,"file":file}}}),
            false,
        )
        .unwrap()["result"]
            .clone()
    }

    fn inspect(folder: &Path) -> Result<Value> {
        let info = invoke(folder, "inspect_project", "");
        Ok(serde_json::from_str(
            info["content"][0]["text"].as_str().unwrap(),
        )?)
    }

    #[test]
    fn rechecks_contents_even_with_identical_length_and_mtime() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let manifest = dir.path().join("project.json");
        let mut project = WeaponPackProject::new("before");
        project.author = "before".into();
        project.save(dir.path())?;
        let original = manifest.metadata()?;
        assert_eq!(inspect(dir.path())?["name"], "before");
        project.name = "remote".into();
        project.author = "remote".into();
        project.save(dir.path())?;
        fs::File::options()
            .write(true)
            .open(&manifest)?
            .set_modified(original.modified()?)?;
        assert_eq!(manifest.metadata()?.len(), original.len());
        assert_eq!(manifest.metadata()?.modified()?, original.modified()?);
        assert_eq!(inspect(dir.path())?["name"], "remote");
        let preview = invoke(dir.path(), "preview_file", "fxmanifest.lua");
        assert!(
            preview["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("author 'remote'")
        );
        Ok(())
    }

    #[test]
    fn inspect_and_preview_saved_project_without_mutating_it() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut project = WeaponPackProject::new("Example");
        project.add_base_weapon(
            "WEAPON_DEMO",
            vweapons_core::Archetype::Pistol,
            None,
            "demo",
            vec![],
        )?;
        project.save(dir.path())?;
        let info = inspect(dir.path())?;
        assert_eq!(info["weapons"], json!(["WEAPON_DEMO"]));
        assert_eq!(info.get("buildError"), Some(&Value::Null));
        let destination = dir.path().join("export");
        project.build(dir.path(), &destination, Default::default())?;
        let files = info["files"].as_array().unwrap();
        assert!(files.contains(&json!("cl_weaponnames.lua")));
        assert!(files.contains(&json!("fxmanifest.lua")));
        assert!(!files.contains(&json!("INSTALL.md")));
        for file in files {
            let name = file.as_str().unwrap();
            let text = fs::read_to_string(destination.join(name))?;
            assert_eq!(
                invoke(dir.path(), "preview_file", name)["content"][0]["text"],
                text
            );
        }
        assert_eq!(
            invoke(dir.path(), "preview_file", "missing")["isError"],
            true
        );
        assert_eq!(WeaponPackProject::load(dir.path())?, project);
        Ok(())
    }
}
