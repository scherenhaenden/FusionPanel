# FusionPanel Sprints 91–100 Plan — React to SvelteKit Migration

Target: Migrate the FusionPanel web UI from React 18 + React Router (`frontend/`) to **SvelteKit (`@sveltejs/adapter-static`) + Svelte 5 + TypeScript + Tailwind CSS + Vitest** while keeping 100% API/CLI/packaging compatibility (`frontend/dist/index.html` served by `fusionpanel-api`) and zero CI regressions on every sprint PR.

## Architecture Decisions
- **Adapter**: `@sveltejs/adapter-static` configured with `pages: 'dist'`, `assets: 'dist'`, `fallback: 'index.html'`, `ssr = false`, `prerender = false` so `fusionpanel-api` (`FUSIONPANEL_FRONTEND_DIR`) and `packaging/build-package.sh` continue serving a zero-Node static SPA.
- **Parallel-Safe Staging (`Sprints 91–99`) -> Atomic Cutover (`Sprint 100`)**:
  - Sprints 91–99 build and test the complete SvelteKit application in `frontend-svelte/` without breaking the active `frontend/` React CI and Playwright matrix.
  - Sprint 100 atomically replaces `frontend/` with `frontend-svelte/`, validates `npm ci && npm run build && npm test`, and verifies `packaging/build-package.sh` & CI qualification.

## Sprint Breakdown
- **Sprint 91**: SvelteKit Foundation (`frontend-svelte/`), `adapter-static` -> `dist/`, Tailwind CSS, `src/lib/{api,auth,types,localization,branding}`, `DashboardLayout.svelte`, `LanguageSelect.svelte`, `BuildLogStream.svelte`, `SiteTerminal.svelte`, `PluginExtensions.svelte`, `+layout.ts` auth guard, and core Vitest suite.
- **Sprint 92**: `/login`, `/` (Dashboard), `/status/[slug]` (StatusPage) + Vitest tests.
- **Sprint 93**: `/websites`, `/wordpress`, `KubernetesSitePanel.svelte` + Vitest tests.
- **Sprint 94**: `/databases`, `/dns`, `/mail` + Vitest tests.
- **Sprint 95**: `/containers`, `/deployments`, `/migrations` + Vitest tests.
- **Sprint 96**: `/backups`, `/files`, `/cron` + Vitest tests.
- **Sprint 97**: `/security`, `/administration`, `/observability` + Vitest tests.
- **Sprint 98**: `/nodes`, `/jobs` + `Sprint27Panels`–`Sprint33Panels` in Svelte + Vitest tests.
- **Sprint 99**: `Sprint34Panels`–`Sprint40Panels` in Svelte + full panel/route parity + Vitest tests.
- **Sprint 100**: Atomic cutover (`frontend-svelte/` -> `frontend/`), retire React/Jest, verify `frontend/dist/index.html`, `npm test` (Vitest), and full `CI Qualification`.
