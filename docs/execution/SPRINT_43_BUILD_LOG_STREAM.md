# Incremental build output

The node forwards build phase messages and the actual stdout and stderr of
Nixpacks, Buildpacks and the opt-in Podman builder to the authenticated
existing job log endpoint. The build helper frames messages on stderr and
keeps its final result on stdout. The agent accepts only valid bounded frames.

The stream is best effort. Each tool stream emits at most 128 events of up
to 2 KiB. Bounded channels discard output under backpressure. Control
characters are removed. A failed log append does not change the build result.
Build tools and project code may print sensitive material. Operators should
avoid embedding secrets in build output and restrict access to job logs.
The API redacts its known node and administrator tokens.

The existing helper and agent must be deployed together to enable framed
logging. The stream covers build-tool output and phase messages, not arbitrary
Git diagnostics, container application logs or a complete terminal transcript.
