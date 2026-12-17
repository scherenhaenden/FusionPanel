# Kubernetes targets

Set `FUSIONPANEL_K8S_INVENTORY` to an absolute canonical JSON file.
The file and all ancestors must be root-owned and not writable by group or
others. The file and kubeconfigs may be readable by a dedicated service group
but must have no permissions for other users. Grant the API account read access
through that group. Install a trusted `/usr/bin/kubectl`.

The inventory is an array of entries with `cluster_id`, `tenant_id`,
`name`, `kubeconfig`, `context`, `namespace`, `ingress_class`,
`cluster_issuer` (nullable) and `allowed_images` (full image references pinned
by SHA-256 digest). Provision a separate namespace and least-privilege
Kubernetes credentials per tenant. The kubeconfig must use HTTPS and embedded
credentials, with no executable authentication plugins or insecure TLS.
Use the named context as the kubeconfig's current context.

The API lists the provisioned targets at `GET /v1/kubernetes/clusters`.
For a website owned by the authenticated tenant, use
`PUT /v1/kubernetes/clusters/{cluster}/sites/{site}` with
`{"image":"registry.example/app@sha256:…","port":8080,"replicas":1,"tls":true}`.
`GET` on the same path returns managed status. `DELETE` requests deletion
with UID and resource-version preconditions. Append `/scale` for a POST
with `{"replicas":2}`, or `/logs` and `/metrics` for GET requests.
TLS requires an installed cert-manager and configured ClusterIssuer. Metrics
require metrics-server. Ingress uses the website's domain and the configured
IngressClass.

Mutations can leave partially applied resources if a later step fails.
Inspect status and reconcile the target before retrying. Certificate resources
and TLS secrets are managed by cert-manager and may require separate cleanup.
The logs endpoint returns a bounded recent tail. This integration requires
qualification on a disposable K3s/Kubernetes cluster before production use.
