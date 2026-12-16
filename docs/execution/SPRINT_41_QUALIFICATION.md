# Sprint 41 qualification evidence

The integration candidate before this documentation change is
`38ec6565bf023a0defe590fa5728d29729af765d`.

## Results

- `cargo test --locked --workspace` passed 234 tests.
- `cargo test --locked --manifest-path crates/agent/Cargo.toml` passed 75 tests.
- The disposable hosted Linux acceptance run [49751896591](https://github.com/scherenhaenden/FusionPanel/actions/runs/49751896591) passed against `bb66cfb`. Its Rust source, workspace manifests and lockfile match the integration candidate. The fixture exercised quota enforcement, traffic control, Nginx/ModSecurity, fail2ban, AppArmor, systemd isolation and invalid-configuration rollback.
- The privileged fixture has been removed from the active workflow. Subsequent [unit-only CI](https://github.com/scherenhaenden/FusionPanel/actions/runs/49752607797) passed.

## Quality remediation

`cargo fmt --all -- --check` reports existing formatting drift across the workspace. `cargo clippy --locked --workspace --all-targets -- -D warnings` stops on 16 warnings in the pre-existing control-store code. These files are unchanged from the base branch. The remediation in PR #833 passes both commands. The workspace and standalone agent regression suites also pass after the remediation. The hosted acceptance evidence above applies to the same host drivers before formatting. The release PR remains pending.
