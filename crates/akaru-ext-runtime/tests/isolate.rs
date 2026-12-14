#[path = "../../../fixtures/extensions/http_server.rs"]
mod common;

use std::{collections::BTreeMap, num::NonZeroUsize, sync::Arc, time::Duration};

use akaru_ext_runtime::{
    CallFailure, HostServices, IsolatePool, IsolateSpec, JsonOp, JsonOps, Limits, NetworkEvent,
    NetworkOutcome, Script, SharedStore,
};
use akaru_net::{AddressPolicy, ClientProfile, ScopedClient};
use serde_json::{Value, json};

use crate::common::{Reply, serve};

fn services(store: SharedStore, preferences: &[(&str, &str)]) -> HostServices {
    let profile = ClientProfile {
        address_policy: AddressPolicy::AllowPrivate,
        ..ClientProfile::default()
    };
    let mut ops: BTreeMap<String, JsonOp> = BTreeMap::new();

    ops.insert(
        "double".to_owned(),
        Arc::new(|args: &[Value]| Ok(json!(args[0].as_f64().unwrap_or(0.0) * 2.0))),
    );

    HostServices {
        http: ScopedClient::new(profile).unwrap(),
        store,
        preferences: Arc::new(
            preferences
                .iter()
                .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
                .collect(),
        ),
        json_ops: JsonOps::new(ops),
        runtime: tokio::runtime::Handle::current(),
    }
}

fn spec(source: &str, limits: Limits, pool_size: usize) -> IsolateSpec {
    IsolateSpec {
        extension_id: "test".to_owned(),
        scripts: vec![Script {
            name: "test.js".to_owned(),
            source: source.to_owned(),
        }],
        limits,
        pool_size: NonZeroUsize::new(pool_size).unwrap(),
    }
}

async fn start(source: &str) -> IsolatePool {
    IsolatePool::start(
        spec(source, Limits::default(), 1),
        services(SharedStore::default(), &[]),
    )
    .await
    .unwrap()
}

async fn call(pool: &IsolatePool, function: &str, args: Vec<Value>) -> Result<Value, CallFailure> {
    pool.call(function, args).await.unwrap().result
}

#[tokio::test(flavor = "multi_thread")]
async fn synchronous_and_async_functions_return_json() {
    let pool = start(
        "function add(a, b) { return a + b }
         async function later(value) {
             await new Promise((resolve) => setTimeout(resolve, 20));
             return { value, list: [1, 2, 3] };
         }",
    )
    .await;

    assert_eq!(
        call(&pool, "add", vec![json!(2), json!(3)]).await,
        Ok(json!(5))
    );
    assert_eq!(
        call(&pool, "later", vec![json!("x")]).await,
        Ok(json!({ "value": "x", "list": [1, 2, 3] }))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn failures_are_reported_without_killing_the_isolate() {
    let limits = Limits {
        loop_iteration_limit: 100_000,
        ..Limits::default()
    };
    let pool = IsolatePool::start(
        spec(
            "function boom() { throw new TypeError('bad input') }
         function never() { return new Promise(() => {}) }
         function spin() { while (true) {} }
         function ok() { return 'still alive' }",
            limits,
            1,
        ),
        services(SharedStore::default(), &[]),
    )
    .await
    .unwrap();

    assert_eq!(
        call(&pool, "missing", Vec::new()).await,
        Err(CallFailure::FunctionMissing {
            function: "missing".to_owned()
        })
    );
    assert!(matches!(
        call(&pool, "boom", Vec::new()).await,
        Err(CallFailure::Thrown { message }) if message.contains("bad input")
    ));
    assert_eq!(
        call(&pool, "never", Vec::new()).await,
        Err(CallFailure::Stalled)
    );
    assert!(matches!(
        call(&pool, "spin", Vec::new()).await,
        Err(CallFailure::Thrown { .. })
    ));
    assert_eq!(
        call(&pool, "ok", Vec::new()).await,
        Ok(json!("still alive"))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn deadlines_stop_slow_timers() {
    let limits = Limits {
        call_deadline: Duration::from_millis(200),
        ..Limits::default()
    };
    let pool = IsolatePool::start(
        spec(
            "function slow() { return new Promise((resolve) => setTimeout(resolve, 5000)) }",
            limits,
            1,
        ),
        services(SharedStore::default(), &[]),
    )
    .await
    .unwrap();

    assert!(matches!(
        call(&pool, "slow", Vec::new()).await,
        Err(CallFailure::DeadlineExceeded { .. })
    ));
}

#[tokio::test(flavor = "multi_thread")]
async fn fetch_reaches_the_network_through_the_host() {
    let server = serve(BTreeMap::from([(
        "/page".to_owned(),
        Reply::ok("text/html", "<ul><li data-id=\"7\">Seven</li></ul>")
            .with_header("Set-Cookie", "session=abc; Path=/"),
    )]))
    .await;
    let pool = start(
        "async function get(base) {
             const page = await __akaru.fetch({ url: base + '/page', method: 'GET', headers: [] });
             const echo = await __akaru.fetch({ url: base + '/echo', method: 'POST', headers: [['X-Test', 'yes']], body: 'payload' });
             const doc = __akaru.htmlParse(page.text);
             return {
                 status: page.status,
                 item: doc.find('li').attr('data-id'),
                 text: doc.find('li').text(),
                 echoed: JSON.parse(echo.text),
                 bytes: __akaru.responseBytes(page.bodyId).length,
             };
         }",
    )
    .await;

    let result = call(&pool, "get", vec![json!(server.base)]).await.unwrap();

    assert_eq!(result["status"], json!(200));
    assert_eq!(result["item"], json!("7"));
    assert_eq!(result["text"], json!("Seven"));
    assert_eq!(result["echoed"]["method"], json!("POST"));
    assert_eq!(result["echoed"]["body"], json!("payload"));
    assert_eq!(result["echoed"]["headers"]["x-test"], json!("yes"));
    assert_eq!(result["bytes"], json!(35));
}

#[tokio::test(flavor = "multi_thread")]
async fn private_addresses_are_refused_by_default() {
    let server = serve(BTreeMap::new()).await;
    let pool = IsolatePool::start(
        spec(
            "function get(url) { return __akaru.fetch({ url, method: 'GET', headers: [] }).then((r) => r.status) }",
            Limits::default(),
            1,
        ),
        HostServices {
            http: ScopedClient::new(ClientProfile::default()).unwrap(),
            ..services(SharedStore::default(), &[])
        },
    )
    .await
    .unwrap();

    let outcome = call(&pool, "get", vec![json!(format!("{}/echo", server.base))]).await;

    let Err(CallFailure::Thrown { message }) = outcome else {
        panic!("expected a refusal, got {outcome:?}");
    };

    assert!(message.contains("127.0.0.1"), "{message}");
}

#[tokio::test(flavor = "multi_thread")]
async fn store_preferences_and_json_ops_are_shared_host_services() {
    let store = SharedStore::default();
    let pool = IsolatePool::start(
        spec(
            "function put(key, value) { __akaru.storeSet(key, value); return __akaru.storeHas(key) }
             function take(key) { return __akaru.storeGet(key) }
             function preference(key) { return __akaru.preference(key) ?? null }
             function doubled(value) { return __akaru.op('double', value) }",
            Limits::default(),
            2,
        ),
        services(store.clone(), &[("quality", "1080p")]),
    )
    .await
    .unwrap();

    assert_eq!(
        call(&pool, "put", vec![json!("k"), json!({ "a": 1 })]).await,
        Ok(json!(true))
    );
    assert_eq!(
        call(&pool, "take", vec![json!("k")]).await,
        Ok(json!({ "a": 1 }))
    );
    assert_eq!(store.get("k"), Some(json!({ "a": 1 })));
    assert_eq!(
        call(&pool, "preference", vec![json!("quality")]).await,
        Ok(json!("1080p"))
    );
    assert_eq!(
        call(&pool, "preference", vec![json!("other")]).await,
        Ok(Value::Null)
    );
    assert_eq!(
        call(&pool, "doubled", vec![json!(21)]).await,
        Ok(json!(42.0))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn web_prelude_covers_common_globals() {
    let pool = start(
        "function web() {
             const url = new URL('https://example.org/a/b?x=1&y=two#frag');
             url.searchParams.set('x', '2');
             const params = new URLSearchParams({ q: 'one piece', page: 2 });
             return {
                 href: url.href,
                 host: url.hostname,
                 query: params.toString(),
                 encoded: btoa('hello'),
                 decoded: atob('aGVsbG8='),
                 utf8: new TextDecoder().decode(new TextEncoder().encode('héllo')),
                 clone: structuredClone({ a: [1, { b: 2 }] }),
             };
         }",
    )
    .await;

    assert_eq!(
        call(&pool, "web", Vec::new()).await,
        Ok(json!({
            "href": "https://example.org/a/b?x=2&y=two#frag",
            "host": "example.org",
            "query": "q=one+piece&page=2",
            "encoded": "aGVsbG8=",
            "decoded": "hello",
            "utf8": "héllo",
            "clone": { "a": [1, { "b": 2 }] },
        }))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn dates_parse_formats_beyond_iso() {
    let pool = start(
        "function dates() {
             const utc = (text) => new Date(text).getTime() === Date.UTC(2024, 0, 2, 3, 4, 5);
             const local = (text) => new Date(text).getTime() === new Date(2024, 0, 2, 3, 4, 5).getTime();
             class Stamp extends Date {}
             return {
                 rfc2822: utc('Tue, 02 Jan 2024 04:04:05 +0100'),
                 rfc2822Named: utc('Mon, 1 Jan 2024 22:04:05 EST'),
                 spaced: local('2024-01-02 03:04:05'),
                 compactOffset: utc('2024-01-02T03:04:05+0000'),
                 dateString: utc('Tue Jan 02 2024 04:04:05 GMT+0100 (Central European Standard Time)'),
                 monthName: local('January 2nd, 2024 at 3:04:05 AM'),
                 slashed: local('01/02/2024 03:04:05'),
                 dayFirst: new Date('25/12/2023').getTime() === new Date(2023, 11, 25).getTime(),
                 iso: utc('2024-01-02T03:04:05Z'),
                 invalid: String(new Date('not a date')),
                 outOfRange: Number.isNaN(Date.parse('2024-13-01 00:00')),
                 identity: new Date(0) instanceof Date && new Date(0).constructor === Date,
                 subclass: new Stamp('2024-01-02 03:04:05Z') instanceof Stamp,
             };
         }",
    )
    .await;

    assert_eq!(
        call(&pool, "dates", Vec::new()).await,
        Ok(json!({
            "rfc2822": true,
            "rfc2822Named": true,
            "spaced": true,
            "compactOffset": true,
            "dateString": true,
            "monthName": true,
            "slashed": true,
            "dayFirst": true,
            "iso": true,
            "invalid": "Invalid Date",
            "outOfRange": true,
            "identity": true,
            "subclass": true,
        }))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn calls_trace_their_requests_and_bot_challenges() {
    let challenge = Reply {
        status: 403,
        ..Reply::ok("text/html", "<html><title>Just a moment...</title></html>")
    }
    .with_header("Server", "cloudflare");
    let server = serve(BTreeMap::from([
        ("/page".to_owned(), Reply::ok("text/html", "ok")),
        ("/guarded".to_owned(), challenge),
    ]))
    .await;
    let pool = start(
        "async function visit(base) {
             await __akaru.fetch({ url: base + '/page', method: 'GET', headers: [] });
             await __akaru.fetch({ url: base + '/guarded', method: 'POST', headers: [] });
             return 'done';
         }",
    )
    .await;

    let output = pool.call("visit", vec![json!(server.base)]).await.unwrap();

    assert_eq!(output.result, Ok(json!("done")));
    assert!(output.trace.met_bot_challenge());
    assert_eq!(output.trace.network_failures().count(), 0);
    assert_eq!(
        output.trace.network,
        vec![
            NetworkEvent {
                method: "GET".to_owned(),
                url: server.base.clone(),
                outcome: NetworkOutcome::Response {
                    status: 200,
                    bot_challenge: false
                },
            },
            NetworkEvent {
                method: "POST".to_owned(),
                url: server.base.clone(),
                outcome: NetworkOutcome::Response {
                    status: 403,
                    bot_challenge: true
                },
            },
        ]
    );
}
