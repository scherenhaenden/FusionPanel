# Sprint 63 Qualification — AIOps Anomaly Scoring, Capacity Exhaustion Forecasting & Guardrailed Self-Healing

- **Scope**: Implements AIOps time-series z-score anomaly scoring (`aiops_anomalies`), disk/CPU exhaustion ETA forecasting (`capacity_forecasts`), and cooldown-guardrailed self-healing playbooks (`self_healing_executions`) in `crates/control-store/src/aiops.rs` and `crates/api/src/aiops.rs`.
- **Schema**: `user_version = 35` in `crates/control-store/src/lib.rs`.
- **API Endpoints**:
  - `GET / POST /v1/aiops/anomalies`
  - `POST /v1/aiops/forecasts`
  - `POST /v1/aiops/self-heal`
- **Guardrails & Isolation**:
  - Anomaly severity classification (`normal` < 3.0σ, `warning` ≥ 3.0σ, `critical` ≥ 5.0σ).
  - Capacity exhaustion imminence flag (`hours_to_exhaustion <= 24.0`).
  - Per-tenant, per-target, per-playbook cooldown enforcement blocking repeated remediation within `cooldown_seconds`.
