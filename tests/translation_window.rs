use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    process::Command,
    thread,
    time::{Duration, Instant},
};

use ai_translator::{
    secrets::{ApiKey, SecretStore},
    settings::{Model, Optimization, Protocol, Provider, Settings, SettingsStore},
};
use serde_json::{Value, json};

const KEY: &str = "local-desktop-test";

#[test]
#[ignore = "requires a desktop session and writes synthetic text to the system clipboard"]
fn translates_from_the_desktop_with_a_local_mock() {
    let directory = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let address = listener.local_addr().unwrap();
    let mut settings = Settings::default();
    settings.general.idle_seconds = 1;
    settings.general.countdown_seconds = 3;
    settings.providers.push(Provider {
        id: "local".into(),
        name: "Local".into(),
        base_url: format!("http://{address}/v1"),
        protocol: Protocol::ChatCompletions,
        optimization: Optimization::Generic,
        optimize: false,
        models: vec![Model {
            name: "mock/model.1".into(),
            alias: None,
        }],
    });
    SettingsStore::new(directory.path())
        .save(&settings)
        .unwrap();
    SecretStore::new(directory.path())
        .set("local", ApiKey::new(KEY.into()).unwrap())
        .unwrap();

    let mut app = Command::new(env!("CARGO_BIN_EXE_ai-translator"))
        .arg("--translation-smoke-test")
        .arg(directory.path())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(18);
    let mut requests = Vec::new();
    let status = loop {
        match listener.accept() {
            Ok((socket, _)) => requests.push(reply(socket)),
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {}
            Err(error) => {
                let _ = app.kill();
                let _ = app.wait();
                panic!("{error}");
            }
        }
        if let Some(status) = app.try_wait().unwrap() {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = app.kill();
            let _ = app.wait();
            panic!("desktop smoke test timed out");
        }
        thread::sleep(Duration::from_millis(10));
    };
    assert!(status.success(), "{status}");
    assert_eq!(requests.len(), 2);
    for (request, source) in requests
        .into_iter()
        .zip(["Hello, mock!", "Automatic, mock!"])
    {
        let request = request.unwrap();
        assert_eq!(request["model"], "mock/model.1");
        let content = request["messages"][0]["content"].as_str().unwrap();
        assert!(content.contains(source));
        assert!(!content.contains("<translate>ni</translate>"));
    }
}

fn reply(socket: TcpStream) -> std::io::Result<Value> {
    socket.set_read_timeout(Some(Duration::from_secs(2)))?;
    socket.set_write_timeout(Some(Duration::from_secs(2)))?;
    let mut reader = BufReader::new(socket);
    let mut line = String::new();
    reader.read_line(&mut line)?;
    assert!(line.starts_with("POST /v1/chat/completions "));
    let mut length = 0;
    let mut authenticated = false;
    loop {
        line.clear();
        if reader.read_line(&mut line)? == 0 || line == "\r\n" {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            if name.eq_ignore_ascii_case("content-length") {
                length = value.trim().parse().unwrap();
            }
            if name.eq_ignore_ascii_case("authorization") {
                authenticated = value.trim() == format!("Bearer {KEY}");
            }
        }
    }
    assert!(authenticated);
    let mut body = vec![0; length];
    reader.read_exact(&mut body)?;
    let request: Value = serde_json::from_slice(&body)?;
    let delayed = request["messages"][0]["content"]
        .as_str()
        .is_some_and(|content| content.contains("Automatic, mock!"));
    let stream = reader.get_mut();
    let suspension = json!({"choices":[{"index":0,"delta":{"content":"模拟"}}]});
    let completion =
        json!({"choices":[{"index":0,"delta":{"content":"译文"},"finish_reason":"stop"}]});
    let first = format!("data: {suspension}\n\n");
    let rest = format!("data: {completion}\n\ndata: [DONE]\n\n");
    write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{first}",
        first.len() + rest.len()
    )?;
    stream.flush()?;
    if delayed {
        thread::sleep(Duration::from_millis(450));
        // The application can close the connection as soon as the user stops.
        let _ = stream.write_all(rest.as_bytes());
    } else {
        stream.write_all(rest.as_bytes())?;
    }
    Ok(request)
}
