# Opt-in attested production release

Create a deployment project and link the Git target's `project_id` to it.
A signed webhook records a build reference. An authenticated user requests
an unscheduled production promotion. A different authenticated user calls
`POST /v1/cicd/promotions/{id}/release` with `image_digest` and `attestation`.
The API verifies the binding and queues a targeted deployment job. It reports
`deployed` only after the agent reports completion. A retry of the same
approval returns the same job. Failed and uncertain jobs have distinct states.

An operator must provision `FUSIONPANEL_RELEASE_ATTESTATION_KEY` as 64 hex
characters representing 32 random bytes. The trusted external builder holds
the same key and signs the UTF-8 compact JSON array, in this order:

```text
["fusionpanel.release.v1", tenant_uuid, target_uuid, build_uuid,
 project_uuid, full_commit_sha, pinned_image_reference]
```

All elements are JSON strings. Use canonical lowercase UUIDs and the exact
image reference. The attestation is `sha256=` followed by lowercase hex
HMAC-SHA256 of those bytes using the decoded key. Protect and rotate the key
outside the application. This shared-key mechanism trusts any key holder to
attest artifacts. The builder must independently verify repository, commit,
image provenance and the OCI digest before signing.

The existing webhook build record is simulated. Its generated digest is never
used for this path. The attestation is supplied by an external trusted builder,
and the agent must actually pull or find the pinned image and pass health
checks. Automatic Git checkout/build, registry publication and scheduled release
are outside this opt-in path. Legacy promotion and approval endpoints retain
their existing record-only behavior and do not qualify a real deployment.

The hosted test creates local Git revisions and real OCI images with rootless
Podman, signs the fixture attestation, exercises HTTP authorization and a real
agent, observes two responses through a loopback proxy and rolls back. The
test-only Docker adapter resolves verified OCI manifests to local Podman image
IDs. It does not qualify production Docker, Nginx reload, external builders,
registry distribution, scheduled releases or persistent-volume policy.
