# Sprint 61 Qualification — AI/GPU Cloud, Inference Endpoints & Token Metering

- **Scope**: Implements NVIDIA MIG/MPS/vGPU slicing (`gpu_slices`), vLLM & llama.cpp OpenAI-compatible inference endpoints (`inference_endpoints`), and per-request prompt/completion token metering (`inference_token_usage`) in `crates/control-store/src/gpu_inference.rs` and `crates/api/src/gpu_inference.rs`.
- **Schema**: `user_version = 33` in `crates/control-store/src/lib.rs`.
- **API Endpoints**:
  - `GET / POST /v1/ai/gpu-slices`
  - `GET / POST /v1/ai/endpoints`
  - `POST /v1/ai/endpoints/{id}/meter`
- **Verification**:
  - `cargo fmt -p fusionpanel-control-store -p fusionpanel-api`
  - `cargo clippy --offline -p fusionpanel-control-store --all-targets -- -D warnings`
  - `cargo test --offline -p fusionpanel-control-store`
  - `cargo test --offline -p fusionpanel-api gpu_inference`
