# FusionPanel Release, Support & End-of-Life (EOL) Policy

## 1. Purpose & Scope

This policy defines the release cadence, Long-Term Support (LTS) vs. development prerelease channels, security patch Service Level Agreements (SLAs), and End-of-Life (EOL) timelines for FusionPanel (`fusionpanel-api`, `crates/agent`, `fusionpanel-cli`, and the SvelteKit frontend).

---

## 2. Release Identity & Versioning Model

Per [VERSIONING.md](../engineering/VERSIONING.md), immutable build and Git tag identities use the `Europe/Berlin` timestamp and commit prefix format:

```text
yyyy.MM.dd.HH.mm.sss.g<12-character-commit-prefix>
```

Product capability milestones are grouped into **Major Release Lines** (`v1.0` through `v4.0`), each backed by verified release manifests, SLSA/cosign provenance, and Debian/APT repository channels.

---

## 3. Release Cadence (`v1.0` → `v4.0`)

| Release Line | Milestone Focus | Release Channel | Support Classification | Planned / Active Window |
| --- | --- | --- | --- | --- |
| **`v1.0`** | Enterprise GA (Sprints 1–40: Core control plane, RBAC/Passkeys/OIDC, Web/PHP/WordPress/Containers, Restic backups, CloudPanel/HestiaCP/cPanel/Plesk migrations, OTel/Prometheus, OpenAPI 3.1/SDKs/Terraform) | `stable` / `lts-1` | **LTS** (24 months Active + 12 months Security-Only) | GA Dec 2026 |
| **`v2.0`** | Distributed Control Plane & Ecosystem (Sprints 41–50: Real OS driver parity, WebSocket/SSE streaming UX, signed `.deb`/APT repos, PostgreSQL control plane, mTLS WAN mesh, billing/metering, optional K3s target, plugin runtime) | `stable` / `lts-2` | **LTS** (24 months Active + 12 months Security-Only) | H1 2027 |
| **`v3.0`** | Global Cloud Platform (Sprints 51–70: Anycast Geo-DNS, Zero-Trust SPIFFE/HSM mesh, S3 tenant object storage, SOC 2/ISO 27001/GDPR/HIPAA compliance packs, HA PG/Valkey/NATS, WASM edge, FinOps/AIOps, 10k-node cellular sharding) | `stable` / `lts-3` | **LTS** (24 months Active + 12 months Security-Only) | H2 2027 |
| **`v4.0`** | Autonomous Edge & Multi-Region Fabric (Post-v3.0: Autonomous self-healing fleets, policy-driven sovereign cloud federation, next-gen edge compute & AI workload orchestration) | `edge` / `dev` → `stable` | **Next Major LTS** (24 months Active + 12 months Security-Only upon GA) | 2028+ |

Minor feature releases (`v1.x`, `v2.x`, `v3.x`, `v4.x`) ship on a **6-to-8 week cadence** within their active major line and inherit the parent major line's support window once promoted to `stable`.

---

## 4. LTS vs. Development Prereleases

### Long-Term Support (LTS) Releases
- **Target Audience:** Production hosting fleets, MSPs, resellers, and regulated enterprise environments.
- **Qualification Gate:** Must pass full Rust workspace tests, frontend unit/a11y suites, E2E qualification runners, soak/DR/chaos gates, and clean-host Debian packaging verification.
- **Guarantees:**
  - **Active Support (24 months):** Bug fixes, security patches, OS distribution point-release compatibility (Debian/Ubuntu LTS), and non-breaking performance/stability updates.
  - **Security-Only Maintenance (12 months):** Critical and High CVE backports only; no new features or non-security behavioral changes.
  - **Upgrade Path:** Supported zero-downtime in-place upgrades (`v1.0` → `v2.0` → `v3.0` → `v4.0`) with preflight checks and atomic binary/state rollback.

### Development Prereleases (`dev` / `rc` / `nightly`)
- **Target Audience:** Contributors, staging labs, and early-adopter integration testing.
- **Characteristics:**
  - Tagged with `release_kind: "prerelease"` in the release manifest.
  - May include schema migrations or API additions that are not yet frozen for LTS backward compatibility.
  - **No formal SLA or backport guarantee:** Issues are fixed forward on `master`.
  - **Not recommended for production** unless explicitly pinned for a bounded release-candidate qualification gate.

---

## 5. Security Patch SLAs

Security advisories are triaged using **CVSS v3.1** severity and exploitability in a multi-tenant hosting context:

| Severity | CVSS v3.1 Range | Triage & Acknowledgment | Patch Release SLA (Active LTS) | Patch Release SLA (Security-Only LTS) |
| --- | --- | --- | --- | --- |
| **Critical** | `9.0 – 10.0` (e.g., auth bypass, remote root/tenant escape) | Within **4 hours** | **≤ 24 hours** | **≤ 48 hours** |
| **High** | `7.0 – 8.9` (e.g., privilege escalation, cross-tenant data exposure) | Within **24 hours** | **≤ 72 hours** | **≤ 7 days** |
| **Medium** | `4.0 – 6.9` (e.g., authenticated DoS, CSRF/XSS in scoped UI) | Within **3 business days** | **≤ 14 days** (next patch cycle) | Evaluated case-by-case |
| **Low** | `0.1 – 3.9` (e.g., minor info disclosure, hardening improvements) | Within **5 business days** | Next scheduled minor/patch release | Not backported |

All security patches ship with signed checksums, updated SBOM/CVE scan reports, and `cosign`/SLSA provenance attestations.

---

## 6. End-of-Life (EOL) Timelines & Deprecation Rules

### Support Lifecycle Phases
1. **Active Support (Months 0–24 from Major GA):** Full bug fixes, security patches, and compatible minor updates.
2. **Security-Only Maintenance (Months 24–36 from Major GA):** Critical/High security fixes only. Operators are advised to plan upgrades to the next LTS line.
3. **End-of-Life (Month 36+):** No further patches, security advisories, or package repository updates.

### Timeline Summary

| Major Line | GA Target | End of Active Support | End of Life (EOL) |
| --- | --- | --- | --- |
| **`v1.0` (LTS-1)** | Dec 2026 | Dec 2028 | Dec 2029 |
| **`v2.0` (LTS-2)** | H1 2027 | H1 2029 | H1 2030 |
| **`v3.0` (LTS-3)** | H2 2027 | H2 2029 | H2 2030 |
| **`v4.0` (LTS-4)** | 2028+ | GA + 24 months | GA + 36 months |

### Deprecation Notice Policy
- **API & CLI Deprecations:** Deprecated endpoints, flags, or configuration keys are marked in OpenAPI 3.1 schemas and release notes at least **one full minor cycle (or 6 months)** before removal in the next major release.
- **OS Distribution Support:** Each LTS line tracks current Debian Stable and Ubuntu LTS releases; upstream OS EOL terminates support for that OS target on the matching FusionPanel LTS line after a **90-day grace notice**.
