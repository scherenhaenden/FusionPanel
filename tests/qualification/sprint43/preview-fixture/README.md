# Sprint 43 preview and wake acceptance

The hosted-only workflow exercises a signed webhook against the actual API and
checks rejection of an invalid signature, binding to an eligible node,
targeted job creation, deduplication and failed-build persistence. The fixture
claims and fails the job through the API. It does not execute the node build
or create a running preview.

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

## Live build-to-preview acceptance prerequisites

The full journey remains BLOCKED on the standard hosted runner. The existing
[read-only rootless preflight](https://github.com/scherenhaenden/FusionPanel/actions/runs/49773943841)
recorded UID 1001, no `dockerd-rootless.sh` or `rootlesskit`, no
`/run/user/1001/docker.sock`, and a default daemon without `name=rootless`.
The availability of `newuidmap` and `newgidmap` alone does not establish a
rootless daemon. This is evidence from that runner run, not a guarantee about
future runner images.

The production dispatch resolves `FUSIONPANEL_BUILD_INVENTORY` from a
canonical root-owned file with mode 0600 and protected root-owned ancestors.
It also requires the protected `/usr/local/bin/fusionpanel-build` helper and
uses `runuser` to execute it as the configured dedicated build account.
The helper requires a private account-owned scratch directory and
`/run/user/<uid>/docker.sock` with a daemon reporting `name=rootless`.
The Compose template and its ancestors must also be protected and root-owned.
The helper invokes tools from a fixed system PATH. Extracting binaries into a
runner-owned temporary directory cannot satisfy these ownership and runtime
checks.

A full acceptance run needs an authorized disposable machine provisioned with
those accounts, protected files, rootless daemon, Compose and the selected
builder. It must use a pinned HTTPS Git revision and a real signed webhook,
wait for the actual agent job to succeed, inspect the running container's
image ID against the built image, exercise HTTP wake and idle sleep on that
container, verify OTLP metrics and linked traces, and confirm preview cleanup.
No privileged provisioning is performed by this fixture. The existing
separate Compose and OTLP checks do not establish that combined journey.
