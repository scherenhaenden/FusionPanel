# Protected webhook acceptance

This hosted-only fixture boots a disposable Ubuntu VM under QEMU. Package
installation, account provisioning and root-owned inventory creation happen
only inside the guest. The guest uses its own network for Ubuntu package
installation and loopback for all product traffic. The fixture generates
all credentials locally and uses a pinned Git commit with a scratch image.

The real API receives a signed webhook, the real agent invokes the protected
helper as a dedicated rootless Podman user, and the fixture checks the HTTP
preview, linked OTLP span and subsequent cleanup. Compose sleep/wake and
production network policy remain separate gates.
