# Sprint 68 Qualification — Enterprise SIEM/SOAR OCSF Streaming & Forensics Snapshot Locker

- **Scope**: Implements Enterprise SIEM/SOAR OCSF connector configuration (`siem_connectors`) with SHA-256 token hashing and redaction across Splunk, Elastic, and Sentinel, plus an immutable forensics snapshot locker (`forensics_snapshots`) computing memory, disk, and bundle SHA-256 digests in `crates/control-store/src/siem_forensics.rs` and `crates/api/src/siem_forensics.rs`.
- **Schema**: `user_version = 40` in `crates/control-store/src/lib.rs`.
- **API Endpoints**:
  - `GET / POST /v1/siem/connectors`
  - `GET / POST /v1/forensics/snapshots`
