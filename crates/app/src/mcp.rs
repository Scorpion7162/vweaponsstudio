use anyhow::{Context, Result};
use serde_json::{Value, json};
use std::io::{self, BufRead, Read, Write};
use std::path::Path;
use vweapons_core::WeaponPackProject;

pub fn serve() -> Result<()> {
    let mut output = io::stdout().lock();
    for line in io::stdin().lock().lines() {
        let line = line?;
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(request) => respond(&request),
            Err(_) => Some(
                json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"Parse error"}}),
            ),
        };
        if let Some(reply) = reply {
            serde_json::to_writer(&mut output, &reply)?;
            writeln!(output)?;
            output.flush()?;
        }
    }
    Ok(())
}

fn respond(request: &Value) -> Option<Value> {
    let id = request.get("id")?;
    let params = &request["params"];
    let result = match request["method"].as_str() {
        Some("initialize") => {
            let version = params["protocolVersion"]
                .as_str()
                .filter(|v| {
                    matches!(
                        *v,
                        "2024-11-05" | "2025-03-26" | "2025-06-18" | "2025-11-25"
                    )
                })
                .unwrap_or("2025-11-25");
            json!({"protocolVersion":version,"capabilities":{"tools":{}},"serverInfo":{"name":"vweapons-studio","version":env!("CARGO_PKG_VERSION")}})
        }
        Some("ping") => json!({}),
        Some("tools/list") => json!({"tools":[
            {
                "name":"inspect_project",
                "description":"Read a saved vWeapons Studio project summary and validation diagnostics.",
                "inputSchema":{"type":"object","properties":{"folder":{"type":"string"}},"required":["folder"]},
                "annotations":{"readOnlyHint":true}
            },
            {
                "name":"preview_file",
                "description":"Read generated fxmanifest.lua or a metadata file from a saved project.",
                "inputSchema":{"type":"object","properties":{"folder":{"type":"string"},"file":{"type":"string"}},"required":["folder","file"]},
                "annotations":{"readOnlyHint":true}
            }
        ]}),
        Some("tools/call") => match call(params) {
            Ok(text) => json!({"content":[{"type":"text","text":text}]}),
            Err(error) => {
                json!({"isError":true,"content":[{"type":"text","text":format!("{error:#}")}]})
            }
        },
        _ => {
            return Some(
                json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"Method not found"}}),
            );
        }
    };
    Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
}

fn call(params: &Value) -> Result<String> {
    let arguments = &params["arguments"];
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
        let files = project.compile().unwrap_or_else(|e| {
            failure = Some(format!("{e:#}"));
            Default::default()
        });
        let build = std::rc::Rc::new((path, stamp, project, files));
        if failure.is_none() {
            LAST.with(|last| last.replace(Some(build.clone())));
        }
        build
    };
    let (_, _, project, files) = build.as_ref();
    match params["name"].as_str() {
        Some("inspect_project") => {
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
        Some("preview_file") => {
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
        _ => anyhow::bail!("Unknown tool"),
    }
}

pub struct LocalServer {
    server: std::sync::Arc<tiny_http::Server>,
    listener: Option<std::thread::JoinHandle<()>>,
}

impl LocalServer {
    pub fn start(port: u16) -> Result<Self> {
        // tiny_http wakes its own accept thread asynchronously on drop.
        let mut retries = 5;
        let socket = loop {
            match std::net::TcpListener::bind(("127.0.0.1", port)) {
                Ok(socket) => break socket,
                Err(e) if e.kind() == std::io::ErrorKind::AddrInUse && retries > 0 => {
                    retries -= 1;
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                Err(e) => {
                    return Err(e).with_context(|| format!("Could not start MCP on port {port}"));
                }
            }
        };
        let server = std::sync::Arc::new(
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
    let port = std::net::TcpListener::bind(("127.0.0.1", 0))?
        .local_addr()?
        .port();
    for _ in 0..20 {
        drop(LocalServer::start(port)?);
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
    let mut body = Vec::new();
    let read = io::Read::take(request.as_reader(), 65_537).read_to_end(&mut body);
    if read.is_err() || body.len() > 65_536 {
        let _ = request.respond(Response::empty(413));
        return;
    }
    let reply = match serde_json::from_slice::<Value>(&body) {
        Ok(request) => respond(&request),
        Err(_) => {
            Some(json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"Parse error"}}))
        }
    };
    if let Some(reply) = reply {
        let content_type = Header::from_bytes("Content-Type", "application/json").unwrap();
        let _ = request.respond(Response::from_string(reply.to_string()).with_header(content_type));
    } else {
        let _ = request.respond(Response::empty(202));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn negotiates_only_supported_protocol_versions() {
        for (requested, expected) in [("2025-03-26", "2025-03-26"), ("unknown", "2025-11-25")] {
            let reply=super::respond(&serde_json::json!({"id":1,"method":"initialize","params":{"protocolVersion":requested}})).unwrap();
            assert_eq!(reply["result"]["protocolVersion"], expected);
        }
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
        let invoke = |name: &str, file: &str| {
            let request = json!({"jsonrpc":"2.0","id":5,"method":"tools/call",
                "params":{"name":name,"arguments":{"folder":dir.path(),"file":file}}});
            respond(&request).unwrap()["result"].clone()
        };
        let info = invoke("inspect_project", "");
        assert!(
            info["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("WEAPON_DEMO")
        );
        let files = project.compile()?;
        for (name, text) in files {
            assert_eq!(invoke("preview_file", &name)["content"][0]["text"], text);
        }
        assert_eq!(invoke("preview_file", "missing")["isError"], true);
        assert_eq!(invoke("unknown", "")["isError"], true);
        assert_eq!(WeaponPackProject::load(dir.path())?, project);
        Ok(())
    }
}
