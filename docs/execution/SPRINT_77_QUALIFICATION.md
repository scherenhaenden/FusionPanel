# Sprint 77 Qualification — Managed Vector & Knowledge Store (`pgvector` / `Qdrant HA` & RAG Ingest)

- **Scope**: Implements managed vector collection provisioning and RAG ingest tracking in `crates/control-store/src/vector_store.rs` and `crates/api/src/vector_store.rs`:
  - Dual-engine vector collections (`VectorEngine::Pgvector`, `VectorEngine::QdrantHa`) with dimension (`1..=65536`), distance metric (`cosine`, `l2`, `dot`), replica (`1..=16`), and HNSW `ef_construct` (`8..=2048`) validation (`create_vector_collection`, `list_vector_collections`).
  - RAG ingest job recording with cumulative vector count and p99 query latency tracking (`record_rag_ingest`) and strict per-tenant isolation.
- **Schema**: `user_version = 49` in `crates/control-store/src/lib.rs` (`vector_collections`, `rag_ingest_jobs`).
- **API Endpoints** (`Permission::DatabaseManage`):
  - `GET /v1/vector/collections`
  - `POST /v1/vector/collections`
  - `POST /v1/vector/collections/{id}/ingest`
