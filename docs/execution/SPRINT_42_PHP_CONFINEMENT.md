# Sprint 42 PHP pool confinement

Each managed PHP pool sets an administrative open_basedir to the site's
trusted inventory source directory. The agent requires a canonical directory
under /srv/fusionpanel/sites, owned by root or the configured site UID, without
group/other write permission. Its ancestors must be root-owned and protected.
Overlapping inventory site roots and duplicate PHP site identities are rejected.
The source directory is the confinement boundary. Check its contents before
applying a pool and ensure it contains only that site's data.

Existing applications that read shared system files or use PHP temporary or
session paths outside the site root may need site-local paths and appropriate
permissions configured before rollout. The pool setting cannot be widened by
ini_set. The hosted live test uses two real FPM pools and verifies own-file
access, cross-site denial, symlink denial and rejection of widening. It uses
the same unprivileged OS user for both pools so that the denial comes from PHP.

## Operating-system isolation remains blocked in this fixture

A non-root process without CAP_SETUID in the parent user namespace can map
only its own effective UID into a new user namespace without a privileged
mapping helper. Mapping two distinct host UIDs requires privilege or a
privileged helper. The hosted job records its UID map and effective capability
mask and does not invoke such helpers. See Linux user_namespaces(7), the
UID/GID mapping rules. FPM running without root ignores pool user/group
switching. PHP open_basedir is an interpreter restriction and does not
confine native extensions, subprocesses or arbitrary OS access. Full distinct
UID, socket permissions, nginx activation and systemd reload require a
separate disposable privileged machine gate. No production service is touched.
