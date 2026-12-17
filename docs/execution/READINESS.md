# Current readiness milestone

## Interactive readiness snapshots — 17 December 2026

These snapshots preserve the evidence available at their recorded master revisions. The 63-package catalog uses the same five 20-point gates in both views.

| Snapshot | Master baseline | Catalog readiness | Installability | Roadmap integration |
| --- | --- | --- | --- | --- |
| [Sprint 50](READINESS_SPRINT_50_2026-12-17.html) | `41e9d229` | 84.60% (+17.78 pp) | 90% | Sprints 41–50: 10/10 |
| [Sprint 60](READINESS_SPRINT_60_2026-12-17.html) | `22ddcca1` | 84.92% (+0.32 pp) | 90% | Sprints 51–70: 10/20 |
| [Sprint 70](READINESS_SPRINT_70_2026-12-17.html) | `89b80f8e` | 85.32% (+0.40 pp) | 90% | Sprints 51–70: 20/20 |

Sprint 60 assesses the first ten expansion capabilities at 45% provisional readiness. Sprint 70 covers all twenty at 45%. The associated router and store tests passed, with live infrastructure and end-to-end gates still pending. The expanded scope is scored separately from the original catalog. Sprint 70 validates submitted scale and disaster-recovery evidence through the API. A measured 10,000-node and 100,000-site soak, multi-continent disaster recovery, external audit, and signed release publication remain unverified.

The snapshots are historical checkpoints, and their figures apply to the stated revisions.

## Earlier evidence and planning references

> **Active Sprint & Feature Status Board**: See [SPRINTS.md](SPRINTS.md) for current sprint progress, quality gates, and what works end-to-end today.

Latest [10 November 2026 snapshot](READINESS_SNAPSHOT_2026-11-10.md), source baseline `3e7862c5edbed38c50d04ff88beb43e5c7233a91`. This is the handoff reference for local development from 11 November.

The main API still exposes health and capabilities. Browser login and the tenant database journey require router integration. The current snapshot records missing source paths and reverted CI controls after PR #513. An earlier PR run produced an API and agent package, and GitHub had no published releases at capture.

The last complete scored catalog is the [6 November snapshot](READINESS_SNAPSHOT_2026-11-06.json). Its 8.02% feature score, 43.49% package score and 3 of 63 accepted packages apply to that earlier baseline.

[Full feature and Arbeitspaket tables](READINESS_CATALOG_2026-11-10.md) · [Machine-readable snapshot](READINESS_SNAPSHOT_2026-11-10.json)

[Product priorities](PRODUCT_DELIVERY_PLAN.md) · [Historical individual feature sheets](FEATURES_2026-11-07.md)
