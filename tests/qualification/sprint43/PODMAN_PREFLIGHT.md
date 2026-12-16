# Rootless Podman preflight

The hosted-only probe checks the installed Podman version and its reported
rootless status using private storage, runtime and configuration directories.
It builds a small local scratch image without pulling a base image, then starts,
stops and restarts a resource-limited, network-disabled container. It removes
only its named container, image and private scratch.

A passing probe establishes local engine and basic container lifecycle support
on that runner. It does not qualify FusionPanel's Docker Compose driver,
protected build inventory, dedicated account, signed webhook, Git checkout,
Nixpacks or Buildpacks, HTTP wake proxy or OTLP. It does not change the
existing Docker rootless guard. Missing prerequisites fail the probe explicitly.
