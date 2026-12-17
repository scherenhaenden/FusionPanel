# Sprint 53 Qualification — S3-Compatible Tenant Object Storage (`v2.2`)

- **Scope**: Implements tenant-scoped S3-compatible object storage buckets (`object_buckets` with MinIO/Ceph RGW drivers, WORM retention, lifecycle expiration, cross-region replication) and per-bucket SHA-256 hashed IAM keys (`object_bucket_keys`) in `crates/control-store/src/object_storage.rs` and `crates/api/src/object_storage.rs`.
- **Schema**: `user_version = 25` in `crates/control-store/src/lib.rs`.
- **API Endpoints**:
  - `GET / POST /v1/storage/buckets`
  - `PUT /v1/storage/buckets/{id}/lifecycle`
  - `GET / POST /v1/storage/buckets/{id}/keys`
  - `POST /v1/storage/keys/{id}/revoke`
- **Verification**:
  - `fusionpanel-control-store` unit tests (`object_storage::tests::object_buckets_enforce_worm_retention_and_redact_keys`).
  - `fusionpanel-api` router tests (`object_storage::tests::object_storage_routes_enforce_worm_and_redact_listed_keys`).
