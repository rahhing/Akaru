# Media server HTTP recordings

These exchanges are derived from Satra 2's Dart contract tests. Each recording
contains an ordered list of requests and their responses. `akaru_testkit::Replay` binds a
loopback port, sends the recorded responses, and checks methods, paths, query
parameters, headers and request bodies. It also checks WebSocket path and query
parameters, and can assert a client response to a server notification.

Hosts under `example.com`, documentation addresses and placeholder credentials
represent the production data. The HTTPS replay generates an ephemeral
certificate and trusts it for the test client. No fixture needs an account or
an externally reachable server.
