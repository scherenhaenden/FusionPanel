#![forbid(unsafe_code)]

use crate::{ControlStore, StoreError};
use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum VectorEngine {
    Pgvector,
    QdrantHa,
}

impl VectorEngine {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pgvector => "pgvector",
            Self::QdrantHa => "qdrant_ha",
        }
    }

    pub fn parse(value: &str) -> Result<Self, StoreError> {
        match value {
            "pgvector" => Ok(Self::Pgvector),
            "qdrant_ha" => Ok(Self::QdrantHa),
            other => Err(StoreError::Parse(format!(
                "unknown vector engine '{other}'"
            ))),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NewVectorCollectionSpec {
    pub tenant_id: Uuid,
    pub name: String,
    pub engine: VectorEngine,
    pub dimensions: u32,
    pub distance_metric: String,
    pub replicas: u32,
    pub hnsw_ef_construct: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct VectorCollection {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub name: String,
    pub engine: VectorEngine,
    pub dimensions: u32,
    pub distance_metric: String,
    pub replicas: u32,
    pub hnsw_ef_construct: u32,
    pub vector_count: u64,
    pub p99_query_latency_ms: u32,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RagIngestJob {
    pub id: Uuid,
    pub collection_id: Uuid,
    pub tenant_id: Uuid,
    pub source_uri: String,
    pub chunks_ingested: u64,
    pub p99_latency_ms: u32,
    pub status: String,
    pub ingested_at: String,
}

fn is_valid_distance_metric(metric: &str) -> bool {
    matches!(metric, "cosine" | "l2" | "dot")
}

fn row_to_collection(row: &Row<'_>) -> Result<VectorCollection, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let tenant_str: String = row.get(1)?;
    let engine_str: String = row.get(3)?;
    let engine = VectorEngine::parse(&engine_str).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(3, rusqlite::types::Type::Text, Box::new(e))
    })?;
    Ok(VectorCollection {
        id: Uuid::parse_str(&id_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        tenant_id: Uuid::parse_str(&tenant_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
        })?,
        name: row.get(2)?,
        engine,
        dimensions: row.get(4)?,
        distance_metric: row.get(5)?,
        replicas: row.get(6)?,
        hnsw_ef_construct: row.get(7)?,
        vector_count: row.get(8)?,
        p99_query_latency_ms: row.get(9)?,
        created_at: row.get(10)?,
        updated_at: row.get(11)?,
    })
}

fn row_to_ingest_job(row: &Row<'_>) -> Result<RagIngestJob, rusqlite::Error> {
    let id_str: String = row.get(0)?;
    let collection_str: String = row.get(1)?;
    let tenant_str: String = row.get(2)?;
    Ok(RagIngestJob {
        id: Uuid::parse_str(&id_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
        })?,
        collection_id: Uuid::parse_str(&collection_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
        })?,
        tenant_id: Uuid::parse_str(&tenant_str).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(2, rusqlite::types::Type::Text, Box::new(e))
        })?,
        source_uri: row.get(3)?,
        chunks_ingested: row.get(4)?,
        p99_latency_ms: row.get(5)?,
        status: row.get(6)?,
        ingested_at: row.get(7)?,
    })
}

impl ControlStore {
    pub fn create_vector_collection(
        &self,
        spec: NewVectorCollectionSpec,
        now: &str,
    ) -> Result<VectorCollection, StoreError> {
        let name = spec.name.trim().to_ascii_lowercase();
        let metric = spec.distance_metric.trim().to_ascii_lowercase();
        if name.is_empty()
            || spec.dimensions == 0
            || spec.dimensions > 65_536
            || !is_valid_distance_metric(&metric)
            || spec.replicas == 0
            || spec.replicas > 16
            || spec.hnsw_ef_construct < 8
            || spec.hnsw_ef_construct > 2_048
        {
            return Err(StoreError::Parse(
                "invalid vector collection specification".to_string(),
            ));
        }

        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO vector_collections (
                id, tenant_id, name, engine, dimensions, distance_metric, replicas,
                hnsw_ef_construct, vector_count, p99_query_latency_ms, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0, 0, ?9, ?9)",
            params![
                id.to_string(),
                spec.tenant_id.to_string(),
                name,
                spec.engine.as_str(),
                spec.dimensions,
                metric,
                spec.replicas,
                spec.hnsw_ef_construct,
                now,
            ],
        )?;
        self.conn
            .query_row(
                "SELECT id, tenant_id, name, engine, dimensions, distance_metric, replicas,
                        hnsw_ef_construct, vector_count, p99_query_latency_ms, created_at, updated_at
                 FROM vector_collections WHERE id = ?1",
                params![id.to_string()],
                row_to_collection,
            )
            .map_err(StoreError::from)
    }

    pub fn list_vector_collections(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<VectorCollection>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, name, engine, dimensions, distance_metric, replicas,
                    hnsw_ef_construct, vector_count, p99_query_latency_ms, created_at, updated_at
             FROM vector_collections WHERE tenant_id = ?1 ORDER BY name ASC",
        )?;
        let rows = stmt.query_map(params![tenant_id.to_string()], row_to_collection)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(StoreError::from)
    }

    pub fn record_rag_ingest(
        &self,
        tenant_id: Uuid,
        collection_id: Uuid,
        source_uri: &str,
        chunks_ingested: u64,
        p99_latency_ms: u32,
        now: &str,
    ) -> Result<(RagIngestJob, VectorCollection), StoreError> {
        let source_uri = source_uri.trim();
        if source_uri.is_empty() || chunks_ingested == 0 {
            return Err(StoreError::Parse(
                "invalid RAG ingest specification".to_string(),
            ));
        }

        let collection = self
            .conn
            .query_row(
                "SELECT id, tenant_id, name, engine, dimensions, distance_metric, replicas,
                        hnsw_ef_construct, vector_count, p99_query_latency_ms, created_at, updated_at
                 FROM vector_collections WHERE tenant_id = ?1 AND id = ?2",
                params![tenant_id.to_string(), collection_id.to_string()],
                row_to_collection,
            )
            .optional()?
            .ok_or(StoreError::NotFound(collection_id))?;

        let next_vector_count = collection.vector_count.saturating_add(chunks_ingested);
        self.conn.execute(
            "UPDATE vector_collections
             SET vector_count = ?3, p99_query_latency_ms = ?4, updated_at = ?5
             WHERE tenant_id = ?1 AND id = ?2",
            params![
                tenant_id.to_string(),
                collection_id.to_string(),
                next_vector_count,
                p99_latency_ms,
                now,
            ],
        )?;

        let job_id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO rag_ingest_jobs (
                id, collection_id, tenant_id, source_uri, chunks_ingested, p99_latency_ms, status, ingested_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'completed', ?7)",
            params![
                job_id.to_string(),
                collection_id.to_string(),
                tenant_id.to_string(),
                source_uri,
                chunks_ingested,
                p99_latency_ms,
                now,
            ],
        )?;

        let job = self.conn.query_row(
            "SELECT id, collection_id, tenant_id, source_uri, chunks_ingested, p99_latency_ms, status, ingested_at
             FROM rag_ingest_jobs WHERE id = ?1",
            params![job_id.to_string()],
            row_to_ingest_job,
        )?;
        let updated_collection = self.conn.query_row(
            "SELECT id, tenant_id, name, engine, dimensions, distance_metric, replicas,
                    hnsw_ef_construct, vector_count, p99_query_latency_ms, created_at, updated_at
             FROM vector_collections WHERE id = ?1",
            params![collection_id.to_string()],
            row_to_collection,
        )?;
        Ok((job, updated_collection))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vector_collection_validates_dimensions_and_metric() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant = Uuid::new_v4();

        // Zero dimensions rejected
        assert!(store
            .create_vector_collection(
                NewVectorCollectionSpec {
                    tenant_id: tenant,
                    name: "bad-dims".to_string(),
                    engine: VectorEngine::Pgvector,
                    dimensions: 0,
                    distance_metric: "cosine".to_string(),
                    replicas: 1,
                    hnsw_ef_construct: 128,
                },
                "2026-12-17T18:00:00Z",
            )
            .is_err());

        // Unsupported distance metric rejected
        assert!(store
            .create_vector_collection(
                NewVectorCollectionSpec {
                    tenant_id: tenant,
                    name: "bad-metric".to_string(),
                    engine: VectorEngine::QdrantHa,
                    dimensions: 1536,
                    distance_metric: "hamming".to_string(),
                    replicas: 3,
                    hnsw_ef_construct: 128,
                },
                "2026-12-17T18:00:00Z",
            )
            .is_err());

        // Valid pgvector and qdrant_ha collections succeed
        let pg = store
            .create_vector_collection(
                NewVectorCollectionSpec {
                    tenant_id: tenant,
                    name: "docs-pgvector".to_string(),
                    engine: VectorEngine::Pgvector,
                    dimensions: 1536,
                    distance_metric: "COSINE".to_string(),
                    replicas: 2,
                    hnsw_ef_construct: 128,
                },
                "2026-12-17T18:00:00Z",
            )
            .unwrap();
        assert_eq!(pg.distance_metric, "cosine");
        assert_eq!(pg.engine, VectorEngine::Pgvector);
    }

    #[test]
    fn rag_ingest_tracks_p99_latency_and_enforces_tenant_isolation() {
        let store = ControlStore::new_in_memory().unwrap();
        let tenant_a = Uuid::new_v4();
        let tenant_b = Uuid::new_v4();

        let col = store
            .create_vector_collection(
                NewVectorCollectionSpec {
                    tenant_id: tenant_a,
                    name: "kb-qdrant-ha".to_string(),
                    engine: VectorEngine::QdrantHa,
                    dimensions: 1024,
                    distance_metric: "dot".to_string(),
                    replicas: 3,
                    hnsw_ef_construct: 256,
                },
                "2026-12-17T18:00:00Z",
            )
            .unwrap();

        let (job1, col1) = store
            .record_rag_ingest(
                tenant_a,
                col.id,
                "s3://docs-bucket/handbook-v1.jsonl",
                1_250,
                14,
                "2026-12-17T18:01:00Z",
            )
            .unwrap();
        assert_eq!(job1.status, "completed");
        assert_eq!(job1.p99_latency_ms, 14);
        assert_eq!(col1.vector_count, 1_250);
        assert_eq!(col1.p99_query_latency_ms, 14);

        let (job2, col2) = store
            .record_rag_ingest(
                tenant_a,
                col.id,
                "s3://docs-bucket/handbook-v2.jsonl",
                750,
                11,
                "2026-12-17T18:02:00Z",
            )
            .unwrap();
        assert_eq!(job2.chunks_ingested, 750);
        assert_eq!(col2.vector_count, 2_000);
        assert_eq!(col2.p99_query_latency_ms, 11);

        // Tenant B cannot list or ingest into Tenant A's collection
        assert!(store.list_vector_collections(tenant_b).unwrap().is_empty());
        assert!(matches!(
            store.record_rag_ingest(
                tenant_b,
                col.id,
                "s3://evil/data.jsonl",
                10,
                5,
                "2026-12-17T18:03:00Z",
            ),
            Err(StoreError::NotFound(_))
        ));
    }
}
