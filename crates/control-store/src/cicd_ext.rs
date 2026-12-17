#![forbid(unsafe_code)]

//! Sprint 31 persistence: Git-native CI/CD targets & signed webhooks,
//! Nixpacks/Buildpacks multi-language builds & failure diagnostics,
//! ephemeral preview environments, staging/production promotions,
//! scheduled deployment windows, two-person approval gates, and
//! GitHub Actions OIDC trust bindings & artifact digests.

use crate::{ControlStore, StoreError};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const SUPPORTED_BUILD_SYSTEMS: &[&str] = &["nixpacks", "buildpacks", "podman-dockerfile"];
pub const SUPPORTED_BUILD_LANGUAGES: &[&str] = &["nodejs", "python", "rust", "go", "static"];

pub fn is_supported_build_system(s: &str) -> bool {
    SUPPORTED_BUILD_SYSTEMS.contains(&s)
}

pub fn is_supported_build_language(s: &str) -> bool {
    SUPPORTED_BUILD_LANGUAGES.contains(&s)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BuildFailureDiagnostic {
    pub phase: String,
    pub error_code: String,
    pub failing_command: String,
    pub root_cause_hint: String,
    pub remediation: String,
}

#[derive(Debug, Clone)]
pub struct SimulatedBuildOutcome {
    pub status: String,
    pub exit_code: i32,
    pub image_digest: Option<String>,
    pub build_logs: String,
    pub diagnostics: Option<BuildFailureDiagnostic>,
    pub duration_ms: u64,
}

pub fn simulate_build_execution(
    target_name: &str,
    build_system: &str,
    language: &str,
    commit_sha: &str,
    fail_phase: Option<&str>,
) -> SimulatedBuildOutcome {
    let short_sha: String = commit_sha.chars().take(7).collect();
    let builder_label = if build_system == "buildpacks" {
        "Cloud Native Buildpacks (paketo-buildpacks/builder-jammy-base)"
    } else {
        "Nixpacks v1.29"
    };

    let (install_cmd, compile_cmd, start_cmd) = match language {
        "nodejs" => (
            "npm ci --prefer-offline",
            "npm run build",
            "node dist/server.js",
        ),
        "python" => (
            "pip install --no-cache-dir -r requirements.txt",
            "python -m compileall -q .",
            "gunicorn app:app --bind 0.0.0.0:8080",
        ),
        "rust" => (
            "cargo fetch --locked",
            "cargo build --release --locked",
            "./target/release/app",
        ),
        "go" => (
            "go mod download",
            "CGO_ENABLED=0 go build -o /out/server ./...",
            "/out/server",
        ),
        _ => (
            "echo 'static assets'",
            "echo 'verified index.html'",
            "nginx -g 'daemon off;'",
        ),
    };

    if let Some(phase) = fail_phase.map(str::trim).filter(|s| !s.is_empty()) {
        let (exit_code, error_code, failing_cmd, hint, remediation) = match phase {
            "detect" => (
                2,
                "ERR_DETECT_MANIFEST",
                format!("{build_system} detect --language {language}"),
                format!("No recognizable {language} project manifest found at repository root."),
                format!("Ensure the required manifest for {language} (e.g. package.json, Cargo.toml, go.mod, requirements.txt, or index.html) exists and is committed."),
            ),
            "install" => (
                1,
                "ERR_DEPENDENCY_INSTALL",
                install_cmd.to_string(),
                format!("Dependency installation failed during {build_system} setup for {language}."),
                "Check lockfile consistency, private registry credentials, or pinned package versions and re-run the build.".to_string(),
            ),
            "package" => (
                3,
                "ERR_OCI_PACKAGE",
                format!("oci-pack --entrypoint '{start_cmd}'"),
                "Container image packaging failed: start command or runtime layer could not be finalized.".to_string(),
                format!("Verify the start command '{start_cmd}' and ensure build output artifacts are present."),
            ),
            _ => (
                101,
                "ERR_COMPILE_FAILED",
                compile_cmd.to_string(),
                format!("Compilation/build step exited non-zero for {language} ({short_sha})."),
                "Inspect the compiler errors in build logs, fix the failing module, and push a new commit.".to_string(),
            ),
        };

        let logs = format!(
            "[1/4] {builder_label} :: detect language={language} target={target_name} commit={short_sha}\n\
             [2/4] install :: $ {install_cmd}\n\
             [3/4] compile :: $ {compile_cmd}\n\
             ERROR [{error_code}] phase={phase} command=\"{failing_cmd}\" exit_code={exit_code}\n\
             HINT: {hint}\n"
        );

        return SimulatedBuildOutcome {
            status: "failed".to_string(),
            exit_code,
            image_digest: None,
            build_logs: logs,
            diagnostics: Some(BuildFailureDiagnostic {
                phase: phase.to_string(),
                error_code: error_code.to_string(),
                failing_command: failing_cmd,
                root_cause_hint: hint,
                remediation,
            }),
            duration_ms: 1420,
        };
    }

    // Deterministic 64-hex digest derived from target, language, and commit_sha
    let mut hex_seed = String::new();
    let basis = format!("{target_name}:{build_system}:{language}:{commit_sha}");
    for b in basis.as_bytes() {
        hex_seed.push_str(&format!("{:02x}", b));
    }
    while hex_seed.len() < 64 {
        hex_seed.push_str("0123456789abcdef");
    }
    let digest_hex: String = hex_seed.chars().take(64).collect();
    let image_digest = format!("registry.fusionpanel.local/{target_name}@sha256:{digest_hex}");

    let logs = format!(
        "[1/4] {builder_label} :: detected language={language} target={target_name} commit={short_sha}\n\
         [2/4] install :: $ {install_cmd} (cached)\n\
         [3/4] compile :: $ {compile_cmd} -> OK\n\
         [4/4] package :: entrypoint=\"{start_cmd}\" -> pushed {image_digest}\n"
    );

    SimulatedBuildOutcome {
        status: "succeeded".to_string(),
        exit_code: 0,
        image_digest: Some(image_digest),
        build_logs: logs,
        diagnostics: None,
        duration_ms: 2850,
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct CicdGitTargetRecord {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub project_id: Option<Uuid>,
    pub name: String,
    pub repo_url: String,
    pub branch: String,
    pub provider: String,
    pub build_system: String,
    pub language: String,
    pub domain: String,
    pub webhook_secret_redacted: String,
    pub auto_deploy: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct NewCicdGitTargetSpec {
    pub project_id: Option<Uuid>,
    pub name: String,
    pub repo_url: String,
    pub branch: String,
    pub provider: String,
    pub build_system: String,
    pub language: String,
    pub domain: String,
    pub webhook_secret: String,
    pub auto_deploy: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct CicdBuildRecord {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub target_id: Uuid,
    pub commit_sha: String,
    pub branch: String,
    pub build_system: String,
    pub language: String,
    pub trigger_source: String,
    pub status: String,
    pub exit_code: i32,
    pub image_digest: Option<String>,
    pub build_logs: String,
    pub diagnostics: Option<BuildFailureDiagnostic>,
    pub duration_ms: u64,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct CicdPreviewRecord {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub target_id: Uuid,
    pub build_id: Uuid,
    pub commit_sha: String,
    pub short_sha: String,
    pub pr_number: Option<u32>,
    pub preview_url: String,
    pub status: String,
    pub ttl_hours: u32,
    pub expires_at: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct CicdDeployWindowRecord {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub target_id: Option<Uuid>,
    pub name: String,
    pub environment: String,
    pub window_start: String,
    pub window_end: String,
    pub enabled: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct CicdPromotionRecord {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub target_id: Uuid,
    pub build_id: Uuid,
    pub preview_id: Option<Uuid>,
    pub target_environment: String,
    pub requested_by: String,
    pub approved_by: Option<String>,
    pub status: String,
    pub window_id: Option<Uuid>,
    pub scheduled_for: Option<String>,
    pub rejection_reason: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct CicdOidcBindingRecord {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub target_id: Option<Uuid>,
    pub repo: String,
    pub branch: String,
    pub oidc_subject: String,
    pub issuer: String,
    pub enabled: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct CicdArtifactRecord {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub binding_id: Uuid,
    pub target_id: Option<Uuid>,
    pub repo: String,
    pub branch: String,
    pub oidc_subject: String,
    pub artifact_name: String,
    pub digest: String,
    pub workflow_run_id: String,
    pub verified: bool,
    pub created_at: String,
}

fn redact_secret(secret: &str) -> String {
    if secret.len() <= 4 {
        "****".to_string()
    } else {
        let tail: String = secret
            .chars()
            .rev()
            .take(4)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        format!("****{tail}")
    }
}

/// Durable, server-authored context for a signed webhook job.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct WebhookBuildIntent {
    pub target_id: Uuid,
    pub node_id: Uuid,
    pub commit_sha: String,
    pub branch: String,
    pub pr_number: Option<u32>,
    pub preview: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub manual: bool,
}
fn is_false(value: &bool) -> bool {
    !*value
}

impl ControlStore {
    pub fn ensure_cicd_ext_tables(&self) -> Result<(), StoreError> {
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS cicd_git_targets (
                id TEXT PRIMARY KEY,
                tenant_id TEXT NOT NULL,
                project_id TEXT,
                name TEXT NOT NULL,
                repo_url TEXT NOT NULL,
                branch TEXT NOT NULL,
                provider TEXT NOT NULL,
                build_system TEXT NOT NULL,
                language TEXT NOT NULL,
                domain TEXT NOT NULL,
                webhook_secret TEXT NOT NULL,
                auto_deploy INTEGER NOT NULL DEFAULT 1,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_cicd_targets_tenant ON cicd_git_targets(tenant_id);

            CREATE TABLE IF NOT EXISTS cicd_builds (
                id TEXT PRIMARY KEY,
                tenant_id TEXT NOT NULL,
                target_id TEXT NOT NULL,
                commit_sha TEXT NOT NULL,
                branch TEXT NOT NULL,
                build_system TEXT NOT NULL,
                language TEXT NOT NULL,
                trigger_source TEXT NOT NULL,
                status TEXT NOT NULL,
                exit_code INTEGER NOT NULL,
                image_digest TEXT,
                build_logs TEXT NOT NULL,
                diagnostics_json TEXT,
                duration_ms INTEGER NOT NULL,
                created_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_cicd_builds_tenant ON cicd_builds(tenant_id, target_id);

            CREATE TABLE IF NOT EXISTS cicd_previews (
                id TEXT PRIMARY KEY,
                tenant_id TEXT NOT NULL,
                target_id TEXT NOT NULL,
                build_id TEXT NOT NULL,
                commit_sha TEXT NOT NULL,
                short_sha TEXT NOT NULL,
                pr_number INTEGER,
                preview_url TEXT NOT NULL,
                status TEXT NOT NULL,
                ttl_hours INTEGER NOT NULL,
                expires_at TEXT NOT NULL,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_cicd_previews_tenant ON cicd_previews(tenant_id);

            CREATE TABLE IF NOT EXISTS cicd_deploy_windows (
                id TEXT PRIMARY KEY,
                tenant_id TEXT NOT NULL,
                target_id TEXT,
                name TEXT NOT NULL,
                environment TEXT NOT NULL,
                window_start TEXT NOT NULL,
                window_end TEXT NOT NULL,
                enabled INTEGER NOT NULL DEFAULT 1,
                created_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_cicd_windows_tenant ON cicd_deploy_windows(tenant_id);

            CREATE TABLE IF NOT EXISTS cicd_promotions (
                id TEXT PRIMARY KEY,
                tenant_id TEXT NOT NULL,
                target_id TEXT NOT NULL,
                build_id TEXT NOT NULL,
                preview_id TEXT,
                target_environment TEXT NOT NULL,
                requested_by TEXT NOT NULL,
                approved_by TEXT,
                status TEXT NOT NULL,
                window_id TEXT,
                scheduled_for TEXT,
                rejection_reason TEXT,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_cicd_promotions_tenant ON cicd_promotions(tenant_id);
            CREATE TABLE IF NOT EXISTS cicd_production_requesters (
                promotion_id TEXT PRIMARY KEY,
                tenant_id TEXT NOT NULL,
                user_id TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS cicd_release_links (
                promotion_id TEXT PRIMARY KEY,
                tenant_id TEXT NOT NULL,
                job_id TEXT NOT NULL UNIQUE,
                image_digest TEXT NOT NULL,
                approver TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS cicd_oidc_bindings (
                id TEXT PRIMARY KEY,
                tenant_id TEXT NOT NULL,
                target_id TEXT,
                repo TEXT NOT NULL,
                branch TEXT NOT NULL,
                oidc_subject TEXT NOT NULL,
                issuer TEXT NOT NULL,
                enabled INTEGER NOT NULL DEFAULT 1,
                created_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_cicd_oidc_bindings_tenant ON cicd_oidc_bindings(tenant_id);

            CREATE TABLE IF NOT EXISTS cicd_oidc_artifacts (
                id TEXT PRIMARY KEY,
                tenant_id TEXT NOT NULL,
                binding_id TEXT NOT NULL,
                target_id TEXT,
                repo TEXT NOT NULL,
                branch TEXT NOT NULL,
                oidc_subject TEXT NOT NULL,
                artifact_name TEXT NOT NULL,
                digest TEXT NOT NULL,
                workflow_run_id TEXT NOT NULL,
                verified INTEGER NOT NULL DEFAULT 1,
                created_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_cicd_oidc_artifacts_tenant ON cicd_oidc_artifacts(tenant_id);",
        )?;
        Ok(())
    }

    // -----------------------------------------------------------------------
    // DEP-01 / DEP-02: Git Targets
    // -----------------------------------------------------------------------

    pub fn create_cicd_git_target(
        &self,
        tenant_id: Uuid,
        spec: &NewCicdGitTargetSpec,
        now: &str,
    ) -> Result<CicdGitTargetRecord, StoreError> {
        self.ensure_cicd_ext_tables()?;
        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO cicd_git_targets (
                id, tenant_id, project_id, name, repo_url, branch, provider,
                build_system, language, domain, webhook_secret, auto_deploy,
                created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?13)",
            params![
                id.to_string(),
                tenant_id.to_string(),
                spec.project_id.map(|u| u.to_string()),
                spec.name,
                spec.repo_url,
                spec.branch,
                spec.provider,
                spec.build_system,
                spec.language,
                spec.domain,
                spec.webhook_secret,
                if spec.auto_deploy { 1i64 } else { 0i64 },
                now,
            ],
        )?;
        Ok(CicdGitTargetRecord {
            id,
            tenant_id,
            project_id: spec.project_id,
            name: spec.name.clone(),
            repo_url: spec.repo_url.clone(),
            branch: spec.branch.clone(),
            provider: spec.provider.clone(),
            build_system: spec.build_system.clone(),
            language: spec.language.clone(),
            domain: spec.domain.clone(),
            webhook_secret_redacted: redact_secret(&spec.webhook_secret),
            auto_deploy: spec.auto_deploy,
            created_at: now.to_string(),
            updated_at: now.to_string(),
        })
    }

    pub fn list_cicd_git_targets(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<CicdGitTargetRecord>, StoreError> {
        self.ensure_cicd_ext_tables()?;
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, project_id, name, repo_url, branch, provider,
                    build_system, language, domain, webhook_secret, auto_deploy,
                    created_at, updated_at
             FROM cicd_git_targets
             WHERE tenant_id = ?1
             ORDER BY created_at DESC",
        )?;
        let rows = stmt.query_map(params![tenant_id.to_string()], row_to_target)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn get_cicd_git_target(
        &self,
        tenant_id: Uuid,
        target_id: Uuid,
    ) -> Result<Option<CicdGitTargetRecord>, StoreError> {
        self.ensure_cicd_ext_tables()?;
        self.conn
            .query_row(
                "SELECT id, tenant_id, project_id, name, repo_url, branch, provider,
                        build_system, language, domain, webhook_secret, auto_deploy,
                        created_at, updated_at
                 FROM cicd_git_targets
                 WHERE id = ?1 AND tenant_id = ?2",
                params![target_id.to_string(), tenant_id.to_string()],
                row_to_target,
            )
            .optional()
            .map_err(StoreError::from)
    }

    pub fn get_cicd_git_target_with_secret(
        &self,
        target_id: Uuid,
    ) -> Result<Option<(CicdGitTargetRecord, String)>, StoreError> {
        self.ensure_cicd_ext_tables()?;
        self.conn
            .query_row(
                "SELECT id, tenant_id, project_id, name, repo_url, branch, provider,
                        build_system, language, domain, webhook_secret, auto_deploy,
                        created_at, updated_at
                 FROM cicd_git_targets
                 WHERE id = ?1",
                params![target_id.to_string()],
                |row| {
                    let secret: String = row.get(10)?;
                    let rec = row_to_target(row)?;
                    Ok((rec, secret))
                },
            )
            .optional()
            .map_err(StoreError::from)
    }

    pub fn delete_cicd_git_target(
        &self,
        tenant_id: Uuid,
        target_id: Uuid,
    ) -> Result<bool, StoreError> {
        self.ensure_cicd_ext_tables()?;
        let affected = self.conn.execute(
            "DELETE FROM cicd_git_targets WHERE id = ?1 AND tenant_id = ?2",
            params![target_id.to_string(), tenant_id.to_string()],
        )?;
        Ok(affected > 0)
    }

    // -----------------------------------------------------------------------
    // DEP-03 / DEP-11: Builds & Failure Diagnostics
    // -----------------------------------------------------------------------

    /// Atomically record a terminal webhook job and its preview, once. The
    /// caller validates the node result and the stored intent before calling.
    pub fn complete_webhook_build(
        &self,
        tenant: Uuid,
        request_id: Uuid,
        intent: &WebhookBuildIntent,
        outcome: &SimulatedBuildOutcome,
        now: &str,
        expires_at: &str,
    ) -> Result<serde_json::Value, StoreError> {
        let tx = self.conn.unchecked_transaction()?;
        let resource = self.get_tenant_resource(tenant, request_id)?;
        if resource.desired_state.get("kind").and_then(|v| v.as_str()) != Some("webhook_intent")
            || resource.desired_state.get("intent") != Some(&serde_json::to_value(intent)?)
        {
            return Err(StoreError::Parse("webhook intent mismatch".into()));
        }
        if let Some(result) = resource.observed_state {
            tx.commit()?;
            return Ok(result);
        }
        let target = self
            .get_cicd_git_target(tenant, intent.target_id)?
            .ok_or(StoreError::NotFound(intent.target_id))?;
        let build = self.record_cicd_build(
            tenant,
            target.id,
            &intent.commit_sha,
            &intent.branch,
            &target.build_system,
            &target.language,
            if intent.manual {
                "manual_push"
            } else {
                "webhook"
            },
            outcome,
            now,
        )?;
        let preview = if outcome.status == "succeeded" && intent.preview {
            let mut preview = self.create_cicd_preview(
                tenant,
                target.id,
                build.id,
                &intent.commit_sha,
                &target.domain,
                intent.pr_number,
                24,
                expires_at,
                now,
            )?;
            // The preview ID also identifies the isolated Compose project on the node.
            tx.execute(
                "UPDATE cicd_previews SET id = ?1 WHERE id = ?2 AND tenant_id = ?3",
                params![
                    request_id.to_string(),
                    preview.id.to_string(),
                    tenant.to_string()
                ],
            )?;
            preview.id = request_id;
            Some(preview)
        } else {
            None
        };
        let result = serde_json::json!({"build_id":build.id,"preview_id":preview.map(|p| p.id)});
        tx.execute("UPDATE resources SET observed_state = ?1, revision = revision + 1 WHERE resource_id = ?2 AND tenant_id = ?3",
            params![serde_json::to_string(&result)?, request_id.to_string(), tenant.to_string()])?;
        tx.commit()?;
        Ok(result)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn record_cicd_build(
        &self,
        tenant_id: Uuid,
        target_id: Uuid,
        commit_sha: &str,
        branch: &str,
        build_system: &str,
        language: &str,
        trigger_source: &str,
        outcome: &SimulatedBuildOutcome,
        now: &str,
    ) -> Result<CicdBuildRecord, StoreError> {
        self.ensure_cicd_ext_tables()?;
        let id = Uuid::new_v4();
        let diag_json = outcome
            .diagnostics
            .as_ref()
            .map(serde_json::to_string)
            .transpose()?;
        self.conn.execute(
            "INSERT INTO cicd_builds (
                id, tenant_id, target_id, commit_sha, branch, build_system, language,
                trigger_source, status, exit_code, image_digest, build_logs,
                diagnostics_json, duration_ms, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
            params![
                id.to_string(),
                tenant_id.to_string(),
                target_id.to_string(),
                commit_sha,
                branch,
                build_system,
                language,
                trigger_source,
                outcome.status,
                outcome.exit_code,
                outcome.image_digest,
                outcome.build_logs,
                diag_json,
                outcome.duration_ms as i64,
                now,
            ],
        )?;
        Ok(CicdBuildRecord {
            id,
            tenant_id,
            target_id,
            commit_sha: commit_sha.to_string(),
            branch: branch.to_string(),
            build_system: build_system.to_string(),
            language: language.to_string(),
            trigger_source: trigger_source.to_string(),
            status: outcome.status.clone(),
            exit_code: outcome.exit_code,
            image_digest: outcome.image_digest.clone(),
            build_logs: outcome.build_logs.clone(),
            diagnostics: outcome.diagnostics.clone(),
            duration_ms: outcome.duration_ms,
            created_at: now.to_string(),
        })
    }

    pub fn list_cicd_builds(
        &self,
        tenant_id: Uuid,
        target_id: Option<Uuid>,
    ) -> Result<Vec<CicdBuildRecord>, StoreError> {
        self.ensure_cicd_ext_tables()?;
        let mut out = Vec::new();
        if let Some(tid) = target_id {
            let mut stmt = self.conn.prepare(
                "SELECT id, tenant_id, target_id, commit_sha, branch, build_system, language,
                        trigger_source, status, exit_code, image_digest, build_logs,
                        diagnostics_json, duration_ms, created_at
                 FROM cicd_builds
                 WHERE tenant_id = ?1 AND target_id = ?2
                 ORDER BY created_at DESC",
            )?;
            let rows = stmt.query_map(
                params![tenant_id.to_string(), tid.to_string()],
                row_to_build,
            )?;
            for row in rows {
                out.push(row?);
            }
        } else {
            let mut stmt = self.conn.prepare(
                "SELECT id, tenant_id, target_id, commit_sha, branch, build_system, language,
                        trigger_source, status, exit_code, image_digest, build_logs,
                        diagnostics_json, duration_ms, created_at
                 FROM cicd_builds
                 WHERE tenant_id = ?1
                 ORDER BY created_at DESC",
            )?;
            let rows = stmt.query_map(params![tenant_id.to_string()], row_to_build)?;
            for row in rows {
                out.push(row?);
            }
        }
        Ok(out)
    }

    pub fn get_cicd_build(
        &self,
        tenant_id: Uuid,
        build_id: Uuid,
    ) -> Result<Option<CicdBuildRecord>, StoreError> {
        self.ensure_cicd_ext_tables()?;
        self.conn
            .query_row(
                "SELECT id, tenant_id, target_id, commit_sha, branch, build_system, language,
                        trigger_source, status, exit_code, image_digest, build_logs,
                        diagnostics_json, duration_ms, created_at
                 FROM cicd_builds
                 WHERE id = ?1 AND tenant_id = ?2",
                params![build_id.to_string(), tenant_id.to_string()],
                row_to_build,
            )
            .optional()
            .map_err(StoreError::from)
    }

    // -----------------------------------------------------------------------
    // DEP-05: Ephemeral Preview Environments
    // -----------------------------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    pub fn create_cicd_preview(
        &self,
        tenant_id: Uuid,
        target_id: Uuid,
        build_id: Uuid,
        commit_sha: &str,
        domain: &str,
        pr_number: Option<u32>,
        ttl_hours: u32,
        expires_at: &str,
        now: &str,
    ) -> Result<CicdPreviewRecord, StoreError> {
        self.ensure_cicd_ext_tables()?;
        let id = Uuid::new_v4();
        let short_sha: String = commit_sha.chars().take(7).collect();
        let preview_url = format!("https://pr-{short_sha}.preview.{domain}");
        self.conn.execute(
            "INSERT INTO cicd_previews (
                id, tenant_id, target_id, build_id, commit_sha, short_sha,
                pr_number, preview_url, status, ttl_hours, expires_at,
                created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'active', ?9, ?10, ?11, ?11)",
            params![
                id.to_string(),
                tenant_id.to_string(),
                target_id.to_string(),
                build_id.to_string(),
                commit_sha,
                short_sha,
                pr_number.map(|n| n as i64),
                preview_url,
                ttl_hours as i64,
                expires_at,
                now,
            ],
        )?;
        Ok(CicdPreviewRecord {
            id,
            tenant_id,
            target_id,
            build_id,
            commit_sha: commit_sha.to_string(),
            short_sha,
            pr_number,
            preview_url,
            status: "active".to_string(),
            ttl_hours,
            expires_at: expires_at.to_string(),
            created_at: now.to_string(),
            updated_at: now.to_string(),
        })
    }

    pub fn list_cicd_previews(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<CicdPreviewRecord>, StoreError> {
        self.ensure_cicd_ext_tables()?;
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, target_id, build_id, commit_sha, short_sha,
                    pr_number, preview_url, status, ttl_hours, expires_at,
                    created_at, updated_at
             FROM cicd_previews
             WHERE tenant_id = ?1
             ORDER BY created_at DESC",
        )?;
        let rows = stmt.query_map(params![tenant_id.to_string()], row_to_preview)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn update_cicd_preview_status(
        &self,
        tenant_id: Uuid,
        preview_id: Uuid,
        status: &str,
        now: &str,
    ) -> Result<Option<CicdPreviewRecord>, StoreError> {
        self.ensure_cicd_ext_tables()?;
        let affected = self.conn.execute(
            "UPDATE cicd_previews SET status = ?1, updated_at = ?2
             WHERE id = ?3 AND tenant_id = ?4",
            params![status, now, preview_id.to_string(), tenant_id.to_string()],
        )?;
        if affected == 0 {
            return Ok(None);
        }
        self.conn
            .query_row(
                "SELECT id, tenant_id, target_id, build_id, commit_sha, short_sha,
                        pr_number, preview_url, status, ttl_hours, expires_at,
                        created_at, updated_at
                 FROM cicd_previews
                 WHERE id = ?1 AND tenant_id = ?2",
                params![preview_id.to_string(), tenant_id.to_string()],
                row_to_preview,
            )
            .optional()
            .map_err(StoreError::from)
    }

    pub fn cleanup_expired_cicd_previews(
        &self,
        tenant_id: Uuid,
        now: &str,
    ) -> Result<usize, StoreError> {
        self.ensure_cicd_ext_tables()?;
        let affected = self.conn.execute(
            "UPDATE cicd_previews
             SET status = 'cleaned_up', updated_at = ?1
             WHERE tenant_id = ?2 AND status = 'active' AND expires_at <= ?1
               AND id NOT IN (SELECT resource_id FROM resources WHERE tenant_id = ?2)",
            params![now, tenant_id.to_string()],
        )?;
        Ok(affected)
    }

    // -----------------------------------------------------------------------
    // DEP-08: Scheduled Deployment Windows
    // -----------------------------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    pub fn create_cicd_deploy_window(
        &self,
        tenant_id: Uuid,
        target_id: Option<Uuid>,
        name: &str,
        environment: &str,
        window_start: &str,
        window_end: &str,
        enabled: bool,
        now: &str,
    ) -> Result<CicdDeployWindowRecord, StoreError> {
        self.ensure_cicd_ext_tables()?;
        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO cicd_deploy_windows (
                id, tenant_id, target_id, name, environment, window_start, window_end,
                enabled, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                id.to_string(),
                tenant_id.to_string(),
                target_id.map(|u| u.to_string()),
                name,
                environment,
                window_start,
                window_end,
                if enabled { 1i64 } else { 0i64 },
                now,
            ],
        )?;
        Ok(CicdDeployWindowRecord {
            id,
            tenant_id,
            target_id,
            name: name.to_string(),
            environment: environment.to_string(),
            window_start: window_start.to_string(),
            window_end: window_end.to_string(),
            enabled,
            created_at: now.to_string(),
        })
    }

    pub fn list_cicd_deploy_windows(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<CicdDeployWindowRecord>, StoreError> {
        self.ensure_cicd_ext_tables()?;
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, target_id, name, environment, window_start, window_end,
                    enabled, created_at
             FROM cicd_deploy_windows
             WHERE tenant_id = ?1
             ORDER BY created_at DESC",
        )?;
        let rows = stmt.query_map(params![tenant_id.to_string()], row_to_window)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn get_cicd_deploy_window(
        &self,
        tenant_id: Uuid,
        window_id: Uuid,
    ) -> Result<Option<CicdDeployWindowRecord>, StoreError> {
        self.ensure_cicd_ext_tables()?;
        self.conn
            .query_row(
                "SELECT id, tenant_id, target_id, name, environment, window_start, window_end,
                        enabled, created_at
                 FROM cicd_deploy_windows
                 WHERE id = ?1 AND tenant_id = ?2",
                params![window_id.to_string(), tenant_id.to_string()],
                row_to_window,
            )
            .optional()
            .map_err(StoreError::from)
    }

    pub fn delete_cicd_deploy_window(
        &self,
        tenant_id: Uuid,
        window_id: Uuid,
    ) -> Result<bool, StoreError> {
        self.ensure_cicd_ext_tables()?;
        let affected = self.conn.execute(
            "DELETE FROM cicd_deploy_windows WHERE id = ?1 AND tenant_id = ?2",
            params![window_id.to_string(), tenant_id.to_string()],
        )?;
        Ok(affected > 0)
    }

    // -----------------------------------------------------------------------
    // DEP-06 / DEP-09: Promotions & Two-Person Approvals
    // -----------------------------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    pub fn create_cicd_promotion(
        &self,
        tenant_id: Uuid,
        target_id: Uuid,
        build_id: Uuid,
        preview_id: Option<Uuid>,
        target_environment: &str,
        requested_by: &str,
        status: &str,
        window_id: Option<Uuid>,
        scheduled_for: Option<&str>,
        now: &str,
    ) -> Result<CicdPromotionRecord, StoreError> {
        self.ensure_cicd_ext_tables()?;
        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO cicd_promotions (
                id, tenant_id, target_id, build_id, preview_id, target_environment,
                requested_by, approved_by, status, window_id, scheduled_for,
                rejection_reason, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, NULL, ?8, ?9, ?10, NULL, ?11, ?11)",
            params![
                id.to_string(),
                tenant_id.to_string(),
                target_id.to_string(),
                build_id.to_string(),
                preview_id.map(|u| u.to_string()),
                target_environment,
                requested_by,
                status,
                window_id.map(|u| u.to_string()),
                scheduled_for,
                now,
            ],
        )?;
        Ok(CicdPromotionRecord {
            id,
            tenant_id,
            target_id,
            build_id,
            preview_id,
            target_environment: target_environment.to_string(),
            requested_by: requested_by.to_string(),
            approved_by: None,
            status: status.to_string(),
            window_id,
            scheduled_for: scheduled_for.map(str::to_string),
            rejection_reason: None,
            created_at: now.to_string(),
            updated_at: now.to_string(),
        })
    }

    pub fn list_cicd_promotions(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<CicdPromotionRecord>, StoreError> {
        self.ensure_cicd_ext_tables()?;
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, target_id, build_id, preview_id, target_environment,
                    requested_by, approved_by, status, window_id, scheduled_for,
                    rejection_reason, created_at, updated_at
             FROM cicd_promotions
             WHERE tenant_id = ?1
             ORDER BY created_at DESC",
        )?;
        let rows = stmt.query_map(params![tenant_id.to_string()], row_to_promotion)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn get_cicd_promotion(
        &self,
        tenant_id: Uuid,
        promotion_id: Uuid,
    ) -> Result<Option<CicdPromotionRecord>, StoreError> {
        self.ensure_cicd_ext_tables()?;
        self.conn
            .query_row(
                "SELECT id, tenant_id, target_id, build_id, preview_id, target_environment,
                        requested_by, approved_by, status, window_id, scheduled_for,
                        rejection_reason, created_at, updated_at
                 FROM cicd_promotions
                 WHERE id = ?1 AND tenant_id = ?2",
                params![promotion_id.to_string(), tenant_id.to_string()],
                row_to_promotion,
            )
            .optional()
            .map_err(StoreError::from)
    }

    pub fn record_cicd_production_requester(
        &self,
        tenant: Uuid,
        promotion: Uuid,
        user: &str,
    ) -> Result<(), StoreError> {
        self.ensure_cicd_ext_tables()?;
        self.conn.execute(
            "INSERT INTO cicd_production_requesters (promotion_id, tenant_id, user_id)
             SELECT id, tenant_id, requested_by FROM cicd_promotions
             WHERE id = ?1 AND tenant_id = ?2 AND requested_by = ?3
             AND target_environment = 'production' AND status = 'pending_approval'",
            params![promotion.to_string(), tenant.to_string(), user],
        )?;
        Ok(())
    }

    pub fn is_cicd_production_requester(
        &self,
        tenant: Uuid,
        promotion: Uuid,
        user: &str,
    ) -> Result<bool, StoreError> {
        self.ensure_cicd_ext_tables()?;
        self.conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM cicd_production_requesters
             WHERE tenant_id = ?1 AND promotion_id = ?2 AND user_id = ?3)",
                params![tenant.to_string(), promotion.to_string(), user],
                |r| r.get(0),
            )
            .map_err(StoreError::from)
    }

    /// Return the immutable binding for an explicitly authorized release.
    pub fn get_cicd_release_link(
        &self,
        tenant: Uuid,
        promotion: Uuid,
    ) -> Result<Option<(String, String, String)>, StoreError> {
        self.ensure_cicd_ext_tables()?;
        self.conn
            .query_row(
                "SELECT job_id, image_digest, approver FROM cicd_release_links
             WHERE tenant_id = ?1 AND promotion_id = ?2",
                params![tenant.to_string(), promotion.to_string()],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
            .map_err(StoreError::from)
    }

    /// Bind approval and the durable deployment job before publishing the job.
    pub fn bind_cicd_release(
        &mut self,
        tenant: Uuid,
        promotion: Uuid,
        job: Uuid,
        digest: &str,
        approver: &str,
        now: &str,
    ) -> Result<(), StoreError> {
        self.ensure_cicd_ext_tables()?;
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let changed = tx.execute(
            "UPDATE cicd_promotions SET approved_by = ?1, status = 'releasing', updated_at = ?2
             WHERE id = ?3 AND tenant_id = ?4 AND status = 'pending_approval'
             AND target_environment = 'production' AND requested_by != ?1",
            params![approver, now, promotion.to_string(), tenant.to_string()],
        )?;
        if changed != 1 {
            return Err(StoreError::IdempotencyConflict);
        }
        tx.execute(
            "INSERT INTO cicd_release_links (promotion_id, tenant_id, job_id, image_digest, approver)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![promotion.to_string(), tenant.to_string(), job.to_string(), digest, approver],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Only an observed deployment job completion can finish an attested release.
    pub fn finish_cicd_release(
        &mut self,
        job: Uuid,
        status: &str,
        now: &str,
    ) -> Result<(), StoreError> {
        self.ensure_cicd_ext_tables()?;
        if !matches!(status, "deployed" | "release_failed" | "release_uncertain") {
            return Err(StoreError::Parse("invalid release completion".into()));
        }
        self.conn.execute(
            "UPDATE cicd_promotions SET status = ?1, updated_at = ?2
             WHERE status = 'releasing' AND id IN (
                 SELECT promotion_id FROM cicd_release_links WHERE job_id = ?3
             )",
            params![status, now, job.to_string()],
        )?;
        Ok(())
    }

    pub fn approve_cicd_promotion(
        &self,
        tenant_id: Uuid,
        promotion_id: Uuid,
        approved_by: &str,
        new_status: &str,
        now: &str,
    ) -> Result<Option<CicdPromotionRecord>, StoreError> {
        self.ensure_cicd_ext_tables()?;
        let affected = self.conn.execute(
            "UPDATE cicd_promotions
             SET approved_by = ?1, status = ?2, updated_at = ?3
             WHERE id = ?4 AND tenant_id = ?5",
            params![
                approved_by,
                new_status,
                now,
                promotion_id.to_string(),
                tenant_id.to_string(),
            ],
        )?;
        if affected == 0 {
            return Ok(None);
        }
        self.get_cicd_promotion(tenant_id, promotion_id)
    }

    pub fn reject_cicd_promotion(
        &self,
        tenant_id: Uuid,
        promotion_id: Uuid,
        rejected_by: &str,
        reason: Option<&str>,
        now: &str,
    ) -> Result<Option<CicdPromotionRecord>, StoreError> {
        self.ensure_cicd_ext_tables()?;
        let affected = self.conn.execute(
            "UPDATE cicd_promotions
             SET approved_by = ?1, status = 'rejected', rejection_reason = ?2, updated_at = ?3
             WHERE id = ?4 AND tenant_id = ?5",
            params![
                rejected_by,
                reason,
                now,
                promotion_id.to_string(),
                tenant_id.to_string(),
            ],
        )?;
        if affected == 0 {
            return Ok(None);
        }
        self.get_cicd_promotion(tenant_id, promotion_id)
    }

    // -----------------------------------------------------------------------
    // DEP-12: GitHub Actions OIDC Bindings & Artifact Digests
    // -----------------------------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    pub fn create_cicd_oidc_binding(
        &self,
        tenant_id: Uuid,
        target_id: Option<Uuid>,
        repo: &str,
        branch: &str,
        oidc_subject: &str,
        issuer: &str,
        now: &str,
    ) -> Result<CicdOidcBindingRecord, StoreError> {
        self.ensure_cicd_ext_tables()?;
        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO cicd_oidc_bindings (
                id, tenant_id, target_id, repo, branch, oidc_subject, issuer, enabled, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1, ?8)",
            params![
                id.to_string(),
                tenant_id.to_string(),
                target_id.map(|u| u.to_string()),
                repo,
                branch,
                oidc_subject,
                issuer,
                now,
            ],
        )?;
        Ok(CicdOidcBindingRecord {
            id,
            tenant_id,
            target_id,
            repo: repo.to_string(),
            branch: branch.to_string(),
            oidc_subject: oidc_subject.to_string(),
            issuer: issuer.to_string(),
            enabled: true,
            created_at: now.to_string(),
        })
    }

    pub fn list_cicd_oidc_bindings(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<CicdOidcBindingRecord>, StoreError> {
        self.ensure_cicd_ext_tables()?;
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, target_id, repo, branch, oidc_subject, issuer, enabled, created_at
             FROM cicd_oidc_bindings
             WHERE tenant_id = ?1
             ORDER BY created_at DESC",
        )?;
        let rows = stmt.query_map(params![tenant_id.to_string()], row_to_oidc_binding)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn delete_cicd_oidc_binding(
        &self,
        tenant_id: Uuid,
        binding_id: Uuid,
    ) -> Result<bool, StoreError> {
        self.ensure_cicd_ext_tables()?;
        let affected = self.conn.execute(
            "DELETE FROM cicd_oidc_bindings WHERE id = ?1 AND tenant_id = ?2",
            params![binding_id.to_string(), tenant_id.to_string()],
        )?;
        Ok(affected > 0)
    }

    pub fn find_matching_oidc_binding(
        &self,
        tenant_id: Uuid,
        repo: &str,
        branch: &str,
        oidc_subject: &str,
    ) -> Result<Option<CicdOidcBindingRecord>, StoreError> {
        self.ensure_cicd_ext_tables()?;
        self.conn
            .query_row(
                "SELECT id, tenant_id, target_id, repo, branch, oidc_subject, issuer, enabled, created_at
                 FROM cicd_oidc_bindings
                 WHERE tenant_id = ?1 AND repo = ?2 AND branch = ?3 AND oidc_subject = ?4 AND enabled = 1
                 LIMIT 1",
                params![tenant_id.to_string(), repo, branch, oidc_subject],
                row_to_oidc_binding,
            )
            .optional()
            .map_err(StoreError::from)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn record_cicd_oidc_artifact(
        &self,
        tenant_id: Uuid,
        binding_id: Uuid,
        target_id: Option<Uuid>,
        repo: &str,
        branch: &str,
        oidc_subject: &str,
        artifact_name: &str,
        digest: &str,
        workflow_run_id: &str,
        verified: bool,
        now: &str,
    ) -> Result<CicdArtifactRecord, StoreError> {
        self.ensure_cicd_ext_tables()?;
        let id = Uuid::new_v4();
        self.conn.execute(
            "INSERT INTO cicd_oidc_artifacts (
                id, tenant_id, binding_id, target_id, repo, branch, oidc_subject,
                artifact_name, digest, workflow_run_id, verified, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                id.to_string(),
                tenant_id.to_string(),
                binding_id.to_string(),
                target_id.map(|u| u.to_string()),
                repo,
                branch,
                oidc_subject,
                artifact_name,
                digest,
                workflow_run_id,
                if verified { 1i64 } else { 0i64 },
                now,
            ],
        )?;
        Ok(CicdArtifactRecord {
            id,
            tenant_id,
            binding_id,
            target_id,
            repo: repo.to_string(),
            branch: branch.to_string(),
            oidc_subject: oidc_subject.to_string(),
            artifact_name: artifact_name.to_string(),
            digest: digest.to_string(),
            workflow_run_id: workflow_run_id.to_string(),
            verified,
            created_at: now.to_string(),
        })
    }

    pub fn list_cicd_oidc_artifacts(
        &self,
        tenant_id: Uuid,
    ) -> Result<Vec<CicdArtifactRecord>, StoreError> {
        self.ensure_cicd_ext_tables()?;
        let mut stmt = self.conn.prepare(
            "SELECT id, tenant_id, binding_id, target_id, repo, branch, oidc_subject,
                    artifact_name, digest, workflow_run_id, verified, created_at
             FROM cicd_oidc_artifacts
             WHERE tenant_id = ?1
             ORDER BY created_at DESC",
        )?;
        let rows = stmt.query_map(params![tenant_id.to_string()], row_to_oidc_artifact)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }
}

fn parse_uuid_col(raw: String) -> Result<Uuid, rusqlite::Error> {
    Uuid::parse_str(&raw).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
    })
}

fn parse_opt_uuid_col(raw: Option<String>) -> Result<Option<Uuid>, rusqlite::Error> {
    raw.map(parse_uuid_col).transpose()
}

fn row_to_target(row: &rusqlite::Row<'_>) -> Result<CicdGitTargetRecord, rusqlite::Error> {
    let secret: String = row.get(10)?;
    Ok(CicdGitTargetRecord {
        id: parse_uuid_col(row.get(0)?)?,
        tenant_id: parse_uuid_col(row.get(1)?)?,
        project_id: parse_opt_uuid_col(row.get(2)?)?,
        name: row.get(3)?,
        repo_url: row.get(4)?,
        branch: row.get(5)?,
        provider: row.get(6)?,
        build_system: row.get(7)?,
        language: row.get(8)?,
        domain: row.get(9)?,
        webhook_secret_redacted: redact_secret(&secret),
        auto_deploy: row.get::<_, i64>(11)? != 0,
        created_at: row.get(12)?,
        updated_at: row.get(13)?,
    })
}

fn row_to_build(row: &rusqlite::Row<'_>) -> Result<CicdBuildRecord, rusqlite::Error> {
    let diag_raw: Option<String> = row.get(12)?;
    let diagnostics = diag_raw
        .map(|s| {
            serde_json::from_str::<BuildFailureDiagnostic>(&s).map_err(|e| {
                rusqlite::Error::FromSqlConversionFailure(
                    12,
                    rusqlite::types::Type::Text,
                    Box::new(e),
                )
            })
        })
        .transpose()?;
    Ok(CicdBuildRecord {
        id: parse_uuid_col(row.get(0)?)?,
        tenant_id: parse_uuid_col(row.get(1)?)?,
        target_id: parse_uuid_col(row.get(2)?)?,
        commit_sha: row.get(3)?,
        branch: row.get(4)?,
        build_system: row.get(5)?,
        language: row.get(6)?,
        trigger_source: row.get(7)?,
        status: row.get(8)?,
        exit_code: row.get(9)?,
        image_digest: row.get(10)?,
        build_logs: row.get(11)?,
        diagnostics,
        duration_ms: row.get::<_, i64>(13)?.max(0) as u64,
        created_at: row.get(14)?,
    })
}

fn row_to_preview(row: &rusqlite::Row<'_>) -> Result<CicdPreviewRecord, rusqlite::Error> {
    Ok(CicdPreviewRecord {
        id: parse_uuid_col(row.get(0)?)?,
        tenant_id: parse_uuid_col(row.get(1)?)?,
        target_id: parse_uuid_col(row.get(2)?)?,
        build_id: parse_uuid_col(row.get(3)?)?,
        commit_sha: row.get(4)?,
        short_sha: row.get(5)?,
        pr_number: row.get::<_, Option<i64>>(6)?.map(|v| v as u32),
        preview_url: row.get(7)?,
        status: row.get(8)?,
        ttl_hours: row.get::<_, i64>(9)?.max(0) as u32,
        expires_at: row.get(10)?,
        created_at: row.get(11)?,
        updated_at: row.get(12)?,
    })
}

fn row_to_window(row: &rusqlite::Row<'_>) -> Result<CicdDeployWindowRecord, rusqlite::Error> {
    Ok(CicdDeployWindowRecord {
        id: parse_uuid_col(row.get(0)?)?,
        tenant_id: parse_uuid_col(row.get(1)?)?,
        target_id: parse_opt_uuid_col(row.get(2)?)?,
        name: row.get(3)?,
        environment: row.get(4)?,
        window_start: row.get(5)?,
        window_end: row.get(6)?,
        enabled: row.get::<_, i64>(7)? != 0,
        created_at: row.get(8)?,
    })
}

fn row_to_promotion(row: &rusqlite::Row<'_>) -> Result<CicdPromotionRecord, rusqlite::Error> {
    Ok(CicdPromotionRecord {
        id: parse_uuid_col(row.get(0)?)?,
        tenant_id: parse_uuid_col(row.get(1)?)?,
        target_id: parse_uuid_col(row.get(2)?)?,
        build_id: parse_uuid_col(row.get(3)?)?,
        preview_id: parse_opt_uuid_col(row.get(4)?)?,
        target_environment: row.get(5)?,
        requested_by: row.get(6)?,
        approved_by: row.get(7)?,
        status: row.get(8)?,
        window_id: parse_opt_uuid_col(row.get(9)?)?,
        scheduled_for: row.get(10)?,
        rejection_reason: row.get(11)?,
        created_at: row.get(12)?,
        updated_at: row.get(13)?,
    })
}

fn row_to_oidc_binding(row: &rusqlite::Row<'_>) -> Result<CicdOidcBindingRecord, rusqlite::Error> {
    Ok(CicdOidcBindingRecord {
        id: parse_uuid_col(row.get(0)?)?,
        tenant_id: parse_uuid_col(row.get(1)?)?,
        target_id: parse_opt_uuid_col(row.get(2)?)?,
        repo: row.get(3)?,
        branch: row.get(4)?,
        oidc_subject: row.get(5)?,
        issuer: row.get(6)?,
        enabled: row.get::<_, i64>(7)? != 0,
        created_at: row.get(8)?,
    })
}

fn row_to_oidc_artifact(row: &rusqlite::Row<'_>) -> Result<CicdArtifactRecord, rusqlite::Error> {
    Ok(CicdArtifactRecord {
        id: parse_uuid_col(row.get(0)?)?,
        tenant_id: parse_uuid_col(row.get(1)?)?,
        binding_id: parse_uuid_col(row.get(2)?)?,
        target_id: parse_opt_uuid_col(row.get(3)?)?,
        repo: row.get(4)?,
        branch: row.get(5)?,
        oidc_subject: row.get(6)?,
        artifact_name: row.get(7)?,
        digest: row.get(8)?,
        workflow_run_id: row.get(9)?,
        verified: row.get::<_, i64>(10)? != 0,
        created_at: row.get(11)?,
    })
}

#[cfg(test)]
mod webhook_build_tests {
    use super::*;
    use crate::{ControlStore, OwnershipMode};

    #[test]
    fn webhook_build_completion_is_atomic_and_idempotent() {
        let mut store = ControlStore::new_in_memory().unwrap();
        let tenant = Uuid::new_v4();
        let target = store
            .create_cicd_git_target(
                tenant,
                &NewCicdGitTargetSpec {
                    project_id: None,
                    name: "fixture".into(),
                    repo_url: "https://example.test/repo.git".into(),
                    branch: "main".into(),
                    provider: "github".into(),
                    build_system: "nixpacks".into(),
                    language: "static".into(),
                    domain: "example.test".into(),
                    webhook_secret: "test-secret".into(),
                    auto_deploy: true,
                },
                "2026-01-01T00:00:00Z",
            )
            .unwrap();
        let id = Uuid::new_v4();
        let intent = WebhookBuildIntent {
            target_id: target.id,
            node_id: Uuid::new_v4(),
            commit_sha: "a".repeat(40),
            branch: "main".into(),
            pr_number: Some(1),
            preview: true,
            manual: false,
        };
        store
            .create_resource(
                tenant,
                id,
                OwnershipMode::PlatformManaged,
                serde_json::json!({"kind":"webhook_intent","intent":intent}),
            )
            .unwrap();
        // This is a persistence contract test, not a live build.
        let outcome = SimulatedBuildOutcome {
            status: "succeeded".into(),
            exit_code: 0,
            image_digest: Some(format!("sha256:{}", "a".repeat(64))),
            build_logs: "test".into(),
            diagnostics: None,
            duration_ms: 0,
        };
        let first = store
            .complete_webhook_build(tenant, id, &intent, &outcome, "now", "later")
            .unwrap();
        let second = store
            .complete_webhook_build(tenant, id, &intent, &outcome, "now", "later")
            .unwrap();
        assert_eq!(first, second);
        assert_eq!(
            store
                .list_cicd_builds(tenant, Some(target.id))
                .unwrap()
                .len(),
            1
        );
        let previews = store.list_cicd_previews(tenant).unwrap();
        assert_eq!(previews.len(), 1);
        assert_eq!(previews[0].id, id);
        assert_eq!(
            store.cleanup_expired_cicd_previews(tenant, "zzz").unwrap(),
            0
        );
    }
}
