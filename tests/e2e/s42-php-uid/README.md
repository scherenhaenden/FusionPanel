# PHP-FPM real UID isolation

The hosted workflow starts two ordinary, non-root PHP-FPM masters as UID/GID
1001 and 1002. Both containers share the same scratch mount. Each UID creates
its own 0700 site directory. PHP CLI verifies direct and symlink reads fail
with an OS permission error while unrestricted own-site and shared-file reads
succeed. FastCGI requests verify actual worker UIDs, own-site reads, cross-site
denial, the production-rendered open_basedir boundary, and its locked setting.

The production pool renderer supplies the pool settings. The fixture removes
user, group, listen.owner and listen.group because the container runtime
already supplies the identity and the unprivileged masters cannot switch
users or chown sockets. This is two separate masters. It does not qualify
identity switching by a single production master, host socket ownership,
Nginx integration, systemd, or a full host installation.

Only GitHub-hosted runners are accepted. Containers have no network, dropped
capabilities, no-new-privileges, read-only root filesystems and bounded memory,
CPU and PID limits. The workflow records the image ID and tool versions,
removes only its labeled containers and newly pulled image tag when unchanged,
and cleans site files as their owning UID. A pre-existing image is preserved.
