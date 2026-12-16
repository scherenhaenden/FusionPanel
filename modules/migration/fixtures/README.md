# CloudPanel test data

`cloudpanel-synthetic.sql` creates a synthetic SQLite database for parser and
planning tests. It uses fictional domains, accounts and database names. It is
not an export from CloudPanel and does not qualify a real migration.

To qualify a sanitized real export, keep it outside the repository and run
both ignored tests with its absolute path:

```sh
FP_CLOUDPANEL_REAL_FIXTURE=/absolute/path/to/sanitized.sqlite cargo test --locked --manifest-path modules/migration/Cargo.toml --test e2e -- --ignored
FP_CLOUDPANEL_REAL_FIXTURE=/absolute/path/to/sanitized.sqlite cargo test --manifest-path tests/e2e/migration/Cargo.toml --test migration_e2e_test -- --ignored
```
