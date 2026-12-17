//! Offline, verified reconstruction of a replica into a new SQLite database.
//! This does not activate a backend or modify the source.
use super::*;
use rusqlite::types::Value as SqlValue;
use rusqlite::{params_from_iter, OpenFlags};
use std::fs::{self, OpenOptions};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::PathBuf;

const MAX_ROWS: usize = 250_000;
const MAX_BYTES: usize = 256 * 1024 * 1024;
const MAX_ROW_BYTES: i64 = 1024 * 1024;

struct TemporaryFile(PathBuf);
impl Drop for TemporaryFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn decode_cell(cell: &Value) -> Result<SqlValue> {
    let pair = cell
        .as_array()
        .filter(|v| v.len() == 2)
        .ok_or_else(|| invalid("invalid archived cell"))?;
    let value = &pair[1];
    match pair[0].as_str() {
        Some("null") if value.is_null() => Ok(SqlValue::Null),
        Some("integer") => value
            .as_i64()
            .map(SqlValue::Integer)
            .ok_or_else(|| invalid("invalid archived integer")),
        Some("real") => value
            .as_f64()
            .filter(|v| v.is_finite())
            .map(SqlValue::Real)
            .ok_or_else(|| invalid("invalid archived real")),
        Some("text") => value
            .as_str()
            .map(|s| SqlValue::Text(s.to_owned()))
            .ok_or_else(|| invalid("invalid archived text")),
        Some("blob") => {
            let s = value
                .as_str()
                .ok_or_else(|| invalid("invalid archived blob"))?;
            if s.len() % 2 != 0 || !s.is_ascii() {
                return Err(invalid("invalid archived blob"));
            }
            let mut bytes = Vec::with_capacity(s.len() / 2);
            for pair in s.as_bytes().as_chunks::<2>().0 {
                let hex = std::str::from_utf8(pair).map_err(|_| invalid("invalid blob"))?;
                bytes.push(u8::from_str_radix(hex, 16).map_err(|_| invalid("invalid blob"))?);
            }
            Ok(SqlValue::Blob(bytes))
        }
        _ => Err(invalid("unsupported archived cell type")),
    }
}

fn schema_objects(source: &Connection) -> Result<Vec<(String, String)>> {
    let mut stmt = source.prepare(
        "SELECT type,sql FROM sqlite_master WHERE sql IS NOT NULL
         AND substr(name,1,7)!='sqlite_' AND substr(name,1,4)!='_fp_'
         AND substr(tbl_name,1,4)!='_fp_'
         ORDER BY CASE type WHEN 'table' THEN 0 WHEN 'index' THEN 1
                  WHEN 'view' THEN 2 WHEN 'trigger' THEN 3 ELSE 4 END, name",
    )?;
    let objects = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    if objects.iter().map(|(_, sql)| sql.len()).sum::<usize>() > 4 * 1024 * 1024 {
        return Err(invalid("SQLite schema exceeds export limit"));
    }
    Ok(objects)
}

impl SqliteReplication {
    /// Reconstruct the replica at a matching source snapshot into a new file.
    ///
    /// The source supplies trusted schema objects and independently verifies each
    /// archived row. The PostgreSQL replica must be caught up and inactive.
    /// The destination is published without overwriting an existing file.
    pub fn export_verified_sqlite(
        &mut self,
        target: &mut PostgresControlStore,
        destination: &Path,
    ) -> Result<ReplicationProgress> {
        if target.source != self.source_id {
            return Err(invalid("source ID mismatch"));
        }
        let parent = destination
            .parent()
            .ok_or_else(|| invalid("missing output directory"))?;
        if !destination.is_absolute()
            || destination.file_name().is_none()
            || fs::canonicalize(parent).map_err(|e| invalid(e.to_string()))? != parent
            || fs::metadata(parent)
                .map_err(|e| invalid(e.to_string()))?
                .mode()
                & 0o022
                != 0
            || destination.exists()
        {
            return Err(invalid(
                "output must be a new file in a canonical protected directory",
            ));
        }
        let mut pg = target.client.transaction()?;
        let state = pg.query_opt(
            "SELECT sequence,schema_manifest,resource_active FROM fp_replica_state WHERE source_id=$1 FOR SHARE",
            &[&self.source_id],
        )?.ok_or_else(|| invalid("snapshot required"))?;
        if state.get::<_, bool>(2) {
            return Err(invalid(
                "active replica cannot be exported from the old source",
            ));
        }
        let sequence: i64 = state.get(0);
        let schema: Vec<TableSpec> = serde_json::from_value(state.get(1))?;
        let source = self.source.transaction()?;
        let (source_id, current, fenced) = source_metadata(&source)?;
        if source_id != self.source_id || current != schema || fenced {
            return Err(invalid("source schema or state differs from replica"));
        }
        verify_manifest(&source, &schema)?;
        let latest: i64 = source.query_row(
            "SELECT COALESCE(MAX(seq),0) FROM _fp_replica_changes",
            [],
            |r| r.get(0),
        )?;
        if latest != sequence {
            return Err(invalid("replica is behind the source snapshot"));
        }
        let objects = schema_objects(&source)?;
        let tmp_path = parent.join(format!(".fp-export-{}.sqlite", Uuid::new_v4()));
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&tmp_path)
            .map_err(|e| invalid(e.to_string()))?;
        let tmp = TemporaryFile(tmp_path);
        drop(file);
        let mut output = Connection::open_with_flags(&tmp.0, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        output.pragma_update(None, "foreign_keys", "OFF")?;
        let tx = output.transaction()?;
        for (kind, sql) in &objects {
            if kind == "table" {
                tx.execute_batch(sql)?;
            }
        }
        let mut count = 0usize;
        let mut bytes = 0usize;
        for table in &schema {
            let name = ident(&table.name);
            let expected: i64 =
                source.query_row(&format!("SELECT COUNT(*) FROM {name}"), [], |r| r.get(0))?;
            if expected < 0 || expected as u64 > MAX_ROWS.saturating_sub(count) as u64 {
                return Err(invalid("SQLite export exceeds row limit"));
            }
            let columns = table.columns.iter().map(|c| ident(c)).collect::<Vec<_>>();
            let select = format!("SELECT {} FROM {name} WHERE _rowid_=?1", columns.join(","));
            let mut original = source.prepare(&select)?;
            let placeholders = (1..=columns.len() + 1)
                .map(|i| format!("?{i}"))
                .collect::<Vec<_>>();
            let insert = format!(
                "INSERT INTO {name} (_rowid_,{}) VALUES ({})",
                columns.join(","),
                placeholders.join(",")
            );
            let mut insert = tx.prepare(&insert)?;
            let mut after: Option<i64> = None;
            let mut table_count = 0i64;
            loop {
                let rows = pg.query(
                    "SELECT row_id,data FROM fp_replica_rows
                     WHERE source_id=$1 AND table_name=$2 AND ($3::bigint IS NULL OR row_id>$3)
                       AND octet_length(data::text)<=$4::bigint ORDER BY row_id LIMIT 32",
                    &[&self.source_id, &table.name, &after, &MAX_ROW_BYTES],
                )?;
                if rows.is_empty() {
                    break;
                }
                for row in rows {
                    let rowid: i64 = row.get(0);
                    let data: Value = row.get(1);
                    let cells = data
                        .as_array()
                        .filter(|a| a.len() == columns.len())
                        .ok_or_else(|| invalid("invalid archived row shape"))?;
                    bytes = bytes
                        .checked_add(serde_json::to_vec(&data)?.len())
                        .ok_or_else(|| invalid("SQLite export exceeds byte limit"))?;
                    if bytes > MAX_BYTES {
                        return Err(invalid("SQLite export exceeds byte limit"));
                    }
                    let decoded = cells.iter().map(decode_cell).collect::<Result<Vec<_>>>()?;
                    let actual = original.query_row([rowid], |r| {
                        (0..columns.len())
                            .map(|i| r.get::<_, SqlValue>(i))
                            .collect::<rusqlite::Result<Vec<_>>>()
                    })?;
                    if actual != decoded {
                        return Err(invalid("archived row differs from source snapshot"));
                    }
                    let mut values = Vec::with_capacity(decoded.len() + 1);
                    values.push(SqlValue::Integer(rowid));
                    values.extend(decoded);
                    insert.execute(params_from_iter(values))?;
                    count += 1;
                    table_count += 1;
                    after = Some(rowid);
                }
            }
            if table_count != expected {
                return Err(invalid("archived row count differs from source snapshot"));
            }
        }
        // Preserve AUTOINCREMENT high-water marks even after deleted rows.
        let has_sequence: bool = source.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name='sqlite_sequence')",
            [],
            |r| r.get(0),
        )?;
        if has_sequence {
            let mut stmt = source.prepare("SELECT name,seq FROM sqlite_sequence")?;
            let sequences = stmt
                .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            let sequences: Vec<_> = sequences
                .into_iter()
                .filter(|(name, _)| !name.starts_with("_fp_"))
                .collect();
            let output_has_sequence: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name='sqlite_sequence')",
                [],
                |r| r.get(0),
            )?;
            if !output_has_sequence && !sequences.is_empty() {
                return Err(invalid("missing restored SQLite sequence table"));
            }
            if output_has_sequence {
                tx.execute("DELETE FROM sqlite_sequence", [])?;
                for (name, seq) in sequences {
                    if seq < 0 || !schema.iter().any(|t| t.name == name) {
                        return Err(invalid("unsupported SQLite sequence"));
                    }
                    tx.execute(
                        "INSERT INTO sqlite_sequence(name,seq) VALUES(?1,?2)",
                        params![name, seq],
                    )?;
                }
            }
        }
        // Install indexes and triggers only after loading data.
        for (kind, sql) in &objects {
            if kind != "table" {
                tx.execute_batch(sql)?;
            }
        }
        tx.commit()?;
        let integrity: String = output.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
        if integrity != "ok"
            || output
                .prepare("PRAGMA foreign_key_check")?
                .query([])?
                .next()?
                .is_some()
        {
            return Err(invalid("restored SQLite failed integrity checks"));
        }
        verify_manifest(&output, &schema)?;
        output.close().map_err(|(_, e)| PgControlError::Sqlite(e))?;
        pg.commit()?;
        source.commit()?;
        // A hard link publishes atomically and fails if the destination exists.
        fs::hard_link(&tmp.0, destination).map_err(|e| invalid(e.to_string()))?;
        Ok(ReplicationProgress {
            source_id: self.source_id,
            sequence,
            changes: count,
            caught_up: true,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn archived_cells_preserve_sql_types_and_reject_invalid_values() {
        assert_eq!(
            decode_cell(&serde_json::json!(["blob", "00FF"])).unwrap(),
            SqlValue::Blob(vec![0, 255])
        );
        assert_eq!(
            decode_cell(&serde_json::json!(["integer", 42])).unwrap(),
            SqlValue::Integer(42)
        );
        assert_eq!(
            decode_cell(&serde_json::json!(["null", null])).unwrap(),
            SqlValue::Null
        );
        assert!(decode_cell(&serde_json::json!(["blob", "0Z"])).is_err());
        assert!(decode_cell(&serde_json::json!(["integer", "42"])).is_err());
        assert!(decode_cell(&serde_json::json!(["unknown", null])).is_err());
    }
}
