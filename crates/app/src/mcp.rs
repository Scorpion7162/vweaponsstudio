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
            let version = match params["protocolVersion"].as_str() {
                Some(v @ ("2024-11-05" | "2025-03-26" | "2025-06-18" | "2025-11-25")) => v,
                _ => "2025-11-25",
            };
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
    let project = WeaponPackProject::load(Path::new(folder))?;
    match params["name"].as_str() {
        Some("inspect_project") => {
            let files = project.compile();
            let result = json!({
                "name":project.name,
                "weapons":project.weapons.iter().map(|entry| entry.info.field("Name")).collect::<Vec<_>>(),
                "components":project.components.iter().map(|entry| entry.info.field("Name")).collect::<Vec<_>>(),
                "assets":project.assets,
                "warnings":project.validation_warnings(Path::new(folder)),
                "files":files.as_ref().ok().map(|entries| entries.keys().collect::<Vec<_>>()),
                "buildError":files.err().map(|error| format!("{error:#}")),
            });
            Ok(serde_json::to_string_pretty(&result)?)
        }
        Some("preview_file") => {
            let file = arguments["file"]
                .as_str()
                .context("Specify a generated file")?;
            project
                .compile()?
                .remove(file)
                .context("Generated file does not exist")
        }
        _ => anyhow::bail!("Unknown tool"),
    }
}

pub struct LocalServer {
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl LocalServer {
    pub fn start(port: u16) -> Result<Self> {
        use std::sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        };
        let server = tiny_http::Server::http(("127.0.0.1", port))
            .map_err(|error| anyhow::anyhow!("Could not start MCP on port {port}: {error}"))?;
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        std::thread::spawn(move || {
            while !stopped.load(Ordering::Relaxed) {
                if let Ok(Some(request)) =
                    server.recv_timeout(std::time::Duration::from_millis(250))
                {
                    handle_http(request, port);
                }
            }
        });
        Ok(Self { stop })
    }
}

impl Drop for LocalServer {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
    }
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
