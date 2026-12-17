# Targeted container recovery

The hosted workflow starts the real API and HTTP agent with a disposable SQLite
database and a single Docker container. It checks the persisted job target,
foreign-node claim rejection, actual Docker restart timestamp, and rejection
of unbound recovery for both new and legacy checks. The fixture removes only a
container with its exact generated name and ownership labels.

Container creation without a node retains legacy scheduling. Once a container
has a node, lifecycle jobs are targeted to it. Recovery requires an eligible
node at check creation and at each outage transition. Shared nodes remain
available to tenants, while tenant-bound nodes must match the tenant. A revoked
or ineligible node cannot claim jobs. The fixture does not establish
multi-host Docker isolation, resource enforcement by the Docker driver, or
recovery from a host failure.
