# sessionlockev 0.19.1 (MIT)

Source and normalized manifest from the crates.io package, SHA-256
`a50dd03affe5176bca3e763ebfc3b68f423e0096b4c1c6662d598b103b64c3be`.
Upstream is https://github.com/waycrate/exwlshelleventloop.
Examples and the original README are omitted.

Kōon uses one session lock per process. In src/lib.rs we replace the
ExtSessionLockV1 no-op dispatch, expose is_locked() and on_change(), propagate
Finished as an error, and clear readiness before both unlock paths. Remove the
Cargo patch when iced_sessionlock exposes compositor confirmation.
