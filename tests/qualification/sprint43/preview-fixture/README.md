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
