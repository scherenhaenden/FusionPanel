#!/bin/sh
set -eu
apk add --no-cache openssh sqlite
mkdir -p /run/sshd /root/.ssh /home/clp/htdocs/app/data
chmod 700 /root/.ssh
passwd -d root >/dev/null
sqlite3 /home/clp/htdocs/app/data/db.sq3 "CREATE TABLE site(domain_name TEXT, site_user TEXT); INSERT INTO site VALUES ('example.test','fixture');"
ssh-keygen -A
cp /fixture/authorized_keys /root/.ssh/authorized_keys
chmod 600 /root/.ssh/authorized_keys
exec /usr/sbin/sshd -D -e -o PermitRootLogin=prohibit-password -o PasswordAuthentication=no -o KbdInteractiveAuthentication=no
