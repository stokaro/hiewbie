use super::*;

fn server(directory: &Path) -> (Server<'_>, Receiver<Event>) {
    let (events, inbox) = mpsc::channel();
    let server = Server {
        directory,
        process: None,
        events,
        editor: None,
        connection: 0,
        next: 1,
        waiting: HashMap::new(),
        older: false,
        client: String::new(),
    };
    (server, inbox)
}

fn modern(id: u64, method: &str, mut params: Value) -> String {
    params["_meta"] = json!({
        VERSION_KEY: VERSION,
        CLIENT_KEY: {"name": "Example", "version": "1"},
        "io.modelcontextprotocol/clientCapabilities": {},
    });
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string()
}

#[test]
fn the_present_protocol_needs_no_handshake_and_names_its_version() {
    let folder = tempfile::tempdir().unwrap();
    let (mut server, _inbox) = server(folder.path());
    let answer = server
        .message(&modern(1, "server/discover", json!({})))
        .unwrap();
    assert_eq!(answer["id"], 1);
    let result = &answer["result"];
    assert_eq!(result["resultType"], "complete");
    assert_eq!(result["supportedVersions"], json!([VERSION]));
    assert!(result["capabilities"]["tools"].is_object());
    assert_eq!(server.client, "Example");

    let answer = server.message(&modern(2, "tools/list", json!({}))).unwrap();
    let result = &answer["result"];
    assert_eq!(
        (&result["resultType"], &result["cacheScope"]),
        (&json!("complete"), &json!("public"))
    );
    let tools = result["tools"].as_array().unwrap();
    for tool in tools {
        assert_eq!(tool["inputSchema"]["type"], "object", "{tool}");
        for name in tool["inputSchema"]["required"].as_array().unwrap() {
            assert!(
                tool["inputSchema"]["properties"][name.as_str().unwrap()].is_object(),
                "{tool}"
            );
        }
    }
    let writes: Vec<_> = tools
        .iter()
        .filter(|tool| tool["annotations"]["destructiveHint"] == true)
        .map(|tool| tool["name"].as_str().unwrap())
        .collect();
    assert_eq!(writes, ["propose_edit"]);

    // Another version, and a request without one.
    let other = modern(3, "tools/list", json!({})).replace(VERSION, "1900-01-01");
    let error = server.message(&other).unwrap()["error"].clone();
    assert_eq!(error["code"], UNSUPPORTED_VERSION);
    assert_eq!(
        error["data"],
        json!({"supported": [VERSION], "requested": "1900-01-01"})
    );
    let bare = r#"{"jsonrpc":"2.0","id":4,"method":"tools/list"}"#;
    assert_eq!(
        server.message(bare).unwrap()["error"]["code"],
        INVALID_PARAMS
    );
}

#[test]
fn an_older_client_begins_with_initialize() {
    let folder = tempfile::tempdir().unwrap();
    let (mut server, _inbox) = server(folder.path());
    for (wanted, given) in [
        ("2025-06-18", "2025-06-18"),
        ("2025-11-25", "2025-11-25"),
        ("2024-11-05", "2025-11-25"),
    ] {
        let line = json!({"jsonrpc": "2.0", "id": "a", "method": "initialize", "params": {
            "protocolVersion": wanted, "capabilities": {}, "clientInfo": {"name": "Old", "version": "1"},
        }});
        let answer = server.message(&line.to_string()).unwrap();
        assert_eq!(answer["id"], "a");
        assert_eq!(answer["result"]["protocolVersion"], given);
        assert_eq!(answer["result"]["serverInfo"]["name"], "hiewbie");
    }
    let ready = r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#;
    assert!(server.message(ready).is_none());
    let list = r#"{"jsonrpc":"2.0","id":5,"method":"tools/list"}"#;
    let answer = server.message(list).unwrap();
    assert!(answer["result"]["tools"].is_array());
    assert!(answer["result"].get("resultType").is_none());
    let ping = r#"{"jsonrpc":"2.0","id":6,"method":"ping"}"#;
    assert_eq!(server.message(ping).unwrap()["result"], json!({}));
}

#[test]
fn wrong_messages_get_the_errors_of_json_rpc() {
    let folder = tempfile::tempdir().unwrap();
    let (mut server, _inbox) = server(folder.path());
    for (line, code) in [
        ("{", PARSE_ERROR),
        ("[]", INVALID_REQUEST),
        (r#"{"id":1,"method":"ping"}"#, INVALID_REQUEST),
        (&modern(1, "resources/list", json!({})), METHOD_NOT_FOUND),
        (
            &modern(1, "tools/call", json!({"name": "save"})),
            INVALID_PARAMS,
        ),
        (
            &modern(1, "tools/call", json!({"name": "find", "arguments": 3})),
            INVALID_PARAMS,
        ),
    ] {
        let answer = server.message(line).unwrap();
        assert_eq!(answer["error"]["code"], code, "{line}");
    }
    // An answer, and a notification that it does not know.
    assert!(
        server
            .message(r#"{"jsonrpc":"2.0","id":1,"result":{}}"#)
            .is_none()
    );
    assert!(
        server
            .message(r#"{"jsonrpc":"2.0","method":"notifications/other"}"#)
            .is_none()
    );
}

#[test]
fn a_call_without_an_editor_says_what_the_user_has_to_do() {
    let folder = tempfile::tempdir().unwrap();
    let (mut server, _inbox) = server(folder.path());
    let call = modern(
        1,
        "tools/call",
        json!({"name": "session_state", "arguments": {}}),
    );
    let result = server.message(&call).unwrap()["result"].clone();
    assert_eq!(result["isError"], true);
    let text = result["content"][0]["text"].as_str().unwrap();
    assert!(
        text.contains("no_session") && text.contains("Share this session"),
        "{text}"
    );
    assert_eq!(result["structuredContent"]["error"]["code"], "no_session");
    assert!(server.waiting.is_empty());
}
