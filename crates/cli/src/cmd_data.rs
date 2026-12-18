//! Databases, DNS, and Mail CLI subcommands mapped to `/v1/*` control-plane routes.
#![forbid(unsafe_code)]

use crate::http::{parse_body_arg, ApiCall, HttpMethod};
use clap::Subcommand;
use serde_json::{json, Value};

/// Database management subcommands (`/v1/databases*`).
#[derive(Subcommand, Debug, Clone, PartialEq, Eq)]
pub enum Databases {
    /// List databases for the active tenant (`GET /v1/databases`).
    List,
    /// Create a database (`POST /v1/databases`).
    Create {
        /// Request body JSON or `@<file_path>` (e.g. `{"name":"appdb","engine":"postgresql"}`).
        #[arg(long)]
        body: Option<String>,
        /// Database name (used when `--body` is omitted).
        #[arg(long)]
        name: Option<String>,
        /// Database engine: `postgresql` or `mariadb` (used when `--body` is omitted).
        #[arg(long)]
        engine: Option<String>,
    },
    /// Get database details and users (`GET /v1/databases/{id}`).
    Get {
        /// Database UUID.
        id: String,
    },
    /// Delete a database (`DELETE /v1/databases/{id}`).
    Delete {
        /// Database UUID.
        id: String,
    },
    /// Execute a read-only SQL query against a database (`POST /v1/databases/{id}/query`).
    Query {
        /// Database UUID.
        id: String,
        /// Read-only SQL query string (used when `--body` is omitted).
        #[arg(long)]
        query: Option<String>,
        /// Request body JSON or `@<file_path>` (e.g. `{"query":"SELECT 1"}`).
        #[arg(long)]
        body: Option<String>,
    },
}

/// DNS zone, record, and DNSSEC subcommands (`/v1/dns/*`).
#[derive(Subcommand, Debug, Clone, PartialEq, Eq)]
pub enum Dns {
    /// List DNS zones (`GET /v1/dns/zones`).
    ListZones,
    /// Create a DNS zone (`POST /v1/dns/zones`).
    CreateZone {
        /// Request body JSON or `@<file_path>` (e.g. `{"domain":"example.com","default_ttl":300}`).
        #[arg(long)]
        body: Option<String>,
        /// Zone domain name (used when `--body` is omitted).
        #[arg(long)]
        domain: Option<String>,
        /// Default TTL in seconds (optional when `--body` is omitted).
        #[arg(long)]
        default_ttl: Option<u32>,
    },
    /// Delete a DNS zone (`DELETE /v1/dns/zones/{id}`).
    DeleteZone {
        /// DNS zone UUID.
        id: String,
    },
    /// List records for a DNS zone (`GET /v1/dns/zones/{zone_id}`).
    ListRecords {
        /// DNS zone UUID.
        zone_id: String,
    },
    /// Create (`POST /v1/dns/zones/{zone_id}/records`) or update (`PUT .../records/{record_id}`) a record.
    UpsertRecord {
        /// DNS zone UUID.
        zone_id: String,
        /// Existing record UUID to update via `PUT`; omit to create a new record via `POST`.
        #[arg(long)]
        record_id: Option<String>,
        /// Request body JSON or `@<file_path>` (`name`, `record_type`, `value`, optional `ttl`, `priority`).
        #[arg(long)]
        body: String,
    },
    /// Inspect DNSSEC keys/status for a zone (`GET /v1/dns/zones/{zone_id}/dnssec`).
    DnssecStatus {
        /// DNS zone UUID.
        zone_id: String,
    },
}

/// Mail domain, mailbox account, and DKIM subcommands (`/v1/mail/*`).
#[derive(Subcommand, Debug, Clone, PartialEq, Eq)]
pub enum Mail {
    /// List mail domains (`GET /v1/mail/domains`).
    ListDomains,
    /// Create a mail domain (`POST /v1/mail/domains`).
    CreateDomain {
        /// Request body JSON or `@<file_path>` (`domain`, `node_id`, optional `dns_zone_id`, `active`).
        #[arg(long)]
        body: String,
    },
    /// Delete a mail domain (`DELETE /v1/mail/domains/{id}`).
    DeleteDomain {
        /// Mail domain UUID.
        id: String,
    },
    /// List mailbox accounts for a mail domain (`GET /v1/mail/domains/{domain_id}/mailboxes`).
    ListAccounts {
        /// Mail domain UUID.
        domain_id: String,
    },
    /// Create a mailbox account (`POST /v1/mail/domains/{domain_id}/mailboxes`).
    CreateAccount {
        /// Mail domain UUID.
        domain_id: String,
        /// Request body JSON or `@<file_path>` (`address` or `local_part`, `password`, optional `quota_bytes`, `active`).
        #[arg(long)]
        body: String,
    },
    /// Get (`GET /v1/mail/domains/{domain_id}/dkim`) or upsert (`POST ...`) DKIM configuration.
    Dkim {
        /// Mail domain UUID.
        domain_id: String,
        /// Optional request body JSON or `@<file_path>` to upsert/rotate DKIM; omit to fetch current DKIM state.
        #[arg(long)]
        body: Option<String>,
    },
}

impl Databases {
    /// Convert a [`Databases`] subcommand into an [`ApiCall`].
    pub fn to_api_call(
        &self,
        tenant_id: Option<String>,
        idempotency_key: Option<String>,
    ) -> Result<ApiCall, String> {
        let (method, path, body) = match self {
            Databases::List => (HttpMethod::Get, "/v1/databases".to_string(), None),
            Databases::Create { body, name, engine } => {
                let payload = match body {
                    Some(raw) => parse_json_object(raw)?,
                    None => {
                        let db_name = name
                            .as_deref()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .ok_or_else(|| {
                                "Provide either --body or both --name and --engine".to_string()
                            })?;
                        let raw_engine = engine
                            .as_deref()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .ok_or_else(|| {
                                "Provide either --body or both --name and --engine".to_string()
                            })?;
                        let normalized_engine = raw_engine.to_ascii_lowercase();
                        if !matches!(normalized_engine.as_str(), "postgresql" | "mariadb") {
                            return Err(format!(
                                "Unsupported database engine '{raw_engine}': expected 'postgresql' or 'mariadb'"
                            ));
                        }
                        json!({
                            "name": db_name,
                            "engine": normalized_engine,
                        })
                    }
                };
                (HttpMethod::Post, "/v1/databases".to_string(), Some(payload))
            }
            Databases::Get { id } => {
                let uuid = validate_uuid(id, "database id")?;
                (HttpMethod::Get, format!("/v1/databases/{uuid}"), None)
            }
            Databases::Delete { id } => {
                let uuid = validate_uuid(id, "database id")?;
                (HttpMethod::Delete, format!("/v1/databases/{uuid}"), None)
            }
            Databases::Query { id, query, body } => {
                let uuid = validate_uuid(id, "database id")?;
                let payload = match body {
                    Some(raw) => parse_json_object(raw)?,
                    None => {
                        let sql = query
                            .as_deref()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .ok_or_else(|| "Provide either --query or --body".to_string())?;
                        json!({ "query": sql })
                    }
                };
                (
                    HttpMethod::Post,
                    format!("/v1/databases/{uuid}/query"),
                    Some(payload),
                )
            }
        };

        Ok(ApiCall {
            method,
            path,
            body,
            idempotency_key,
            tenant_id,
        })
    }
}

impl Dns {
    /// Convert a [`Dns`] subcommand into an [`ApiCall`].
    pub fn to_api_call(
        &self,
        tenant_id: Option<String>,
        idempotency_key: Option<String>,
    ) -> Result<ApiCall, String> {
        let (method, path, body) = match self {
            Dns::ListZones => (HttpMethod::Get, "/v1/dns/zones".to_string(), None),
            Dns::CreateZone {
                body,
                domain,
                default_ttl,
            } => {
                let payload = match body {
                    Some(raw) => parse_json_object(raw)?,
                    None => {
                        let zone_domain = domain
                            .as_deref()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .ok_or_else(|| "Provide either --body or --domain".to_string())?;
                        let mut obj = json!({ "domain": zone_domain });
                        if let Some(ttl) = default_ttl {
                            obj["default_ttl"] = json!(ttl);
                        }
                        obj
                    }
                };
                (HttpMethod::Post, "/v1/dns/zones".to_string(), Some(payload))
            }
            Dns::DeleteZone { id } => {
                let uuid = validate_uuid(id, "zone id")?;
                (HttpMethod::Delete, format!("/v1/dns/zones/{uuid}"), None)
            }
            Dns::ListRecords { zone_id } => {
                let uuid = validate_uuid(zone_id, "zone id")?;
                (HttpMethod::Get, format!("/v1/dns/zones/{uuid}"), None)
            }
            Dns::UpsertRecord {
                zone_id,
                record_id,
                body,
            } => {
                let zone_uuid = validate_uuid(zone_id, "zone id")?;
                let payload = parse_json_object(body)?;
                match record_id {
                    Some(rid) => {
                        let rec_uuid = validate_uuid(rid, "record id")?;
                        (
                            HttpMethod::Put,
                            format!("/v1/dns/zones/{zone_uuid}/records/{rec_uuid}"),
                            Some(payload),
                        )
                    }
                    None => (
                        HttpMethod::Post,
                        format!("/v1/dns/zones/{zone_uuid}/records"),
                        Some(payload),
                    ),
                }
            }
            Dns::DnssecStatus { zone_id } => {
                let uuid = validate_uuid(zone_id, "zone id")?;
                (
                    HttpMethod::Get,
                    format!("/v1/dns/zones/{uuid}/dnssec"),
                    None,
                )
            }
        };

        Ok(ApiCall {
            method,
            path,
            body,
            idempotency_key,
            tenant_id,
        })
    }
}

impl Mail {
    /// Convert a [`Mail`] subcommand into an [`ApiCall`].
    pub fn to_api_call(
        &self,
        tenant_id: Option<String>,
        idempotency_key: Option<String>,
    ) -> Result<ApiCall, String> {
        let (method, path, body) = match self {
            Mail::ListDomains => (HttpMethod::Get, "/v1/mail/domains".to_string(), None),
            Mail::CreateDomain { body } => {
                let payload = parse_json_object(body)?;
                (
                    HttpMethod::Post,
                    "/v1/mail/domains".to_string(),
                    Some(payload),
                )
            }
            Mail::DeleteDomain { id } => {
                let uuid = validate_uuid(id, "mail domain id")?;
                (HttpMethod::Delete, format!("/v1/mail/domains/{uuid}"), None)
            }
            Mail::ListAccounts { domain_id } => {
                let uuid = validate_uuid(domain_id, "mail domain id")?;
                (
                    HttpMethod::Get,
                    format!("/v1/mail/domains/{uuid}/mailboxes"),
                    None,
                )
            }
            Mail::CreateAccount { domain_id, body } => {
                let uuid = validate_uuid(domain_id, "mail domain id")?;
                let payload = parse_json_object(body)?;
                (
                    HttpMethod::Post,
                    format!("/v1/mail/domains/{uuid}/mailboxes"),
                    Some(payload),
                )
            }
            Mail::Dkim { domain_id, body } => {
                let uuid = validate_uuid(domain_id, "mail domain id")?;
                let path = format!("/v1/mail/domains/{uuid}/dkim");
                match body {
                    Some(raw) => (HttpMethod::Post, path, Some(parse_json_object(raw)?)),
                    None => (HttpMethod::Get, path, None),
                }
            }
        };

        Ok(ApiCall {
            method,
            path,
            body,
            idempotency_key,
            tenant_id,
        })
    }
}

fn validate_uuid(raw: &str, label: &str) -> Result<String, String> {
    let value = raw.trim();
    let bytes = value.as_bytes();
    let valid = bytes.len() == 36
        && bytes.iter().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                *b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        });
    if !valid {
        return Err(format!("Invalid {label} '{raw}': expected a UUID"));
    }
    Ok(value.to_string())
}

fn parse_json_object(raw: &str) -> Result<Value, String> {
    let value = parse_body_arg(raw)?;
    if !value.is_object() {
        return Err("Request body must be a JSON object".to_string());
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::NamedTempFile;

    const SAMPLE_ID: &str = "11111111-1111-1111-1111-111111111111";
    const SAMPLE_ID_2: &str = "22222222-2222-2222-2222-222222222222";

    #[test]
    fn databases_subcommands_map_to_expected_routes() {
        let list = Databases::List
            .to_api_call(Some(SAMPLE_ID.into()), None)
            .unwrap();
        assert_eq!(list.method, HttpMethod::Get);
        assert_eq!(list.path, "/v1/databases");
        assert_eq!(list.body, None);
        assert_eq!(list.tenant_id.as_deref(), Some(SAMPLE_ID));

        let create_flags = Databases::Create {
            body: None,
            name: Some("app_db".into()),
            engine: Some("PostgreSQL".into()),
        }
        .to_api_call(None, Some("idem-1".into()))
        .unwrap();
        assert_eq!(create_flags.method, HttpMethod::Post);
        assert_eq!(create_flags.path, "/v1/databases");
        assert_eq!(
            create_flags.body,
            Some(json!({"name": "app_db", "engine": "postgresql"}))
        );
        assert_eq!(create_flags.idempotency_key.as_deref(), Some("idem-1"));

        let mut tmp = NamedTempFile::new().unwrap();
        write!(tmp, r#"{{"name":"shop_db","engine":"mariadb"}}"#).unwrap();
        let create_file = Databases::Create {
            body: Some(format!("@{}", tmp.path().display())),
            name: None,
            engine: None,
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(
            create_file.body,
            Some(json!({"name": "shop_db", "engine": "mariadb"}))
        );

        let get = Databases::Get {
            id: SAMPLE_ID.into(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(get.method, HttpMethod::Get);
        assert_eq!(get.path, format!("/v1/databases/{SAMPLE_ID}"));

        let del = Databases::Delete {
            id: SAMPLE_ID.into(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(del.method, HttpMethod::Delete);
        assert_eq!(del.path, format!("/v1/databases/{SAMPLE_ID}"));

        let query = Databases::Query {
            id: SAMPLE_ID.into(),
            query: Some("SELECT 1".into()),
            body: None,
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(query.method, HttpMethod::Post);
        assert_eq!(query.path, format!("/v1/databases/{SAMPLE_ID}/query"));
        assert_eq!(query.body, Some(json!({"query": "SELECT 1"})));
    }

    #[test]
    fn dns_subcommands_map_to_expected_routes() {
        let list = Dns::ListZones.to_api_call(None, None).unwrap();
        assert_eq!(list.method, HttpMethod::Get);
        assert_eq!(list.path, "/v1/dns/zones");

        let create = Dns::CreateZone {
            body: None,
            domain: Some("example.com".into()),
            default_ttl: Some(600),
        }
        .to_api_call(None, Some("idem-dns".into()))
        .unwrap();
        assert_eq!(create.method, HttpMethod::Post);
        assert_eq!(create.path, "/v1/dns/zones");
        assert_eq!(
            create.body,
            Some(json!({"domain": "example.com", "default_ttl": 600}))
        );

        let delete = Dns::DeleteZone {
            id: SAMPLE_ID.into(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(delete.method, HttpMethod::Delete);
        assert_eq!(delete.path, format!("/v1/dns/zones/{SAMPLE_ID}"));

        let records = Dns::ListRecords {
            zone_id: SAMPLE_ID.into(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(records.method, HttpMethod::Get);
        assert_eq!(records.path, format!("/v1/dns/zones/{SAMPLE_ID}"));

        let create_rec = Dns::UpsertRecord {
            zone_id: SAMPLE_ID.into(),
            record_id: None,
            body: r#"{"name":"www","record_type":"A","value":"203.0.113.10","ttl":300}"#.into(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(create_rec.method, HttpMethod::Post);
        assert_eq!(
            create_rec.path,
            format!("/v1/dns/zones/{SAMPLE_ID}/records")
        );

        let update_rec = Dns::UpsertRecord {
            zone_id: SAMPLE_ID.into(),
            record_id: Some(SAMPLE_ID_2.into()),
            body: r#"{"name":"www","record_type":"A","value":"203.0.113.11"}"#.into(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(update_rec.method, HttpMethod::Put);
        assert_eq!(
            update_rec.path,
            format!("/v1/dns/zones/{SAMPLE_ID}/records/{SAMPLE_ID_2}")
        );

        let dnssec = Dns::DnssecStatus {
            zone_id: SAMPLE_ID.into(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(dnssec.method, HttpMethod::Get);
        assert_eq!(dnssec.path, format!("/v1/dns/zones/{SAMPLE_ID}/dnssec"));
    }

    #[test]
    fn mail_subcommands_map_to_expected_routes() {
        let list = Mail::ListDomains.to_api_call(None, None).unwrap();
        assert_eq!(list.method, HttpMethod::Get);
        assert_eq!(list.path, "/v1/mail/domains");

        let create_dom = Mail::CreateDomain {
            body: format!(r#"{{"domain":"example.org","node_id":"{SAMPLE_ID}"}}"#),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(create_dom.method, HttpMethod::Post);
        assert_eq!(create_dom.path, "/v1/mail/domains");

        let del_dom = Mail::DeleteDomain {
            id: SAMPLE_ID.into(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(del_dom.method, HttpMethod::Delete);
        assert_eq!(del_dom.path, format!("/v1/mail/domains/{SAMPLE_ID}"));

        let list_acc = Mail::ListAccounts {
            domain_id: SAMPLE_ID.into(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(list_acc.method, HttpMethod::Get);
        assert_eq!(
            list_acc.path,
            format!("/v1/mail/domains/{SAMPLE_ID}/mailboxes")
        );

        let create_acc = Mail::CreateAccount {
            domain_id: SAMPLE_ID.into(),
            body: r#"{"local_part":"alice","password":"secret-password"}"#.into(),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(create_acc.method, HttpMethod::Post);
        assert_eq!(
            create_acc.path,
            format!("/v1/mail/domains/{SAMPLE_ID}/mailboxes")
        );

        let dkim_get = Mail::Dkim {
            domain_id: SAMPLE_ID.into(),
            body: None,
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(dkim_get.method, HttpMethod::Get);
        assert_eq!(dkim_get.path, format!("/v1/mail/domains/{SAMPLE_ID}/dkim"));

        let dkim_post = Mail::Dkim {
            domain_id: SAMPLE_ID.into(),
            body: Some(r#"{"selector":"default","enabled":true}"#.into()),
        }
        .to_api_call(None, None)
        .unwrap();
        assert_eq!(dkim_post.method, HttpMethod::Post);
        assert_eq!(dkim_post.path, format!("/v1/mail/domains/{SAMPLE_ID}/dkim"));
        assert_eq!(
            dkim_post.body,
            Some(json!({"selector": "default", "enabled": true}))
        );
    }

    #[test]
    fn validates_ids_and_arguments() {
        assert!(Databases::Get {
            id: "../etc/passwd".into()
        }
        .to_api_call(None, None)
        .is_err());

        assert!(Databases::Create {
            body: None,
            name: None,
            engine: None,
        }
        .to_api_call(None, None)
        .is_err());

        assert!(Databases::Create {
            body: None,
            name: Some("db".into()),
            engine: Some("sqlite".into()),
        }
        .to_api_call(None, None)
        .is_err());

        assert!(Databases::Create {
            body: Some("[1,2,3]".into()),
            name: None,
            engine: None,
        }
        .to_api_call(None, None)
        .is_err());

        assert!(Databases::Query {
            id: SAMPLE_ID.into(),
            query: Some("   ".into()),
            body: None,
        }
        .to_api_call(None, None)
        .is_err());

        assert!(Dns::CreateZone {
            body: None,
            domain: None,
            default_ttl: None,
        }
        .to_api_call(None, None)
        .is_err());

        assert!(Dns::UpsertRecord {
            zone_id: SAMPLE_ID.into(),
            record_id: Some("not-a-uuid".into()),
            body: r#"{"name":"www","record_type":"A","value":"1.2.3.4"}"#.into(),
        }
        .to_api_call(None, None)
        .is_err());

        assert!(Mail::CreateDomain {
            body: "not-json".into(),
        }
        .to_api_call(None, None)
        .is_err());

        assert!(Mail::Dkim {
            domain_id: "bad-id".into(),
            body: None,
        }
        .to_api_call(None, None)
        .is_err());
    }
}
