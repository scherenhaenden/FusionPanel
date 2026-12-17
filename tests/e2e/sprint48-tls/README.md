# Real cert-manager acceptance

The hosted workflow starts the existing unprivileged Kubernetes API and etcd
fixture, installs the v1.17.0 cert-manager CRDs in that isolated API, and runs
the official controller executable as an ordinary loopback-only process.
The executable is extracted from the upstream image with crane, without a
container runtime. The resolved image digest and CRD checksum are logged.

A self-signed ClusterIssuer supplies the test certificate. FusionPanel deploys
an Ingress with TLS twice. The fixture checks the resulting Certificate,
TLS Secret, hostname and issuer. The API waits for ingress-shim to create the
Certificate and for its current generation to become Ready.

The metrics endpoint is checked for an explicit unavailable response when
the real metrics API is absent. Pod CPU and memory values remain unverified.
Kubernetes resource metrics require a metrics-server and kubelet, neither of
which is present. No fake metrics or pods are installed. Public ACME,
ingress traffic, certificate renewal and garbage collection are outside this
fixture. The temporary API, controller and their files are removed on exit.
