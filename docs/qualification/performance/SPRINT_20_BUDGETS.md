# Sprint 20 Release Candidate Performance Budgets

Bounded latency and startup budgets for `fusionpanel-api` and `fusionpanel-cli` (`debug` build on loopback SQLite, measured by `tests/qualification/performance/measure_rc.sh`).

## Thresholds

| Operation | Sample Size | Budget (ms) |
| --- | --- | --- |
| `fusionpanel-cli bootstrap operator` | 1 | `<= 2000` |
| `GET /v1/health` (p95) | 20 | `<= 150` |
| `GET /v1/websites` (authenticated p95) | 20 | `<= 250` |
| `GET /v1/nodes` (authenticated p95) | 20 | `<= 250` |
| `GET /v1/migrations` (authenticated p95) | 20 | `<= 250` |

## Reproducing

```bash
./tests/qualification/performance/measure_rc.sh
```
