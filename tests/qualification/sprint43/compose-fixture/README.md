# Compose lifecycle acceptance

The hosted-only fixture runs the real `ComposeConfig` driver in a container
without a Docker socket, host mounts or added capabilities. A loopback-equivalent
internal-bridge broker accepts only the driver's exact fixed Compose commands
for one random project and a protected fixture file. It executes real Docker
Compose on the hosted runner, checks ownership labels and removes only the
named resources. The service runs without networking, with a read-only root
filesystem, dropped capabilities and CPU, memory and PID limits.

The harness exercises start, duplicate-start rejection, sleep, repeated-sleep
rejection, wake and a second sleep/wake. Cleanup is checked using the project's
labels. This qualifies the Compose driver against the hosted runner's Docker
engine. It does not qualify GPU access, image builds, CloudPanel migration,
production hosts or an HTTP wake proxy.
