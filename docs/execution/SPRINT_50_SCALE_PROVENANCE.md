# Sprint 50 scale evidence and provenance

The bounded scale gate measures the actual SQLite ControlStore in a single process.
It creates independent databases for 10, 100 and 500 tenants, with 20 resources
per tenant. It reopens each database and checks persisted tenant-scoped results,
then measures three warm list rounds per tenant. The report records insertion
throughput, warm list p50/p95/max latency in microseconds, sample counts and main
database file size before close. IDs and payloads are deterministic synthetic
fixtures. Each run uses fresh temporary databases and removes them on exit.

## Reproduce

Use a clean checkout of the exact commit, Rust and Python 3, with at least
10 GiB free on the output/build filesystem. Choose an output path outside the
checkout that does not exist. Set CARGO_TARGET_DIR to a task-owned directory
if build cleanup is needed.

    python3 scripts/qualification-v2/scale-provenance.py run --output /tmp/fp-scale-evidence
    python3 scripts/qualification-v2/scale-provenance.py verify --directory /tmp/fp-scale-evidence --expected-commit "$(git rev-parse HEAD)"

The hosted workflow limits compilation to two jobs, uses one runner, times out
the benchmark after 16 minutes and retains the evidence for seven days. It does
not install software or invoke privileged commands. Measurements vary with
runner hardware and load. The benchmark uses release compilation, SQLite WAL
and normal synchronous mode as configured by ControlStore. The measured list
is a direct store call with warm caches. HTTP, authentication, concurrent
writers, multi-node operation, production capacity and long-duration soak
remain unqualified. No performance threshold or release approval is implied.

## Verify the artifact

The artifact contains scale.json, provenance.json and SHA256SUMS. The manifest
records the exact source commit and tree, source-file and report hashes,
command, tool versions, platform, timestamps and GitHub run identifiers when
available. Download the artifact from the expected GitHub Actions run and
check its head SHA and successful job in GitHub. Check out that SHA and run the
verify command above against the downloaded directory with the expected SHA.
The verifier checks the source hashes, report content and checksums. GitHub
artifact retention and access controls apply.

These hashes detect accidental changes against the manifest. The manifest is
unsigned and can be replaced along with the files. It supplies no independent
authenticity or SLSA attestation. Release signing, external security review,
production load qualification, failover and disaster recovery remain separate
gates.
