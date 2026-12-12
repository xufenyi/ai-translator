use std::{fs, time::Duration};

use ai_translator::{
    prompt::{DEFAULT_TEMPLATE, PromptError, PromptTemplate},
    secrets::{API_KEY_FILE, ApiKey, SecretError, SecretStore},
    settings::{
        Model, Optimization, Protocol, Provider, RecoveryNotice, Settings, SettingsError,
        SettingsStore,
    },
    translation::{
        CancellationToken, Finish, HttpFailure, IncompleteReason, TimeoutPhase, Timeouts,
        TranslationClient, TranslationError, TranslationRequest,
        endpoint::{EndpointError, resolve},
    },
};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    task::JoinHandle,
};

const FAKE_KEY: &str = "placeholder-test-only";

#[test]
fn recovers_invalid_fields_individually_and_keeps_explicit_no_shortcut() {
    let directory = tempfile::tempdir().unwrap();
    let document = json!({
        "version": 1,
        "general": {
            "launch_at_login": true, "idle_seconds": -2, "countdown_seconds": null,
            "watch_clipboard": false, "shortcuts": {"show_window": null, "translate": 42}
        },
        "providers": [
            {"id":"first", "name":"服务商", "base_url":"https://example.test/v1", "models":[
                {"id":"broken","name":null},
                {"id":"first-model","name":"sample","alias":"  示例  "},
                {"id":"duplicate","name":"sample"}
            ]},
            {"id":"second","name":"错误地址","base_url":"non-url"}
        ],
        "prompt_template": "模板损坏",
        "target_languages": [{"id":"en","name":"English","value":"英语"}],
        "additions": [{"id":"formal","name":"正式","value":"请使用正式语气。"}],
        "selection": {"provider":"missing","model":"missing","target_language":"missing","addition":"missing"}
    });
    fs::write(directory.path().join("settings.json"), document.to_string()).unwrap();
    let store = SettingsStore::new(directory.path());
    let loaded = store.load().unwrap();
    let settings = loaded.settings;
    assert!(settings.general.launch_at_login);
    assert!(!settings.general.watch_clipboard);
    assert_eq!(
        (
            settings.general.idle_seconds,
            settings.general.countdown_seconds
        ),
        (2, 5)
    );
    assert_eq!(settings.general.shortcuts.show_window, None);
    assert_eq!(
        settings.general.shortcuts.translate,
        Settings::default().general.shortcuts.translate
    );
    assert_eq!(settings.prompt_template, DEFAULT_TEMPLATE);
    assert_eq!(settings.providers.len(), 1);
    assert_eq!(settings.providers[0].models.len(), 1);
    assert_eq!(settings.selected_model().unwrap().1.display_name(), "示例");
    assert_eq!(settings.selected_mappings().unwrap().0.id, "en");
    assert_eq!(settings.selected_mappings().unwrap().1.value, "");
    assert!(loaded.notices.contains(&RecoveryNotice::SelectionRepaired));
    store.save(&settings).unwrap();
    let loaded = store.load().unwrap();
    assert!(loaded.notices.is_empty());
    assert_eq!(loaded.settings, settings);
}

#[test]
fn keeps_corrupt_file_until_explicit_save_and_protects_future_config() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("settings.json");
    let store = SettingsStore::new(directory.path());
    assert!(store.load().unwrap().settings.providers.is_empty());
    assert!(!path.exists());
    fs::write(&path, "{ incomplete").unwrap();
    let loaded = store.load().unwrap();
    assert_eq!(loaded.notices, [RecoveryNotice::InvalidDocument]);
    assert_eq!(fs::read_to_string(&path).unwrap(), "{ incomplete");
    store.save(&loaded.settings).unwrap();
    let backup = fs::read_dir(directory.path())
        .unwrap()
        .filter_map(Result::ok)
        .find(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with("settings.corrupt-")
        })
        .unwrap();
    assert_eq!(fs::read_to_string(backup.path()).unwrap(), "{ incomplete");
    assert!(store.load().unwrap().notices.is_empty());

    let newer = "{\"version\":3,\"future\":true}";
    fs::write(&path, newer).unwrap();
    assert!(matches!(
        store.load(),
        Err(SettingsError::UnsupportedVersion(3))
    ));
    assert!(matches!(
        store.save(&loaded.settings),
        Err(SettingsError::UnsupportedVersion(3))
    ));
    assert_eq!(fs::read_to_string(path).unwrap(), newer);
}

#[test]
fn upgrades_model_selection_and_sorts_and_deduplicates_names() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("settings.json");
    let store = SettingsStore::new(directory.path());
    let document = json!({
        "version": 1,
        "providers": [
            {"id":"a", "name":"Acme", "base_url":"https://example.test/v1", "models":[
                {"id":"keep/me.1", "name":" org/Name.1 ", "alias":"Alpha"},
                {"name":"org/name.1", "alias":"Alpha"},
                {"name":"third", "alias":"Zulu"},
                {"name":"org/Name.1", "alias":"Duplicate"}
            ]},
            {"id":"z", "name":"Zulu", "base_url":"https://example.test/v1", "models":[
                {"id":"keep/me.1", "name":"different"}
            ]},
            {"id":"duplicate-provider","name":" ACME ","base_url":"https://example.test/v1"}
        ],
        "selection":{"provider":"a","model":"keep/me.1"}
    });
    fs::write(&path, document.to_string()).unwrap();
    let loaded = store.load().unwrap();
    let settings = loaded.settings;
    assert_eq!(
        settings
            .providers
            .iter()
            .map(|provider| provider.id.as_str())
            .collect::<Vec<_>>(),
        ["z", "a"]
    );
    let (provider, model) = settings.selected_model().unwrap();
    assert_eq!(provider.id, "a");
    assert_eq!(model.name, "org/Name.1");
    assert_eq!(
        provider
            .models
            .iter()
            .map(|model| model.name.as_str())
            .collect::<Vec<_>>(),
        ["third", "org/Name.1", "org/name.1"]
    );
    store.update(|_| {}).unwrap();
    let saved: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    assert_eq!(saved["version"], 2);
    assert_eq!(saved["selection"]["model"], "org/Name.1");
    assert_eq!(saved["providers"][1]["id"], "a");
    assert!(saved["providers"][1]["models"][0].get("id").is_none());
    assert_eq!(store.load().unwrap().settings, settings);
}

#[test]
fn stores_secrets_separately_and_preserves_concurrent_updates() {
    let directory = tempfile::tempdir().unwrap();
    let store = SecretStore::new(directory.path());
    assert!(store.get("first").unwrap().is_none());
    let path = directory.path();
    std::thread::scope(|scope| {
        for (id, value) in [("first", FAKE_KEY), ("second", "a-different-mock-key")] {
            scope.spawn(move || {
                SecretStore::new(path)
                    .set(id, ApiKey::new(value.into()).unwrap())
                    .unwrap()
            });
        }
    });
    let encrypted_path = path.join(API_KEY_FILE);
    let mut encrypted = fs::read(&encrypted_path).unwrap();
    assert!(
        !encrypted
            .windows(FAKE_KEY.len())
            .any(|window| window == FAKE_KEY.as_bytes())
    );
    assert!(store.get("first").unwrap().is_some());
    assert!(store.get("second").unwrap().is_some());
    assert!(store.remove("second").unwrap());
    assert!(store.get("second").unwrap().is_none());
    assert!(store.get("first").unwrap().is_some());

    encrypted = fs::read(&encrypted_path).unwrap();
    *encrypted.last_mut().unwrap() ^= 1;
    fs::write(&encrypted_path, &encrypted).unwrap();
    assert!(matches!(store.get("first"), Err(SecretError::InvalidVault)));
    assert!(matches!(
        store.set("first", ApiKey::new("replacement".into()).unwrap()),
        Err(SecretError::InvalidVault)
    ));
    assert_eq!(fs::read(encrypted_path).unwrap(), encrypted);
    assert!(matches!(
        ApiKey::new("broken\r\nkey".into()),
        Err(SecretError::InvalidApiKey)
    ));
}

#[test]
fn validates_two_tag_pairs_and_renders_in_one_pass() {
    let template = PromptTemplate::parse(DEFAULT_TEMPLATE).unwrap();
    let source = "  原文 {{addition}}\n<translate>literal</translate>\n";
    let result = template.render("{{input}}", "{{target_language}}", source);
    assert!(result.contains(source));
    assert!(result.contains("{{target_language}}"));
    assert!(result.contains("{{input}}"));
    let single_pair = DEFAULT_TEMPLATE.replace("<translate></translate>", "标签");
    assert!(matches!(
        PromptTemplate::parse(&single_pair),
        Err(PromptError::Tags)
    ));
    let misplaced =
        "{{input}}{{target_language}}{{addition}}<translate></translate><translate></translate>";
    assert!(matches!(
        PromptTemplate::parse(misplaced),
        Err(PromptError::InputPosition)
    ));
    let old = DEFAULT_TEMPLATE.replace("{{addition}}", "{{additional_requirements}}");
    assert!(matches!(
        PromptTemplate::parse(&old),
        Err(PromptError::UnknownVariable)
    ));
    let nested =
        "{{target_language}}{{addition}}<translate><translate>{{input}}</translate></translate>";
    assert!(matches!(
        PromptTemplate::parse(nested),
        Err(PromptError::Tags)
    ));
}

#[test]
fn accepts_base_and_full_paths_and_rejects_unsafe_or_mismatched_urls() {
    assert_eq!(
        resolve(" https://example.test/api/v1/ ", Protocol::Responses)
            .unwrap()
            .as_str(),
        "https://example.test/api/v1/responses"
    );
    assert_eq!(
        resolve(
            "https://example.test/api%20name/chat/completions/",
            Protocol::ChatCompletions
        )
        .unwrap()
        .as_str(),
        "https://example.test/api%20name/chat/completions"
    );
    assert!(resolve("http://[::1]:8080/", Protocol::Responses).is_ok());
    assert_eq!(
        resolve("http://127.0.0.1.example.test", Protocol::Responses),
        Err(EndpointError::Transport)
    );
    assert_eq!(
        resolve(
            "https://example.test/v1/responses",
            Protocol::ChatCompletions
        ),
        Err(EndpointError::WrongProtocol)
    );
    assert_eq!(
        resolve(
            "https://someone@example.test/v1?key=secret#part",
            Protocol::Responses
        ),
        Err(EndpointError::ExtraParts)
    );
}

#[tokio::test]
async fn responses_stream_works_from_saved_config_with_wrong_content_type_and_split_utf8() {
    let stream = concat!(
        "\u{feff}: keepalive\r\n",
        "event: response.output_text.delta\r\n",
        "data: {\"delta\":\r\n",
        "data: \"译\"}\r\n\r\n",
        "data: {\"type\":\"response.reasoning_text.delta\",\"delta\":\"omit\"}\n",
        "data: {\"type\":\"response.output_text.delta\",\"delta\":\"文😀\"}\n",
        "data: {\"type\":\"response.completed\",\"response\":{\"output_text\":\"no duplicate\"}}\n"
    );
    let split = stream.find('😀').unwrap() + 2;
    let (url, server) = serve(vec![Reply::parts(
        "application/json",
        vec![&stream.as_bytes()[..split], &stream.as_bytes()[split..]],
    )])
    .await;
    let directory = tempfile::tempdir().unwrap();
    let store = SettingsStore::new(directory.path());
    store
        .save(&configured(url, Protocol::Responses, Optimization::Generic))
        .unwrap();
    let secrets = SecretStore::new(store.directory());
    secrets
        .set("provider", ApiKey::new(FAKE_KEY.into()).unwrap())
        .unwrap();
    let settings = store.load().unwrap().settings;
    let request = TranslationRequest::from_settings(&settings, &secrets, "  original\n").unwrap();
    let (finish, text) = translate(&request).await;
    assert_eq!(finish.unwrap(), Finish::Completed);
    assert_eq!(text, "译文😀");
    let requests = server.await.unwrap();
    assert_eq!(requests[0].path, "/v1/responses");
    assert_eq!(requests[0].auth, format!("Bearer {FAKE_KEY}"));
    assert_eq!(requests[0].body["store"], false);
    assert!(
        requests[0].body["input"]
            .as_str()
            .unwrap()
            .contains("  original\n")
    );
    assert!(requests[0].body.get("reasoning").is_none());
}

#[tokio::test]
async fn compatible_chat_supports_json_lines_and_preserves_only_first_choice() {
    let reply = Reply::text(
        200,
        "text/event-stream",
        concat!(
            "{\"choices\":[{\"index\":1,\"delta\":{\"content\":\"omit\"}},{\"index\":0,\"delta\":{\"content\":\"first \"}}]}\n",
            "{\"choices\":[{\"index\":0,\"delta\":{\"reasoning_content\":\"omit\",\"content\":[{\"text\":\"second\"}]}}]}\n",
            "{\"choices\":[{\"index\":0,\"finish_reason\":\"stop\"}]}\n"
        ),
    );
    let (url, server) = serve(vec![reply]).await;
    let request = request(url, Protocol::ChatCompletions, Optimization::Generic);
    let (finish, text) = translate(&request).await;
    assert_eq!(finish.unwrap(), Finish::Completed);
    assert_eq!(text, "first second");
    let requests = server.await.unwrap();
    assert_eq!(requests[0].path, "/v1/chat/completions");
    assert_eq!(requests[0].body["messages"][0]["role"], "user");
}

#[tokio::test]
async fn ordinary_json_is_supported_on_both_protocols() {
    for (protocol, body) in [
        (
            Protocol::Responses,
            r#"{"status":"completed","output":[{"type":"reasoning","content":[{"text":"omit"}]},{"type":"message","content":[{"type":"output_text","text":"plain"}]}]}"#,
        ),
        (
            Protocol::ChatCompletions,
            r#"{"choices":[{"message":{"content":"plain","reasoning_content":"omit"},"finish_reason":"stop"}]}"#,
        ),
    ] {
        let (url, server) = serve(vec![Reply::text(200, "", body)]).await;
        let (finish, text) = translate(&request(url, protocol, Optimization::Generic)).await;
        assert_eq!(finish.unwrap(), Finish::Completed);
        assert_eq!(text, "plain");
        server.await.unwrap();
    }
}

#[tokio::test]
async fn retries_only_explicit_rejection_of_the_parameter_and_only_once() {
    let rejection = Reply::text(
        400,
        "application/json",
        r#"{"error":{"code":"unsupported_parameter","param":"enable_thinking"}}"#,
    );
    let plain = Reply::text(
        200,
        "application/json",
        r#"{"choices":[{"message":{"content":"ok"},"finish_reason":"stop"}]}"#,
    );
    let (url, server) = serve(vec![rejection.clone(), plain]).await;
    let (finish, text) = translate(&request(
        url,
        Protocol::ChatCompletions,
        Optimization::AlibabaCloud,
    ))
    .await;
    assert_eq!(finish.unwrap(), Finish::Completed);
    assert_eq!(text, "ok");
    let requests = server.await.unwrap();
    assert_eq!(requests[0].body["enable_thinking"], false);
    assert!(requests[1].body.get("enable_thinking").is_none());
    assert_eq!(requests[0].body["messages"], requests[1].body["messages"]);

    let (url, server) = serve(vec![rejection.clone(), rejection]).await;
    let (finish, _) = translate(&request(
        url,
        Protocol::ChatCompletions,
        Optimization::AlibabaCloud,
    ))
    .await;
    assert!(matches!(
        finish,
        Err(TranslationError::Http { status: 400, .. })
    ));
    assert_eq!(server.await.unwrap().len(), 2);

    for (status, kind) in [
        (400, HttpFailure::Rejected),
        (401, HttpFailure::Authentication),
        (429, HttpFailure::RateLimit),
    ] {
        let (url, server) = serve(vec![Reply::text(status, "", r#"{"error":{"code":"unsupported_parameter","param":"different_field","message":"Do not display this server body"}}"#)]).await;
        let (finish, _) = translate(&request(
            url,
            Protocol::ChatCompletions,
            Optimization::AlibabaCloud,
        ))
        .await;
        let error = finish.unwrap_err();
        assert!(
            matches!(error, TranslationError::Http { status: actual, kind: actual_kind } if actual == status && actual_kind == kind)
        );
        assert!(!error.to_string().contains("Do not display"));
        assert_eq!(server.await.unwrap().len(), 1);
    }
}

#[tokio::test]
async fn reports_truncated_and_disconnected_results_without_losing_partial_text() {
    for (protocol, body, reason) in [
        (
            Protocol::Responses,
            "data: {\"type\":\"response.output_text.delta\",\"delta\":\"partial\"}\n\ndata: {\"type\":\"response.incomplete\",\"response\":{\"incomplete_details\":{\"reason\":\"max_output_tokens\"}}}\n\n",
            IncompleteReason::OutputLimit,
        ),
        (
            Protocol::ChatCompletions,
            "data: {\"choices\":[{\"delta\":{\"content\":\"partial\"},\"finish_reason\":\"length\"}]}\n\n",
            IncompleteReason::OutputLimit,
        ),
        (
            Protocol::ChatCompletions,
            "data: {\"choices\":[{\"delta\":{\"content\":\"partial\"}}]}\n\n",
            IncompleteReason::EndWithoutCompletion,
        ),
    ] {
        let (url, server) = serve(vec![Reply::text(200, "text/event-stream", body)]).await;
        let (finish, text) = translate(&request(url, protocol, Optimization::Generic)).await;
        assert_eq!(finish.unwrap(), Finish::Incomplete(reason));
        assert_eq!(text, "partial");
        server.await.unwrap();
    }
}

#[tokio::test]
async fn cancellation_is_terminal_even_if_another_delta_is_buffered() {
    let reply = Reply::text(
        200,
        "text/event-stream",
        concat!(
            "data: {\"type\":\"response.output_text.delta\",\"delta\":\"first\"}\n\n",
            "data: {\"type\":\"response.output_text.delta\",\"delta\":\"second\"}\n\n",
            "data: {\"type\":\"response.completed\"}\n\n"
        ),
    );
    let (url, server) = serve(vec![reply]).await;
    let translation = request(url, Protocol::Responses, Optimization::Generic);
    let cancel = CancellationToken::new();
    let mut text = String::new();
    let finish = TranslationClient::new(Timeouts::default())
        .unwrap()
        .translate(&translation, &cancel, |delta| {
            text.push_str(delta);
            cancel.cancel();
        })
        .await
        .unwrap();
    assert_eq!(finish, Finish::Cancelled);
    assert_eq!(text, "first");
    server.await.unwrap();

    let not_connected = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let request = request(
        format!("http://{}/v1", not_connected.local_addr().unwrap()),
        Protocol::Responses,
        Optimization::Generic,
    );
    let finish = TranslationClient::new(Timeouts::default())
        .unwrap()
        .translate(&request, &cancel, |_| panic!("cancelled before sending"))
        .await
        .unwrap();
    assert_eq!(finish, Finish::Cancelled);
    assert!(
        tokio::time::timeout(Duration::from_millis(40), not_connected.accept())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn first_text_timeout_covers_a_stream_that_only_sends_heartbeats() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        read_request(&mut socket).await;
        socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n3\r\n:\n\n\r\n").await.unwrap();
        tokio::time::sleep(Duration::from_secs(1)).await;
    });
    let client = TranslationClient::new(Timeouts {
        first_text: Duration::from_millis(200),
        ..Timeouts::default()
    })
    .unwrap();
    let request = request(
        format!("http://{address}/v1"),
        Protocol::Responses,
        Optimization::Generic,
    );
    let result = client
        .translate(&request, &CancellationToken::new(), |_| {
            panic!("heartbeats are not text")
        })
        .await;
    assert!(matches!(
        result,
        Err(TranslationError::Timeout(TimeoutPhase::FirstText))
    ));
    server.abort();
}

#[tokio::test]
async fn idle_timeout_preserves_received_text() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        read_request(&mut socket).await;
        let event = "data: {\"type\":\"response.output_text.delta\",\"delta\":\"已有部分\"}\n\n";
        let chunk = format!(
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n{event}\r\n",
            event.len()
        );
        socket.write_all(chunk.as_bytes()).await.unwrap();
        tokio::time::sleep(Duration::from_secs(1)).await;
    });
    let client = TranslationClient::new(Timeouts {
        read_idle: Duration::from_millis(250),
        ..Timeouts::default()
    })
    .unwrap();
    let mut text = String::new();
    let request = request(
        format!("http://{address}/v1"),
        Protocol::Responses,
        Optimization::Generic,
    );
    let result = client
        .translate(&request, &CancellationToken::new(), |delta| {
            text.push_str(delta)
        })
        .await;
    assert!(matches!(
        result,
        Err(TranslationError::Timeout(TimeoutPhase::ReadIdle))
    ));
    assert_eq!(text, "已有部分");
    server.abort();
}

#[tokio::test]
async fn redirects_are_returned_without_sending_the_request_again() {
    let source = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = source.local_addr().unwrap();
    let destination = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let other = destination.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let (mut socket, _) = source.accept().await.unwrap();
        read_request(&mut socket).await;
        socket.write_all(format!(
            "HTTP/1.1 307 Temporary Redirect\r\nLocation: http://{other}/responses\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        ).as_bytes()).await.unwrap();
    });
    let (result, _) = translate(&request(
        format!("http://{address}/v1"),
        Protocol::Responses,
        Optimization::Generic,
    ))
    .await;
    assert!(matches!(
        result,
        Err(TranslationError::Http { status: 307, .. })
    ));
    assert!(
        tokio::time::timeout(Duration::from_millis(40), destination.accept())
            .await
            .is_err()
    );
    server.await.unwrap();
}

fn configured(base_url: String, protocol: Protocol, optimization: Optimization) -> Settings {
    let mut settings = Settings::default();
    settings.providers.push(Provider {
        id: "provider".into(),
        name: "Local mock".into(),
        base_url,
        protocol,
        optimization,
        optimize: true,
        models: vec![Model {
            name: "qwen3.5-plus".into(),
            alias: None,
        }],
    });
    settings.repair_selection();
    settings
}

fn request(base_url: String, protocol: Protocol, optimization: Optimization) -> TranslationRequest {
    TranslationRequest::with_key(
        &configured(base_url, protocol, optimization),
        "original",
        ApiKey::new(FAKE_KEY.into()).unwrap(),
    )
    .unwrap()
}

async fn translate(request: &TranslationRequest) -> (Result<Finish, TranslationError>, String) {
    let mut text = String::new();
    let finish = TranslationClient::new(Timeouts::default())
        .unwrap()
        .translate(request, &CancellationToken::new(), |delta| {
            text.push_str(delta)
        })
        .await;
    (finish, text)
}

#[derive(Clone)]
struct Reply {
    status: u16,
    mime: String,
    chunks: Vec<Vec<u8>>,
}

impl Reply {
    fn text(status: u16, mime: &str, body: &str) -> Self {
        Self {
            status,
            mime: mime.into(),
            chunks: vec![body.as_bytes().to_vec()],
        }
    }

    fn parts(mime: &str, parts: Vec<&[u8]>) -> Self {
        Self {
            status: 200,
            mime: mime.into(),
            chunks: parts.into_iter().map(<[u8]>::to_vec).collect(),
        }
    }

    async fn send(self, socket: &mut TcpStream) {
        let mime = if self.mime.is_empty() {
            String::new()
        } else {
            format!("Content-Type: {}\r\n", self.mime)
        };
        let headers = format!(
            "HTTP/1.1 {} Status\r\n{mime}Transfer-Encoding: chunked\r\nConnection: close\r\n\r\n",
            self.status
        );
        socket.write_all(headers.as_bytes()).await.unwrap();
        for part in self.chunks {
            if !part.is_empty() {
                let mut bytes = format!("{:x}\r\n", part.len()).into_bytes();
                bytes.extend_from_slice(&part);
                bytes.extend_from_slice(b"\r\n");
                if socket.write_all(&bytes).await.is_err() {
                    return;
                }
            }
        }
        let _ = socket.write_all(b"0\r\n\r\n").await;
    }
}

struct Request {
    path: String,
    auth: String,
    body: Value,
}

async fn serve(replies: Vec<Reply>) -> (String, JoinHandle<Vec<Request>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        let mut requests = Vec::new();
        for reply in replies {
            let (mut socket, _) = tokio::time::timeout(Duration::from_secs(3), listener.accept())
                .await
                .unwrap()
                .unwrap();
            requests.push(read_request(&mut socket).await);
            reply.send(&mut socket).await;
        }
        requests
    });
    (format!("http://{address}/v1"), task)
}

async fn read_request(socket: &mut TcpStream) -> Request {
    let mut reader = BufReader::new(socket);
    let mut line = String::new();
    reader.read_line(&mut line).await.unwrap();
    let path = line.split_whitespace().nth(1).unwrap().to_owned();
    let mut length = 0;
    let mut auth = String::new();
    loop {
        line.clear();
        if reader.read_line(&mut line).await.unwrap() == 0 || line == "\r\n" {
            break;
        }
        if let Some((header, value)) = line.split_once(':') {
            if header.eq_ignore_ascii_case("content-length") {
                length = value.trim().parse().unwrap();
            }
            if header.eq_ignore_ascii_case("authorization") {
                auth = value.trim().to_owned();
            }
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).await.unwrap();
    let body = serde_json::from_slice(&body).unwrap();
    Request { path, auth, body }
}
