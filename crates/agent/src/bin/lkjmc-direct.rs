//! Loader-agnostic TCP ingress. Wake on login or transfer; sleeping status pings report
//! reality without starting a VM. The backend authenticates licensed clients.
use anyhow::{Context, Result, ensure};
use clap::Parser;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{net::SocketAddr, path::PathBuf, sync::Arc, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::Semaphore,
};
use uuid::Uuid;

#[derive(Parser)]
struct Args {
    #[arg(long)]
    config: PathBuf,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    core_url: String,
    routes: Vec<Route>,
}
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Route {
    server_id: Uuid,
    listen: SocketAddr,
    public_address: String,
    credential_file: PathBuf,
}
struct Gate {
    route: Route,
    core: String,
    token: String,
    http: reqwest::Client,
    limit: Semaphore,
}
impl Gate {
    async fn route(&self, wake: bool) -> Result<Value> {
        let result = self
            .http
            .post(format!(
                "{}/internal/v1/direct/{}",
                self.core, self.route.server_id
            ))
            .bearer_auth(&self.token)
            .json(&json!({"wake":wake,"public_address":self.route.public_address}))
            .send()
            .await?;
        ensure!(
            result.status().is_success(),
            "Core could not authorize this ingress route"
        );
        Ok(result.json().await?)
    }
}
fn varint(mut value: u32, out: &mut Vec<u8>) {
    loop {
        let byte = (value & 127) as u8;
        value >>= 7;
        out.push(byte | if value > 0 { 128 } else { 0 });
        if value == 0 {
            return;
        }
    }
}
fn take_varint(data: &[u8], offset: &mut usize) -> Result<u32> {
    let mut value = 0u32;
    for shift in (0..35).step_by(7) {
        let byte = *data.get(*offset).context("Truncated VarInt")?;
        *offset += 1;
        ensure!(shift < 28 || byte <= 15, "VarInt overflow");
        value |= ((byte & 127) as u32) << shift;
        if byte & 128 == 0 {
            return Ok(value);
        }
    }
    anyhow::bail!("Oversized VarInt")
}
async fn packet(stream: &mut TcpStream) -> Result<(Vec<u8>, Vec<u8>)> {
    let mut prefix = Vec::new();
    let mut length = 0;
    for shift in (0..35).step_by(7) {
        let byte = stream.read_u8().await?;
        prefix.push(byte);
        ensure!(shift < 28 || byte <= 15, "Packet length overflow");
        length |= ((byte & 127) as usize) << shift;
        if byte & 128 == 0 {
            ensure!(
                length > 0 && length <= 8192,
                "Invalid handshake frame length"
            );
            let mut body = vec![0; length];
            stream.read_exact(&mut body).await?;
            let mut frame = prefix;
            frame.extend(&body);
            return Ok((frame, body));
        }
    }
    anyhow::bail!("Oversized handshake")
}
fn handshake(body: &[u8]) -> Result<(u32, u32)> {
    let mut offset = 0;
    ensure!(take_varint(body, &mut offset)? == 0, "Expected a handshake");
    let protocol = take_varint(body, &mut offset)?;
    let size = take_varint(body, &mut offset)? as usize;
    // Forge/NeoForge append loader markers to the host string. Preserve every byte.
    ensure!(
        size <= 2048 && body.len() >= offset + size + 3,
        "Invalid handshake address"
    );
    offset += size + 2;
    let state = take_varint(body, &mut offset)?;
    ensure!(
        offset == body.len() && matches!(state, 1..=3),
        "Invalid handshake state"
    );
    Ok((protocol, state))
}
async fn send_json(stream: &mut TcpStream, id: u32, value: &Value) -> Result<()> {
    let data = serde_json::to_vec(value)?;
    let mut body = Vec::new();
    varint(id, &mut body);
    varint(data.len() as u32, &mut body);
    body.extend(data);
    let mut frame = Vec::new();
    varint(body.len() as u32, &mut frame);
    frame.extend(body);
    stream.write_all(&frame).await?;
    Ok(())
}
fn wake_message(route: &Value) -> String {
    match route["state"].as_str().unwrap_or("unavailable") {
        "starting" => format!(
            "Starting Minecraft (startup limit: {} seconds). Reconnect in 10 seconds.",
            route["startup_timeout_seconds"].as_u64().unwrap_or(600)
        ),
        "waiting" => "Waiting to start Minecraft. Check lkjmc status and reconnect shortly.".into(),
        "sleeping" => {
            "Server is sleeping. Connect to wake it, then reconnect when it is ready.".into()
        }
        "error" => "Minecraft startup failed. Ask the server owner to inspect its logs.".into(),
        "stopping" => "Server is saving and stopping. Reconnect shortly.".into(),
        _ => "Server is unavailable. Check its lkjmc status.".into(),
    }
}
async fn connection(mut stream: TcpStream, gate: Arc<Gate>) -> Result<()> {
    let permit = gate.limit.try_acquire().context("Ingress is busy")?;
    let (frame, body) = tokio::time::timeout(Duration::from_secs(5), packet(&mut stream)).await??;
    let (protocol, state) = handshake(&body)?;
    let route = gate
        .route(matches!(state, 2 | 3))
        .await
        .unwrap_or(json!({"state":"unavailable"}));
    if route["ready"] == true {
        let address: SocketAddr = route["backend"]
            .as_str()
            .context("Missing backend")?
            .parse()?;
        ensure!(
            matches!(address.ip(),std::net::IpAddr::V4(ip) if ip.is_private())
                && address.port() == 25565,
            "Backend must use the private tenant port"
        );
        let mut backend =
            tokio::time::timeout(Duration::from_secs(5), TcpStream::connect(address)).await??;
        backend.write_all(&frame).await?;
        // Pass the complete mod-loader handshake and subsequent traffic untouched.
        tokio::io::copy_bidirectional(&mut stream, &mut backend).await?;
    } else if state == 1 {
        let (_, request) =
            tokio::time::timeout(Duration::from_secs(5), packet(&mut stream)).await??;
        ensure!(request == [0], "Expected a status request");
        send_json(&mut stream,0,&json!({"version":{"name":route["state"],"protocol":protocol},"players":{"online":0,"max":0},"description":{"text":wake_message(&route)}})).await?;
        if let Ok(Ok((_, ping))) =
            tokio::time::timeout(Duration::from_secs(5), packet(&mut stream)).await
        {
            if ping.len() == 9 && ping[0] == 1 {
                let mut response = vec![9];
                response.extend(ping);
                stream.write_all(&response).await?;
            }
        }
    } else {
        // Login disconnect is a JSON text component before encryption for these
        // versions. Do not hold a Forge login socket through a multi-minute boot.
        send_json(&mut stream, 0, &json!({"text":wake_message(&route)})).await?;
    }
    drop(permit);
    Ok(())
}
#[tokio::main]
async fn main() -> Result<()> {
    let config: Config = serde_json::from_slice(&std::fs::read(Args::parse().config)?)?;
    let url = reqwest::Url::parse(&config.core_url)?;
    ensure!(
        url.scheme() == "https" || url.scheme() == "http" && url.host_str() == Some("127.0.0.1"),
        "Core requires HTTPS or loopback HTTP"
    );
    ensure!(
        url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none()
            && url.path() == "/",
        "Core must be an origin"
    );
    let http = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(8))
        .redirect(reqwest::redirect::Policy::none())
        .build()?;
    let mut ids = std::collections::BTreeSet::new();
    let mut binds = std::collections::BTreeSet::new();
    let mut tasks = Vec::new();
    for route in config.routes {
        ensure!(
            ids.insert(route.server_id) && binds.insert(route.listen),
            "Duplicate ingress route"
        );
        let token = std::fs::read_to_string(&route.credential_file)?
            .trim()
            .to_owned();
        ensure!(!token.is_empty(), "Empty ingress credential");
        let gate = Arc::new(Gate {
            route,
            core: config.core_url.trim_end_matches('/').into(),
            token,
            http: http.clone(),
            limit: Semaphore::new(128),
        });
        gate.route(false).await?; // Validate the scoped credential and publish the direct address.
        let listener = TcpListener::bind(gate.route.listen).await?;
        tasks.push(tokio::spawn(async move {
            loop {
                let (stream, _) = listener.accept().await?;
                let gate = gate.clone();
                tokio::spawn(async move {
                    let _ = connection(stream, gate).await;
                });
            }
            #[allow(unreachable_code)]
            Ok::<(), anyhow::Error>(())
        }));
    }
    ensure!(!tasks.is_empty(), "No direct routes configured");
    futures::future::try_join_all(tasks).await?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn loader_markers_are_preserved_and_malformed_frames_rejected() {
        let host = b"pack.example\0FML3\0";
        let mut body = vec![0];
        varint(767, &mut body);
        varint(host.len() as u32, &mut body);
        body.extend(host);
        body.extend(25593u16.to_be_bytes());
        for state in 0..=4 {
            let mut candidate = body.clone();
            candidate.push(state);
            let original = candidate.clone();
            if (1..=3).contains(&state) {
                assert_eq!(handshake(&candidate).unwrap(), (767, state.into()));
            } else {
                assert!(handshake(&candidate).is_err());
            }
            assert_eq!(candidate, original);
        }
        body.push(3);
        body.push(0);
        assert!(handshake(&body).is_err());
        assert!(take_varint(&[255; 5], &mut 0).is_err());
    }
    async fn fake_core() -> (String, tokio::task::JoinHandle<Value>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let task = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut raw = Vec::new();
            let mut buffer = [0; 1024];
            let end = loop {
                let n = stream.read(&mut buffer).await.unwrap();
                assert!(n > 0);
                raw.extend(&buffer[..n]);
                if let Some(end) = raw.windows(4).position(|v| v == b"\r\n\r\n") {
                    break end + 4;
                }
            };
            let headers = std::str::from_utf8(&raw[..end]).unwrap();
            let length: usize = headers
                .lines()
                .find_map(|line| {
                    line.to_ascii_lowercase()
                        .strip_prefix("content-length: ")
                        .map(|v| v.parse().unwrap())
                })
                .unwrap();
            while raw.len() < end + length {
                let n = stream.read(&mut buffer).await.unwrap();
                assert!(n > 0);
                raw.extend(&buffer[..n]);
            }
            let body: Value = serde_json::from_slice(&raw[end..end + length]).unwrap();
            let response =
                json!({"state":"starting","ready":false,"startup_timeout_seconds":600}).to_string();
            stream.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",response.len(),response).as_bytes()).await.unwrap();
            body
        });
        (format!("http://{address}"), task)
    }
    async fn gate_connection(
        state: u8,
    ) -> (
        TcpStream,
        tokio::task::JoinHandle<Result<()>>,
        tokio::task::JoinHandle<Value>,
    ) {
        let (core, request) = fake_core().await;
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let gate = Arc::new(Gate {
            route: Route {
                server_id: Uuid::new_v4(),
                listen: listener.local_addr().unwrap(),
                public_address: "pack.example:25593".into(),
                credential_file: PathBuf::new(),
            },
            core,
            token: "fixture-only".into(),
            http: reqwest::Client::builder().no_proxy().build().unwrap(),
            limit: Semaphore::new(2),
        });
        let mut client = TcpStream::connect(listener.local_addr().unwrap())
            .await
            .unwrap();
        let (stream, _) = listener.accept().await.unwrap();
        let task = tokio::spawn(connection(stream, gate));
        let host = b"pack.example\0FML3\0";
        let mut body = vec![0];
        varint(767, &mut body);
        varint(host.len() as u32, &mut body);
        body.extend(host);
        body.extend(25593u16.to_be_bytes());
        body.push(state);
        let mut frame = Vec::new();
        varint(body.len() as u32, &mut frame);
        frame.extend(body);
        client.write_all(&frame).await.unwrap();
        (client, task, request)
    }
    #[tokio::test]
    async fn login_and_transfer_request_wake_and_disconnect_while_starting() {
        for state in [2, 3] {
            let (mut client, task, request) = gate_connection(state).await;
            let (_, body) = packet(&mut client).await.unwrap();
            let mut offset = 0;
            assert_eq!(take_varint(&body, &mut offset).unwrap(), 0);
            let length = take_varint(&body, &mut offset).unwrap() as usize;
            let message: Value = serde_json::from_slice(&body[offset..offset + length]).unwrap();
            assert!(message["text"].as_str().unwrap().contains("600"));
            assert_eq!(request.await.unwrap()["wake"], true);
            task.await.unwrap().unwrap();
        }
    }
    #[tokio::test]
    async fn transfer_frame_preserves_loader_markers_and_following_traffic() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut client = TcpStream::connect(listener.local_addr().unwrap())
            .await
            .unwrap();
        let (mut stream, _) = listener.accept().await.unwrap();
        let host = b"pack.example\0FML3\0";
        let mut body = vec![0];
        varint(767, &mut body);
        varint(host.len() as u32, &mut body);
        body.extend(host);
        body.extend(25593u16.to_be_bytes());
        body.push(3);
        // A valid non-minimal length encoding must also survive unchanged.
        let mut frame = vec![body.len() as u8 | 128, 0];
        frame.extend(&body);
        client.write_all(&frame).await.unwrap();
        let following = [1, 0];
        client.write_all(&following).await.unwrap();
        let (forwarded, received) = packet(&mut stream).await.unwrap();
        assert_eq!(handshake(&received).unwrap(), (767, 3));
        assert_eq!(forwarded, frame);
        assert_eq!(received, body);
        let mut remaining = [0; 2];
        stream.read_exact(&mut remaining).await.unwrap();
        assert_eq!(remaining, following);
    }
    #[tokio::test]
    async fn status_ping_does_not_wake_and_pong_is_preserved() {
        let (mut client, task, request) = gate_connection(1).await;
        client.write_all(&[1, 0]).await.unwrap();
        let (_, body) = packet(&mut client).await.unwrap();
        let mut offset = 0;
        assert_eq!(take_varint(&body, &mut offset).unwrap(), 0);
        let length = take_varint(&body, &mut offset).unwrap() as usize;
        let status: Value = serde_json::from_slice(&body[offset..offset + length]).unwrap();
        assert!(
            status["description"]["text"]
                .as_str()
                .unwrap()
                .contains("Starting")
        );
        assert_eq!(request.await.unwrap()["wake"], false);
        let ping = [9, 1, 0, 1, 2, 3, 4, 5, 6, 7];
        client.write_all(&ping).await.unwrap();
        let (_, pong) = packet(&mut client).await.unwrap();
        assert_eq!(pong, &ping[1..]);
        task.await.unwrap().unwrap();
    }
    #[test]
    fn honest_startup_and_failure_responses() {
        assert!(
            wake_message(&json!({"state":"starting","startup_timeout_seconds":600}))
                .contains("600")
        );
        assert!(wake_message(&json!({"state":"error"})).contains("failed"));
        assert!(wake_message(&json!({"state":"sleeping"})).contains("sleeping"));
    }
}
