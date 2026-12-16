# Sprint 43 preview and wake acceptance

The hosted-only workflow exercises a signed webhook against the actual API and
checks the resulting build and preview records, rejection of an invalid
signature, and preview cleanup. The API currently uses
`simulate_build_execution` for webhook builds. These records do not establish
that Git was cloned, an image was built, or a preview was deployed.

The isolated Compose fixture runs the actual agent driver and HTTP wake proxy.
It checks authorization, invalid trace context, traceparent delivery to a
loopback HTTP upstream, credential stripping, idle sleep, and a second wake.
The broker permits only fixed Compose operations on its unique labeled project.
The app and upstream run with dropped capabilities, no Docker socket, and
resource limits. A separate loopback OTLP fixture checks exported metrics and
the linked span. The workflow requires a disposable GitHub-hosted runner.

A real Git build-to-preview pipeline, external DNS, GPU access and CloudPanel
migration remain unverified. The fixture does not establish production ingress
or a general-purpose proxy deployment.

## Webhook runtime integration

The webhook now requires an explicit node binding. An administrator assigns an
unowned node to an existing tenant with `POST /v1/nodes/{node_id}/tenant`
and `{"tenant_id":"..."}`. A tenant principal with site deployment permission
binds an eligible owned node using
`POST /v1/cicd/targets/{target_id}/webhook-binding` and `{"node_id":"..."}`.
The Git target must have automatic deployment enabled. Valid signed deliveries
with a full commit hash enqueue a targeted job. Repeated deliveries reuse the
same job. Query `GET /v1/cicd/targets/{target_id}/executions/{job_id}` for
progress. Preview records appear after a verified successful node result.

The node's root-owned `FUSIONPANEL_BUILD_INVENTORY` must contain the matching
tenant and target, `git_url`, `flavor`, `scratch`, and `build_user`.
For previews it also needs `compose_file` and `preview_service`. The Compose
file and all ancestors must be root-owned and protected from group/other
writes, and readable by the build account. Install the trusted
`/usr/local/bin/fusionpanel-build` helper and provide the dedicated account
with a working rootless Docker socket, Git and the configured builder. The
Compose template must configure routing and resources for each project.
The generated override selects the built image and the running container image
ID is checked. Deleting a runtime preview queues removal on the same node;
its record is marked cleaned only after confirmation. Image garbage collection,
external DNS and ingress verification remain operator responsibilities.

The hosted workflow proves real API signing, targeting, deduplication and
failure persistence. The transactional test covers persistence only. Neither
provisions a rootless builder or proves a live Git-to-image-to-preview run.

The build helper verifies the private user socket and the daemon's
`name=rootless` security option before invoking the builder or removing a
preview. The hosted rootless-guard workflow records prerequisite availability
without installing software or changing host namespaces. Its parser test
qualifies the guard only. A successful release requires a separately
provisioned rootless builder and remains blocked until that environment is
available for a real Git-to-image-to-Compose run.
