# Sprint 56 Qualification — HA PostgreSQL/MariaDB Clusters, Replicas & PITR (`v2.4`)

- **Scope**: Implements HA PostgreSQL (Patroni) and MariaDB (Galera) cluster orchestration (`ha_db_clusters`), sync/async read replicas (`ha_db_replicas`), epoch-fenced failover, and WAL/binlog PITR restores (`ha_db_pitr_restores`) in `crates/control-store/src/ha_db_clusters.rs` and `crates/api/src/ha_db_clusters.rs`.
- **Schema**: `user_version = 28` in `crates/control-store/src/lib.rs`.
- **API Endpoints**:
  - `GET / POST /v1/db-clusters`
  - `POST /v1/db-clusters/{id}/replicas`
  - `POST /v1/db-clusters/{id}/failover`
  - `POST /v1/db-clusters/{id}/pitr-restore`
- **Verification**:
  - `fusionpanel-control-store` unit tests (`ha_db_clusters::tests::ha_db_cluster_fenced_failover_and_pitr_work`).
  - `fusionpanel-api` router tests (`ha_db_clusters::tests::ha_db_routes_perform_fenced_failover_and_pitr`).
