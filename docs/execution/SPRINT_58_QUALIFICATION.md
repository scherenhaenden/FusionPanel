# Sprint 58 Qualification — Serverless Edge Functions (WASM/V8 Isolates) & KV Bindings (`v2.5`)

- **Scope**: Implements tenant-scoped WASM/V8 isolate edge functions (`edge_functions`), HTTP/cron trigger validation, KV namespaces/entries (`edge_kv_namespaces`, `edge_kv_entries`), and per-invocation cold-start telemetry (`edge_invocations`) in `crates/control-store/src/edge_functions.rs` and `crates/api/src/edge_functions.rs`.
- **Schema**: `user_version = 30` in `crates/control-store/src/lib.rs`.
- **API Endpoints**:
  - `POST /v1/edge/kv`, `PUT / GET /v1/edge/kv/{namespace_id}/{key}`
  - `GET / POST /v1/edge/functions`
  - `POST /v1/edge/functions/{id}/invoke`
- **Verification**:
  - `fusionpanel-control-store` unit tests (`edge_functions::tests::edge_wasm_function_kv_binding_and_invocation_metering_work`).
  - `fusionpanel-api` router tests (`edge_functions::tests::edge_function_routes_deploy_and_meter_wasm_invocations`).
