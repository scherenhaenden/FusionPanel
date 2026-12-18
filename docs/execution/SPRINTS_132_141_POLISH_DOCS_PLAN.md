# FusionPanel Sprints 132–141 Plan — UI/UX Polish, Black Theme, Axe Accessibility & 100% Documentation

## Scope
Resolves all manual Debian 13 lab findings (`MANUAL_TEST_NOTES.md`), adds automated `@axe-core/playwright` WCAG AA contrast checks for both light and black themes, and brings documentation maturity from 62.5% to 100% across all 8 layers (32 document types).

## Sprint Breakdown
- **Sprint 132**: Black background default (`#000000` / `#09090b`), customizable accent color selector with WCAG AA contrast preservation & `localStorage` persistence, and modern form/input/button/modal CSS tokens in `frontend/src/app.css` & `DashboardLayout.svelte`.
- **Sprint 133**: Fix `Create New Database` modal fixed `bg-white` contrast bug and audit/update all modals/dialogs (`Websites`, `Containers`, `Backups`, `Mail`, `Cron`, etc.) for both light and black themes.
- **Sprint 134**: Redesign `Security UI` (`/security` + `TenantIsolationPanel` + `SecurityCompliancePanel`) with modern spacing, typography, hierarchy, and focus/validation states.
- **Sprint 135**: Improve `/login` onboarding and operator bootstrap guidance (explaining API admin token vs. web operator username/password via `fusionpanel-cli bootstrap operator`).
- **Sprint 136**: Add `@axe-core/playwright` automated WCAG AA contrast tests covering modals, forms, focus, error, and disabled states in both light and black themes, plus `docs/quality/ACCESSIBILITY_AND_CONTRAST_GUIDE.md`.
- **Sprint 137**: End-user documentation (`docs/user/`): Visual User Manual, Quickstart, Guided Tutorials, Troubleshooting.
- **Sprint 138**: Technical & Ops documentation: Complete 32-command CLI Reference, Dev Environment Guide, Detailed Installation Guide, Monitoring & Alerting Guide.
- **Sprint 139**: Security & Architecture documentation: `SECURITY.md`, Threat Model, Auth/Secrets/Validation consolidation, updated Mermaid Architecture/Topology diagrams & ADRs.
- **Sprint 140**: Enterprise & Release documentation: Business Case / TCO / ROI, Support & EOL Policy.
- **Sprint 141**: Final CI qualification (`svelte-check`, `vite build`, `vitest`, `axe` Playwright matrix, docs link integrity) and package build.
