use super::*;

#[test]
fn execute_batch_value_mapping_roundtrip() {
    // Supported variants map to the expected Parameter discriminants.
    assert!(matches!(
        value_to_parameter(&Value::Null),
        Ok(Parameter::Null)
    ));
    assert!(matches!(
        value_to_parameter(&Value::Bool(true)),
        Ok(Parameter::Boolean(true))
    ));
    assert!(matches!(
        value_to_parameter(&Value::Bool(false)),
        Ok(Parameter::Boolean(false))
    ));
    assert!(matches!(
        value_to_parameter(&Value::Int32(7)),
        Ok(Parameter::Integer(7))
    ));
    assert!(matches!(
        value_to_parameter(&Value::Int64(-1)),
        Ok(Parameter::Integer(-1))
    ));
    assert!(matches!(
        value_to_parameter(&Value::Double(1.5)),
        Ok(Parameter::Float(_))
    ));
    let s = Value::String("hello".into());
    assert!(matches!(value_to_parameter(&s), Ok(Parameter::String(_))));

    // Int32 is widened to i64.
    if let Ok(Parameter::Integer(n)) = value_to_parameter(&Value::Int32(42)) {
        assert_eq!(n, 42i64);
    } else {
        panic!("Int32 did not widen to Integer");
    }

    // Unsupported variants return Unimplemented.
    use exasol_udf_sdk::value::Decimal;
    let num = Value::Numeric(Decimal {
        unscaled: 1,
        scale: 0,
    });
    assert!(matches!(
        value_to_parameter(&num),
        Err(UdfError::Unimplemented(_))
    ));

    let d = Value::Date(chrono::NaiveDate::from_ymd_opt(2024, 1, 1).unwrap());
    assert!(matches!(
        value_to_parameter(&d),
        Err(UdfError::Unimplemented(_))
    ));

    let ts = Value::Timestamp(chrono::NaiveDateTime::default());
    assert!(matches!(
        value_to_parameter(&ts),
        Err(UdfError::Unimplemented(_))
    ));
}

#[test]
fn dsn_disables_cert_validation_and_carries_credentials() {
    let info = ConnInfo {
        kind: "EXASOL".into(),
        address: "10.0.0.5:8563".into(),
        user: "sys".into(),
        password: "exasol".into(),
    };
    assert_eq!(
        build_dsn(&info),
        "exasol://sys:exasol@10.0.0.5:8563?validateservercertificate=0"
    );
}

/// The DSN uses `ConnInfo.address` as the host:port, not any other IP
/// that might be available in the runtime environment (e.g. the cluster IP).
#[test]
fn connect_back_dsn_targets_address_as_external_client() {
    let info = ConnInfo {
        kind: "GENERIC".into(),
        address: "192.0.2.99:8563".into(),
        user: "alice".into(),
        password: "secret".into(),
    };
    let dsn = build_dsn(&info);
    assert!(
        dsn.contains("192.0.2.99"),
        "DSN must embed conn.address; got: {dsn}"
    );
}

/// The DSN is built solely from `ConnInfo` fields; no cluster node IP is
/// injected. Verified by using an address different from any node IP.
#[test]
fn connect_back_dsn_built_only_from_connection_object() {
    let cluster_ip = "10.0.0.5"; // not in ConnInfo.address
    let info = ConnInfo {
        kind: "GENERIC".into(),
        address: "192.0.2.55:8563".into(),
        user: "bob".into(),
        password: "pass".into(),
    };
    let dsn = build_dsn(&info);
    assert!(
        !dsn.contains(cluster_ip),
        "DSN must not contain cluster IP; got: {dsn}"
    );
    assert!(
        dsn.contains("192.0.2.55"),
        "DSN must contain conn.address; got: {dsn}"
    );
}

#[derive(Clone)]
struct Capture(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);

impl std::io::Write for Capture {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for Capture {
    type Writer = Capture;
    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

/// Runs `f` under a subscriber that keeps this crate's events at `level`; returns what it wrote.
fn captured(level: tracing::Level, f: impl FnOnce()) -> String {
    use tracing_subscriber::prelude::__tracing_subscriber_SubscriberExt;
    let capture = Capture(Default::default());
    let (filter, handle) =
        tracing_subscriber::reload::Layer::new(tracing_subscriber::EnvFilter::new("off"));
    let sub = tracing_subscriber::registry().with(filter).with(
        tracing_subscriber::fmt::layer()
            .with_writer(capture.clone())
            .with_ansi(false),
    );
    tracing::subscriber::with_default(sub, || {
        // modify() rebuilds the callsite interest cache, so an earlier run's level does not stick.
        let _ = handle.modify(|f| {
            *f = tracing_subscriber::EnvFilter::new(format!("exa_udf_runtime={level}"))
        });
        f();
    });
    let out = capture.0.lock().unwrap().clone();
    String::from_utf8(out).unwrap()
}

/// Scenario: Connect-back diagnostics are debug-level tracing events
#[test]
fn connect_back_diagnostics_are_debug_tracing_events() {
    let refused = ConnInfo {
        kind: "EXASOL".into(),
        address: "127.0.0.1:1".into(),
        user: "sys".into(),
        password: "exasol".into(),
    };

    let at_debug = captured(tracing::Level::DEBUG, || {
        assert!(matches!(
            open_connection(&refused),
            Err(UdfError::ConnectBack(_))
        ));
    });
    assert!(
        at_debug.contains("DEBUG") && at_debug.contains("127.0.0.1:1"),
        "no debug event names the address:\n{at_debug}"
    );

    let at_info = captured(tracing::Level::INFO, || {
        let _ = open_connection(&refused);
    });
    assert!(
        !at_info.contains("127.0.0.1:1"),
        "connect-back diagnostics leak above debug:\n{at_info}"
    );
}

#[test]
fn guarded_turns_a_panic_into_a_named_connect_back_error() {
    let err = guarded("execute_batch", || -> Result<(), UdfError> {
        panic!("boom")
    })
    .unwrap_err();
    assert!(
        matches!(&err, UdfError::ConnectBack(m) if m == "panic in execute_batch: boom"),
        "{err:?}"
    );
    let owned = guarded("commit", || -> Result<(), UdfError> {
        panic!("{}", String::from("x"))
    })
    .unwrap_err();
    assert!(
        matches!(&owned, UdfError::ConnectBack(m) if m == "panic in commit: x"),
        "{owned:?}"
    );
}

#[test]
fn guarded_passes_results_through() {
    assert_eq!(guarded("begin", || Ok(7)).unwrap(), 7);
    let err = guarded("begin", || -> Result<(), UdfError> {
        Err(UdfError::ConnectBack("refused".into()))
    })
    .unwrap_err();
    assert!(
        matches!(&err, UdfError::ConnectBack(m) if m == "refused"),
        "{err:?}"
    );
}

/// Stands in for a live exarrow-rs session; records each call in `calls`, which outlives the connection.
#[derive(Default)]
struct FakeSession {
    batches: Vec<RecordBatch>,
    update_count: i64,
    fail: Option<&'static str>,
    close_fails: bool,
    calls: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
}

impl FakeSession {
    fn record(&self, call: impl Into<String>) -> Result<(), QueryError> {
        self.calls.lock().unwrap().push(call.into());
        self.fail
            .map_or(Ok(()), |m| Err(QueryError::ExecutionFailed(m.into())))
    }
}

impl Session for FakeSession {
    type Stmt = String;
    async fn query_all(&mut self, sql: &str) -> Result<Vec<RecordBatch>, QueryError> {
        self.record(format!("query {sql}"))?;
        Ok(std::mem::take(&mut self.batches))
    }
    async fn execute_update(&mut self, sql: &str) -> Result<i64, QueryError> {
        self.record(format!("update {sql}"))?;
        Ok(self.update_count)
    }
    async fn prepare(&mut self, sql: &str) -> Result<String, QueryError> {
        self.record(format!("prepare {sql}"))?;
        Ok(sql.to_owned())
    }
    async fn execute_batch_update(
        &mut self,
        stmt: &String,
        rows: &[Vec<Parameter>],
    ) -> Result<i64, QueryError> {
        self.record(format!("batch {stmt} x{}", rows.len()))?;
        Ok(self.update_count)
    }
    async fn close_prepared(&mut self, stmt: String) -> Result<(), QueryError> {
        self.calls.lock().unwrap().push(format!("close {stmt}"));
        if self.close_fails {
            return Err(QueryError::InvalidState("already closed".into()));
        }
        Ok(())
    }
    async fn begin(&mut self) -> Result<(), QueryError> {
        self.record("begin")
    }
    async fn commit(&mut self) -> Result<(), QueryError> {
        self.record("commit")
    }
    async fn rollback(&mut self) -> Result<(), QueryError> {
        self.record("rollback")
    }
    async fn shutdown(&mut self) {
        self.calls.lock().unwrap().push("shutdown".into());
    }
}

fn int_batch(values: &[i64]) -> RecordBatch {
    let col = arrow::array::Int64Array::from(values.to_vec());
    RecordBatch::try_from_iter([("N", std::sync::Arc::new(col) as arrow::array::ArrayRef)]).unwrap()
}

fn calls_of(conn: &RuntimeExaConnection<FakeSession>) -> Vec<String> {
    conn.inner.calls.lock().unwrap().clone()
}

#[test]
fn query_converts_every_batch_in_order() {
    let mut conn = RuntimeExaConnection {
        inner: FakeSession {
            batches: vec![int_batch(&[1, 2]), int_batch(&[3])],
            ..Default::default()
        },
    };
    let rows = conn.query("SELECT N FROM T").unwrap();
    assert_eq!(
        rows,
        vec![
            vec![Value::Int64(1)],
            vec![Value::Int64(2)],
            vec![Value::Int64(3)]
        ]
    );
    assert_eq!(calls_of(&conn), ["query SELECT N FROM T"]);
}

#[test]
fn query_for_each_stops_at_the_first_callback_error() {
    let mut conn = RuntimeExaConnection {
        inner: FakeSession {
            batches: vec![int_batch(&[1, 2, 3])],
            ..Default::default()
        },
    };
    let mut seen = 0;
    let err = conn
        .query_for_each("SELECT N FROM T", &mut |_| {
            seen += 1;
            Err(UdfError::ConnectBack("stop".into()))
        })
        .unwrap_err();
    assert!(
        matches!(&err, UdfError::ConnectBack(m) if m == "stop"),
        "{err:?}"
    );
    assert_eq!(seen, 1);
}

#[test]
fn session_errors_surface_as_connect_back_errors() {
    let mut conn = RuntimeExaConnection {
        inner: FakeSession {
            fail: Some("lost"),
            ..Default::default()
        },
    };
    let lost = |r: Result<(), UdfError>| {
        assert!(
            matches!(&r, Err(UdfError::ConnectBack(m)) if m.contains("lost")),
            "{r:?}"
        )
    };
    lost(conn.query("SELECT 1").map(drop));
    lost(conn.execute("DELETE FROM T").map(drop));
    lost(conn.execute_batch("INSERT", &[vec![Value::Null]]).map(drop));
    lost(conn.begin());
    lost(conn.commit());
    lost(conn.rollback());
    assert_eq!(
        calls_of(&conn),
        [
            "query SELECT 1",
            "update DELETE FROM T",
            "prepare INSERT",
            "begin",
            "commit",
            "rollback"
        ]
    );
}

#[test]
fn execute_clamps_a_negative_row_count_to_zero() {
    let mut conn = RuntimeExaConnection {
        inner: FakeSession {
            update_count: -1,
            ..Default::default()
        },
    };
    assert_eq!(conn.execute("CREATE TABLE T (N INT)").unwrap(), 0);
    conn.inner.update_count = 4;
    assert_eq!(conn.execute("DELETE FROM T").unwrap(), 4);
}

#[test]
fn transaction_control_reaches_the_session() {
    let mut conn = RuntimeExaConnection {
        inner: FakeSession::default(),
    };
    conn.begin().unwrap();
    conn.commit().unwrap();
    conn.rollback().unwrap();
    assert_eq!(calls_of(&conn), ["begin", "commit", "rollback"]);
}

#[test]
fn execute_batch_prepares_runs_and_closes_once() {
    let mut conn = RuntimeExaConnection {
        inner: FakeSession {
            update_count: 2,
            ..Default::default()
        },
    };
    let rows = [vec![Value::Int64(1)], vec![Value::Int64(2)]];
    assert_eq!(
        conn.execute_batch("INSERT INTO T VALUES (?)", &rows)
            .unwrap(),
        2
    );
    assert_eq!(
        calls_of(&conn),
        [
            "prepare INSERT INTO T VALUES (?)",
            "batch INSERT INTO T VALUES (?) x2",
            "close INSERT INTO T VALUES (?)"
        ]
    );
}

#[test]
fn execute_batch_keeps_its_count_when_close_fails() {
    let mut conn = RuntimeExaConnection {
        inner: FakeSession {
            update_count: 1,
            close_fails: true,
            ..Default::default()
        },
    };
    assert_eq!(
        conn.execute_batch("INSERT", &[vec![Value::Null]]).unwrap(),
        1
    );
}

#[test]
fn execute_batch_skips_the_session_for_no_rows_or_unmapped_values() {
    let mut conn = RuntimeExaConnection {
        inner: FakeSession::default(),
    };
    assert_eq!(conn.execute_batch("INSERT", &[]).unwrap(), 0);
    let date = Value::Date(chrono::NaiveDate::from_ymd_opt(2024, 1, 1).unwrap());
    assert!(matches!(
        conn.execute_batch("INSERT", &[vec![date]]),
        Err(UdfError::Unimplemented(_))
    ));
    assert!(calls_of(&conn).is_empty());
}

#[test]
fn dropping_the_connection_shuts_the_session_down() {
    let calls = std::sync::Arc::default();
    drop(RuntimeExaConnection {
        inner: FakeSession {
            calls: std::sync::Arc::clone(&calls),
            ..Default::default()
        },
    });
    assert_eq!(*calls.lock().unwrap(), ["shutdown"]);
}

/// Public half of a throwaway 1024-bit key: the fake peer never decrypts the password.
const FAKE_SERVER_KEY: &str = "-----BEGIN RSA PUBLIC KEY-----
MIGJAoGBALUZPIjsXQMju6cIHEtbfk1YpB5n+6Dw7QZqxsGVD5iUP2tK5nPAj2IG
huB0gNEWqUpKU8nxBnkAXpRwWOSF7yFwHqd6ZQwJKZURHtgYcglJkLbyCaHIjZrW
X4ZZazLirUF4hedqb5VgE+aqAIrJvdHfhMs9C6gfN5Gc0DpkVI6zAgMBAAE=
-----END RSA PUBLIC KEY-----";

/// The answer a minimal Exasol WebSocket API peer gives to one request.
fn fake_exasol_answer(request: &serde_json::Value) -> serde_json::Value {
    use serde_json::json;
    let ok = json!({"status": "ok"});
    let row_count = |n: i64| {
        json!({"status": "ok", "responseData": {"numResults": 1,
            "results": [{"resultType": "rowCount", "rowCount": n}]}})
    };
    // The auth step carries the credentials and no `command`.
    if request.get("username").is_some() {
        return json!({"status": "ok", "responseData": {
            "sessionId": 1, "protocolVersion": 3, "releaseVersion": "2026.1.0",
            "databaseName": "exa", "productName": "Exasol", "maxDataMessageSize": 1_048_576}});
    }
    match request["command"].as_str().unwrap_or_default() {
        "login" => json!({"status": "ok", "responseData": {
            "publicKeyPem": FAKE_SERVER_KEY, "publicKeyModulus": "00", "publicKeyExponent": "010001"}}),
        "getAttributes" => json!({"status": "ok", "attributes": {"autocommit": true}}),
        "execute"
            if request["sqlText"]
                .as_str()
                .is_some_and(|s| s.starts_with("SELECT")) =>
        {
            json!({"status": "ok", "responseData": {"numResults": 1, "results": [{
                "resultType": "resultSet", "resultSet": {
                    "numColumns": 1, "numRows": 2, "numRowsInMessage": 2,
                    "columns": [{"name": "S", "dataType": {"type": "VARCHAR", "size": 10}}],
                    "data": [["a", "b"]]}}]}})
        }
        "execute" => row_count(3),
        "createPreparedStatement" => json!({"status": "ok", "responseData": {
            "statementHandle": 1, "parameterData": {"numColumns": 1, "columns": [
                {"name": "N", "dataType": {"type": "DECIMAL", "precision": 18, "scale": 0}}]}}}),
        "executePreparedStatement" => row_count(2),
        _ => ok,
    }
}

/// Serves one plain `ws://` session on its own thread; returns the port and the commands received.
fn fake_exasol() -> (u16, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::tungstenite::Message;
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    listener.set_nonblocking(true).unwrap();
    let log = std::sync::Arc::<std::sync::Mutex<Vec<String>>>::default();
    let seen = std::sync::Arc::clone(&log);
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async move {
            let listener = tokio::net::TcpListener::from_std(listener).unwrap();
            let (stream, _) = listener.accept().await.unwrap();
            let mut ws = tokio_tungstenite::accept_async(stream).await.unwrap();
            while let Some(Ok(Message::Text(text))) = ws.next().await {
                let request: serde_json::Value = serde_json::from_str(&text).unwrap();
                let command = request["command"].as_str().unwrap_or_default().to_owned();
                let answer = fake_exasol_answer(&request);
                seen.lock()
                    .unwrap()
                    .push(match request["sqlText"].as_str() {
                        Some(sql) => format!("{command} {sql}"),
                        None => command,
                    });
                if ws
                    .send(Message::Text(answer.to_string().into()))
                    .await
                    .is_err()
                {
                    break;
                }
            }
        });
    });
    (port, log)
}

#[test]
fn exarrow_session_drives_every_call_over_a_real_connection() {
    let (port, log) = fake_exasol();
    let dsn = format!("exasol://sys:exasol@127.0.0.1:{port}?tls=0&transport=websocket");
    let inner = connect_back_rt()
        .block_on(Driver::new().open(&dsn).unwrap().connect())
        .unwrap();
    let mut conn = RuntimeExaConnection { inner };

    assert_eq!(
        conn.query("SELECT S FROM T").unwrap(),
        vec![
            vec![Value::String("a".into())],
            vec![Value::String("b".into())]
        ]
    );
    assert_eq!(conn.execute("DELETE FROM T").unwrap(), 3);
    let rows = [vec![Value::Int64(1)], vec![Value::Int64(2)]];
    assert_eq!(
        conn.execute_batch("INSERT INTO T VALUES (?)", &rows)
            .unwrap(),
        2
    );
    conn.begin().unwrap();
    conn.commit().unwrap();
    conn.begin().unwrap();
    conn.rollback().unwrap();
    drop(conn);

    let log = log.lock().unwrap().clone();
    assert_eq!(
        log[2..],
        [
            "execute SELECT S FROM T",
            "execute DELETE FROM T",
            "createPreparedStatement INSERT INTO T VALUES (?)",
            "executePreparedStatement",
            "closePreparedStatement",
            "setAttributes",
            "execute COMMIT",
            "setAttributes",
            "execute ROLLBACK",
            "disconnect",
        ],
        "after the two login steps"
    );
}
