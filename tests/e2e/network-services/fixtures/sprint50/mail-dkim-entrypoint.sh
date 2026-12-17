#!/bin/sh
set -eu
root=/var/lib/fusionpanel/mail/dkim
mkdir -p "$root/keys"
install -o opendkim -g opendkim -m 0600 /run/fp-dkim-private.pem "$root/keys/default.private"
printf '%s\n' "default._domainkey.mail-e2e.local mail-e2e.local:default:$root/keys/default.private" > "$root/KeyTable"
printf '%s\n' '*@mail-e2e.local default._domainkey.mail-e2e.local' > "$root/SigningTable"
chmod 0644 "$root/KeyTable" "$root/SigningTable"
exec /usr/local/bin/mail-entrypoint.sh
