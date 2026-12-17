# Sprint 76 Qualification — Distributed GPU Training & Gang Scheduler with RDMA/NCCL Topologies

- **Scope**: Implements distributed GPU training job submission, all-or-nothing gang scheduling validation, RDMA/NCCL interconnect topology selection (`Nvlink`, `InfinibandRdma`, `RoceV2`), and S3 checkpoint URI tracking in `crates/control-store/src/distributed_gpu.rs` and `crates/api/src/distributed_gpu.rs`:
  - `InterconnectFabric` (`nvlink`, `infiniband_rdma`, `roce_v2`) and `DistributedTrainJob` (`submit_distributed_train_job`, `record_train_checkpoint`, `list_distributed_train_jobs`).
  - All-or-nothing gang scheduling validation (`nodes_required >= 1`, `gpus_per_node >= 1`, `available_nodes >= nodes_required`), `s3://` checkpoint URI validation, and per-tenant isolation.
- **Schema**: `user_version = 48` in `crates/control-store/src/lib.rs` (`distributed_train_jobs`).
- **API Endpoints** (`Permission::SiteCreate`):
  - `GET /v1/ai/train-jobs`
  - `POST /v1/ai/train-jobs`
  - `POST /v1/ai/train-jobs/{id}/checkpoint`
- **Verification**:
  - `cargo fmt -p fusionpanel-control-store -p fusionpanel-api`
  - `cargo clippy --offline -p fusionpanel-control-store --all-targets -- -D warnings`
  - `cargo test --offline -p fusionpanel-control-store`
  - `cargo test --offline -p fusionpanel-api distributed_gpu`
