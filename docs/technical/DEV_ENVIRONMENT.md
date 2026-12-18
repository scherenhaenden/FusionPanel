# Local Development Environment Guide

This guide covers setting up a local FusionPanel development environment for the Rust workspace, the standalone agent crate, the SvelteKit frontend, and Playwright browser end-to-end tests.

---

## 1. System Prerequisites

On Debian / Ubuntu Linux:

```bash
sudo apt-get update
sudo apt-get install -y --no-install-recommends \
  ca-certificates curl git build-essential pkg-config libssl-dev python3 dpkg-dev
```

- **`pkg-config`** and **`libssl-dev`** are required by native TLS / crypto dependencies during `cargo build` and `cargo test`.
- **`dpkg-dev`** is optional and only needed if you build `.deb` packages locally with `packaging/build-package.sh`.

---

## 2. Rust Toolchain

Install `rustup` and the stable toolchain:

```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
rustup toolchain install stable
rustup default stable
```

The repository uses Rust `edition = "2021"` across two Cargo lockfiles:

1. **Root workspace** (`Cargo.toml` / `Cargo.lock`): includes `fusionpanel-api`, `fusionpanel-cli`, `fusionpanel-control-store`, `fusionpanel-domain`, `fusionpanel-jobs`, `fusionpanel-agent-protocol`, `fusionpanel-plugin-runtime`, `fusionpanel-billing-postgres`, and `identity`.
2. **Standalone agent crate** (`crates/agent/Cargo.toml` / `crates/agent/Cargo.lock`): builds `fusionpanel-agent` and `fusionpanel-nginx-helper`.

### Common Rust Commands

```bash
# Build API and CLI (locked)
cargo build --locked --manifest-path Cargo.toml -p fusionpanel-api -p fusionpanel-cli

# Build agent and nginx helper (locked)
CARGO_TARGET_DIR="$PWD/target" cargo build --locked --manifest-path crates/agent/Cargo.toml \
  --bin fusionpanel-agent --bin fusionpanel-nginx-helper

# Run workspace unit/integration tests
cargo test --locked --workspace

# Run agent tests
cargo test --locked --manifest-path crates/agent/Cargo.toml
```

> **Note:** All workspace crates enforce `#![forbid(unsafe_code)]` (verified in CI via `./scripts/ci/audit_unsafe.sh`).

---

## 3. Node.js (20 / 24) & SvelteKit Frontend

CI workflows target **Node.js 20** (release packaging) and **Node.js 22 / 24** (E2E and qualification suites). Install Node.js 20 LTS or 24 LTS (for example via `nvm` or NodeSource) along with `npm`.

The web UI lives in `frontend/` and is built with **Svelte 5**, **SvelteKit 2** (`@sveltejs/adapter-static`), **Vite 6**, **Tailwind CSS 3**, and **Vitest 3**.

### Frontend Commands

```bash
cd frontend
npm ci

# Type-check and Svelte diagnostics (svelte-kit sync && svelte-check)
npm run check

# Production static build (outputs to frontend/dist or --outDir)
npm run build

# Run Vitest unit/component tests
npm run test

# Start local Vite dev server
npm run dev
```

To serve the built frontend directly from `fusionpanel-api`, set `FUSIONPANEL_FRONTEND_DIR="$PWD/frontend/dist"` before starting the API binary.

---

## 4. Playwright Chromium & Browser E2E Tests

Browser acceptance tests live in `tests/e2e/browser/` (`@playwright/test`).

```bash
cd tests/e2e/browser
npm ci
npx playwright install --with-deps chromium
```

### Useful Browser Test Commands

```bash
# Verify test compilation without launching a browser
npm run compile

# Run the Sprint 2 fixture unit check
npm run test:unit:sprint2-fixture

# Run the Nodes/Jobs browser spec (requires running API + agent + built frontend)
npm run test:sprint2
```

For full containerized Sprint 2 E2E qualification (Linux `x86_64` with rootful Docker & Compose v2, host networking on loopback port `18080` by default):

```bash
bash tests/e2e/browser/fixtures/sprint2/preflight.test.sh
bash tests/e2e/browser/fixtures/sprint2/run.sh
```

---

## 5. Running the Control Plane Locally

1. Bootstrap an initial operator into a local SQLite database:
   ```bash
   cargo run --locked -p fusionpanel-cli -- bootstrap operator \
     --database-url ./fusionpanel.db \
     --username admin
   ```
2. Start `fusionpanel-api` pointing at the database and built frontend:
   ```bash
   export FUSIONPANEL_LISTEN=127.0.0.1:8080
   export FUSIONPANEL_DATABASE_URL=./fusionpanel.db
   export FUSIONPANEL_FRONTEND_DIR="$PWD/frontend/dist"
   export FUSIONPANEL_ADMIN_TOKEN="dev-admin-token"
   cargo run --locked -p fusionpanel-api
   ```
3. Verify health with `fusionpanel-cli`:
   ```bash
   cargo run --locked -p fusionpanel-cli -- --server http://127.0.0.1:8080 health
   ```
