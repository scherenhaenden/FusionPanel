# Sprint 131: `fusionpanel-cli` Wave 2 Wiring & 100% Qualification

**Date:** 2026-12-18
**Branch:** `sprint-131`
**Crate:** `fusionpanel-cli` (`crates/cli`)
**Safety Policy:** `#![forbid(unsafe_code)]`

## Summary of Sprints 122–131

Across Sprints 122–131, `fusionpanel-cli` was expanded into a modular, 32-subcommand CLI covering the full FusionPanel control-plane API surface while preserving 100% backward compatibility with all legacy operator commands.

| Sprint | Module / Deliverable | Top-Level Subcommands / Scope |
| :--- | :--- | :--- |
| **122** | `http.rs`, `main.rs` | Shared HTTP client (`HttpMethod`, `ApiCall`, `validate_api_path`, `parse_body_arg`, `execute_api_call`) and generic `api` command |
| **123** | `cmd_fleet.rs` | `nodes`, `jobs`, `files`, `cron` |
| **124** | `cmd_data.rs` | `databases`, `dns`, `mail` |
| **125** | `cmd_apps.rs` | `containers`, `deployments`, `wordpress` |
| **126** | `cmd_ops.rs` | `security`, `observability`, `admin` |
| **127** | `cmd_edge.rs` | `edge-cloud`, `managed-paas` |
| **128** | `cmd_ai.rs` | `ai`, `finops` |
| **129** | `cmd_mesh.rs` | `mesh`, `fleet-security` |
| **130** | `cmd_gov.rs` | `governance`, `release-gates` |
| **131** | `main.rs` & Qualification | Wired all 4 Wave 2 modules (`cmd_edge`, `cmd_ai`, `cmd_mesh`, `cmd_gov`) into `Commands` and `run_cli`, added `test_cli_help_contains_all_top_level_subcommands`, and qualified 100% of `fusionpanel-cli` |

## All 32 Top-Level CLI Subcommands

1. `health`
2. `capabilities`
3. `bootstrap`
4. `sites`
5. `backups`
6. `ha`
7. `migrations`
8. `audit-verify`
9. `ga-drill`
10. `iac`
11. `api`
12. `nodes`
13. `jobs`
14. `files`
15. `cron`
16. `databases`
17. `dns`
18. `mail`
19. `containers`
20. `deployments`
21. `wordpress`
22. `security`
23. `observability`
24. `admin`
25. `edge-cloud`
26. `managed-paas`
27. `ai`
28. `finops`
29. `mesh`
30. `fleet-security`
31. `governance`
32. `release-gates`

## Verification & Qualification Results

All checks were executed in `/tmp/fp-cli-wt/sprint-131` with `CARGO_BUILD_JOBS=2`:

### 1. Formatting (`cargo fmt -p fusionpanel-cli -- --check`)

- Exit code: `0` (clean, no formatting diffs)

### 2. Test Suite (`CARGO_BUILD_JOBS=2 cargo test -p fusionpanel-cli`)

- `src/main.rs` unit tests: **57 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out** (5.06s)
  - Includes `tests::test_cli_help_contains_all_top_level_subcommands` verifying `Cli::command()` and `--help` output contain all 32 top-level subcommands.
- `src/bin/fusionpanel-control-replica.rs` unit tests: **0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out** (0.00s)
- `tests/unit_bootstrap.rs`: **1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out** (0.83s)
- **Total:** **58 passed; 0 failed; 0 ignored**

### 3. Linting (`CARGO_BUILD_JOBS=2 cargo clippy -p fusionpanel-cli --all-targets -- -D warnings`)

- Exit code: `0` (0 warnings, 0 errors)
