# Sprint 45 browser matrix

The release plan calls for Playwright and Docker coverage across Sprints 21–40.
This slice runs one Chromium worker against the actual API, SQLite store, frontend
and an unprivileged HTTP agent on a disposable GitHub-hosted runner. Cargo uses
at most two build jobs. It does not install a package, start system services or
run Docker. The synthetic node executes only the system-information operation and verifies a supporting runtime journey.
The build target is bound to a separate node without a worker, so its job stays
queued. The quota policy is saved without a host application request.

Run the fixture only through the hosted workflow. It refuses local and root
execution. The workflow records the exact PR head and cleans its private scratch,
processes and build output. No browser request is intercepted.

## Coverage inventory

The entries describe this fixture's intended checks. A successful hosted run
is required before treating a slice as verified. The remaining release gate
requires the actual dependencies and workflows for every applicable variant.

| Sprint | Area | Browser coverage in this fixture | Remaining qualification |
|---|---|---|---|
| 21 | App catalog and Node.js/Python hosting | Real catalog response and runtime choices in UI | Deploy behind Nginx/TLS, health, updates and removal |
| 22 | TLS, caching and edge controls | NOT RUN | Certificates, redirects, caches and CDN hooks |
| 23 | Passkeys, SSO and API governance | NOT RUN | Identity provider and scoped-key journeys |
| 24 | WAF, SSH hardening and scanning | NOT RUN | Real security services and scanner gates |
| 25 | Observability and diagnostics | NOT RUN | Alert delivery, recovery and status page |
| 26 | Backup destinations | NOT RUN | Real encrypted backup and provider restore |
| 27 | Database explorer, DNSSEC and mail | NOT RUN | Real databases, authoritative DNS and mail |
| 28 | Resellers, branding, SSH and IaC | NOT RUN | Tenant isolation, SSH, services and export |
| 29 | Migration and HA | NOT RUN | Real migration, rollback and failover |
| 30 | Legacy PHP | NOT RUN | PHP runtime and protected database tooling |
| 31 | Git CI/CD | Bound host build queued in UI | Git webhook, worker execution, previews and approvals |
| 32 | Resource limits and isolation | Quota policy saved and read after reload | Host enforcement, bandwidth, isolation and edge |
| 33 | Workload mobility and placement | NOT RUN | Live move, placement and compensation |
| 34 | Compose, GPU and sleep/wake | NOT RUN | Real engine, device and wake behavior |
| 35 | WordPress fleet | NOT RUN | Real installation, upgrade and recovery |
| 36 | Audit, provenance and CSP | NOT RUN | Tamper detection, signatures and enforcement |
| 37 | CloudPanel migration | NOT RUN | Discovery, cutover and rollback |
| 38 | OpenTelemetry and network metrics | NOT RUN | Real collectors, scraping and streaming |
| 39 | OpenAPI, SDK and Terraform | NOT RUN | Generated clients and provider workflows |
| 40 | Enterprise GA | NOT RUN | Scale, DR and security qualification |

No numbered Playwright specs for Sprints 21–40 were present at the inspected
baseline. Earlier browser fixtures cover different journeys and may require
Docker, privileged services or external providers. React tests with mocked APIs
do not qualify real browser or host behavior. The full matrix remains open.
