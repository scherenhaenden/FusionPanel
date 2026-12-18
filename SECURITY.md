# Security Policy

## Supported Versions

FusionPanel (`0.12.0-dev.1`, licensed under `AGPL-3.0-only`) is actively developed on the `master` branch. Security fixes are applied to the latest release series and `master`.

| Version / Series | Supported | Notes |
| --- | --- | --- |
| `0.12.x` (`master`) | Yes | Active development and security maintenance |
| `< 0.12.0` | No | Upgrade to the latest `0.12.x` build |

## Responsible Vulnerability Disclosure

We welcome coordinated vulnerability reports from security researchers, operators, and contributors.

### How to Report

- **Do not** open public GitHub issues, pull requests, or discussion threads for unpatched security vulnerabilities.
- Report vulnerabilities privately to the FusionPanel security maintainers via GitHub Security Advisories (Private Vulnerability Reporting) or the project's designated security contact.
- Include as much detail as possible to help us reproduce and assess the issue:
  - Affected component (`fusionpanel-api`, `fusionpanel-agent`, `fusionpanel-nginx-helper`, `fusionpanel-control-store`, `fusionpanel-jobs`, `frontend`, etc.)
  - Version or commit SHA
  - Step-by-step reproduction instructions or proof-of-concept
  - Impact assessment (e.g., privilege escalation, cross-tenant data access, secret exposure, RCE)

### Coordinated Disclosure & Safe Harbor

- We follow a **90-day coordinated disclosure** window from initial acknowledgment, or earlier if a fix is released and verified.
- We will not pursue legal action against researchers who conduct good-faith testing on their own instances, avoid accessing or modifying third-party tenant data, and report findings promptly without public exploitation.

## Response & Remediation SLA

| Severity (CVSS v3.1) | Initial Acknowledgment | Triage & Confirmation | Target Remediation |
| --- | --- | --- | --- |
| **Critical** (9.0–10.0) | Within 24 hours | Within 48 hours | Within 7 days |
| **High** (7.0–8.9) | Within 48 hours | Within 5 business days | Within 14 days |
| **Medium** (4.0–6.9) | Within 3 business days | Within 7 business days | Within 30 days |
| **Low** (0.1–3.9) | Within 5 business days | Within 10 business days | Next scheduled release |

## Cryptographic & Memory-Safety Guarantees

FusionPanel enforces the following baseline security properties in code:

1. **Memory Safety (`#![forbid(unsafe_code)]`)**: Workspace crates—including `fusionpanel-domain`, `fusionpanel-api`, `fusionpanel-agent`, `fusionpanel-agent-protocol`, `fusionpanel-jobs`, `fusionpanel-control-store`, `fusionpanel-plugin-runtime`, and `modules/secrets`—forbid `unsafe` Rust blocks at compile time.
2. **Envelope Encryption at Rest**: Sensitive credentials and key material in `modules/secrets` use **AES-256-GCM** (`aes-gcm`) with 256-bit Key Encryption Keys (KEKs) and Data Encryption Keys (DEKs), zeroizing key material in memory on drop via `zeroize::Zeroize`.
3. **One-Way Token & Secret Hashing**: Bearer API tokens (`fp_tok_`), object storage secret keys (`fps_`), PHP launch tokens, and telemetry scrape tokens are hashed with **SHA-256** (`sha2::Sha256`) before persistence; plaintext tokens are returned only once at creation.
4. **Node Heartbeat Authentication**: Node agent heartbeats (`fusionpanel-agent-protocol::node_auth`) use **HMAC-SHA256** (`fusionpanel-node-heartbeat-v1`) binding `node` UUID, `timestamp`, and `nonce`, and require TLS outside loopback.
5. **Constant-Time Verification**: Sensitive comparisons (such as MFA verification codes and HMAC signatures) use constant-time primitives (`subtle::ConstantTimeEq`, `hmac::Mac::verify_slice`) to prevent timing side channels.
6. **Artifact & Supply-Chain Integrity**: Container images, webhook runtimes, OCI admission, and CI/CD OIDC artifact registrations validate `sha256:<64-hex>` digests (`SLSA L4` provenance tracking and GitHub Actions OIDC trust bindings).
