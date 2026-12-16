#!/usr/bin/env bash
set -euo pipefail
source "$(dirname "$0")/guard.sh"
[[ "$(id -u)" == 0 ]] || { echo "Root required on disposable runner"; exit 1; }
[[ "${SPRINT42_WP_CLI_SHA256:-}" =~ ^[0-9a-fA-F]{64}$ ]] || { echo "Trusted WP-CLI SHA-256 missing"; exit 1; }
SITE=11111111-1111-4111-8111-111111111111
ROOT="/srv/fusionpanel/sites/$SITE"
[[ ! -e /srv/fusionpanel && ! -e /etc/fusionpanel-s42 && ! -e /var/lib/fusionpanel-s42 &&
  ! -e /etc/bind/fusionpanel-s42 && ! -e /run/fusionpanel &&
  ! -e /usr/local/bin/wp && ! -e /etc/systemd/system/fusionpanel-pdns.service &&
  ! -e /etc/systemd/system/fusionpanel-redis-s42.service &&
  ! -e /etc/nginx/conf.d/fusionpanel-s42.conf && ! -e /etc/nginx/fusionpanel-s42.inc ]] || {
  echo "Fixture paths already exist; refusing to overwrite"; exit 1;
}
if getent passwd fpfixture >/dev/null; then echo "Fixture user exists; refusing"; exit 1; fi
if mysql -N -e "SELECT SCHEMA_NAME FROM INFORMATION_SCHEMA.SCHEMATA WHERE SCHEMA_NAME='fpfixture' UNION ALL SELECT User FROM mysql.user WHERE User='fpfixture'" | grep -q fpfixture; then
  echo "Fixture database exists; refusing"; exit 1
fi
install -d -m 755 /srv/fusionpanel
touch /srv/fusionpanel/.s42-owned
install -d -m 755 /srv/fusionpanel/sites /srv/fusionpanel/staging
install -d -m 700 /var/lib/fusionpanel-s42 /etc/fusionpanel-s42 /etc/fusionpanel-s42/pdns
install -d -m 755 /etc/bind/fusionpanel-s42 /etc/bind/fusionpanel-s42/keys
install -d -m 755 /run/fusionpanel/redis
# The default services are isolated on this disposable VM. Bind listeners to loopback.
cp -a /etc/postfix/main.cf /etc/fusionpanel-s42/postfix-main.cf.original
if [[ -f /etc/rspamd/local.d/worker-proxy.inc ]]; then
  cp -a /etc/rspamd/local.d/worker-proxy.inc /etc/fusionpanel-s42/rspamd-proxy.original
fi
if [[ -L /etc/nginx/sites-enabled/default ]]; then
  readlink /etc/nginx/sites-enabled/default > /etc/fusionpanel-s42/nginx-default.original
fi
cp -a /etc/bind/named.conf.options /etc/fusionpanel-s42/named.conf.options.original
cp -a /etc/bind/named.conf.local /etc/fusionpanel-s42/named.conf.local.original
touch /etc/fusionpanel-s42/configs-backed-up
useradd --create-home --shell /bin/bash fpfixture
install -d -o fpfixture -g fpfixture -m 755 "$ROOT"
id -u fpfixture > /srv/fusionpanel/s42-fixture.uid
php_version="$(php -r 'echo PHP_MAJOR_VERSION.".".PHP_MINOR_VERSION;')"
printf '%s\n' "$php_version" > /srv/fusionpanel/s42-fixture.php-version

# Verify the pinned upstream CLI against the operator-provided trusted digest.
curl --fail --silent --show-error --location --max-time 120 \
  https://github.com/wp-cli/wp-cli/releases/download/v2.12.0/wp-cli-2.12.0.phar \
  -o /etc/fusionpanel-s42/wp.phar
printf '%s  %s\n' "$SPRINT42_WP_CLI_SHA256" /etc/fusionpanel-s42/wp.phar | sha256sum --check --status
install -m 755 /etc/fusionpanel-s42/wp.phar /usr/local/bin/wp

# The default services are isolated on this disposable VM. Bind listeners to loopback.
cat > /etc/bind/named.conf.options <<'CONF'
options {
  directory "/var/cache/bind";
  recursion no;
  listen-on { 127.0.0.1; };
  listen-on-v6 { none; };
};
CONF
cat > /etc/bind/fusionpanel-s42/unsigned.zone <<'ZONE'
$TTL 300
@ IN SOA ns1.bind.fixture.test. hostmaster.bind.fixture.test. ( 2026121601 3600 600 86400 300 )
@ IN NS ns1.bind.fixture.test.
ns1 IN A 127.0.0.1
ZONE
cp /etc/bind/fusionpanel-s42/unsigned.zone /etc/bind/fusionpanel-s42/signed.zone
printf '\nzone "bind.fixture.test" { type primary; file "/etc/bind/fusionpanel-s42/signed.zone"; };\n' >> /etc/bind/named.conf.local
dnssec-keygen -q -K /etc/bind/fusionpanel-s42/keys -a ECDSAP256SHA256 -n ZONE bind.fixture.test >/dev/null
dnssec-keygen -q -K /etc/bind/fusionpanel-s42/keys -a ECDSAP256SHA256 -n ZONE -f KSK bind.fixture.test >/dev/null
named-checkconf
systemctl restart named

schema="$(dpkg -L pdns-backend-sqlite3 | grep '/schema.sqlite3.sql$' | head -n 1)"
[[ -f "$schema" ]] || { echo "PowerDNS SQLite schema unavailable"; exit 1; }
sqlite3 /var/lib/fusionpanel-s42/pdns.sqlite < "$schema"
sqlite3 /var/lib/fusionpanel-s42/pdns.sqlite <<'SQL'
INSERT INTO domains(name,type) VALUES('pdns.fixture.test','NATIVE');
INSERT INTO records(domain_id,name,type,content,ttl,prio) VALUES
(1,'pdns.fixture.test','SOA','ns1.pdns.fixture.test hostmaster.pdns.fixture.test 2026121601 3600 600 86400 300',300,0),
(1,'pdns.fixture.test','NS','ns1.pdns.fixture.test',300,0),
(1,'ns1.pdns.fixture.test','A','127.0.0.1',300,0);
SQL
cat > /etc/fusionpanel-s42/pdns/pdns.conf <<'CONF'
launch=gsqlite3
gsqlite3-database=/var/lib/fusionpanel-s42/pdns.sqlite
gsqlite3-dnssec=yes
include-dir=
local-address=127.0.0.1
local-port=15353
allow-axfr-ips=127.0.0.1
CONF
cat > /etc/systemd/system/fusionpanel-pdns.service <<'UNIT'
[Unit]
Description=Disposable FusionPanel PowerDNS fixture
[Service]
ExecStart=/usr/sbin/pdns_server --config-dir=/etc/fusionpanel-s42/pdns
Restart=no
UNIT
systemctl daemon-reload
systemctl start fusionpanel-pdns.service

postconf -e 'inet_interfaces = loopback-only'
systemctl restart postfix
touch /etc/rspamd/local.d/worker-proxy.inc
systemctl restart rspamd

rm -f /etc/nginx/sites-enabled/default
printf '# Managed by FusionPanel\n' > /etc/nginx/fusionpanel-s42.inc
cat > /etc/nginx/conf.d/fusionpanel-s42.conf <<CONF
server {
  listen 127.0.0.1:18080;
  server_name localhost;
  root $ROOT;
  location ~ \.php$ {
    include /etc/nginx/fusionpanel-s42.inc;
    include fastcgi_params;
    fastcgi_param SCRIPT_FILENAME \$document_root\$fastcgi_script_name;
  }
}
CONF
nginx -t
systemctl restart nginx
systemctl start "php${php_version}-fpm.service" mariadb.service

# The dedicated Redis instance has no TCP listener or persistence.
cat > /etc/fusionpanel-s42/redis.conf <<'CONF'
port 0
unixsocket /run/fusionpanel/redis/11111111-1111-4111-8111-111111111111.sock
unixsocketperm 777
save ""
appendonly no
daemonize no
CONF
cat > /etc/systemd/system/fusionpanel-redis-s42.service <<'UNIT'
[Unit]
Description=Disposable FusionPanel Redis fixture
[Service]
ExecStart=/usr/bin/redis-server /etc/fusionpanel-s42/redis.conf
Restart=no
UNIT
systemctl daemon-reload
systemctl start fusionpanel-redis-s42.service

dbpass="$(openssl rand -hex 24)"
mysql -e "CREATE DATABASE fpfixture; CREATE USER 'fpfixture'@'localhost' IDENTIFIED BY '$dbpass'; GRANT ALL PRIVILEGES ON fpfixture.* TO 'fpfixture'@'localhost';"
wp_site() { runuser -u fpfixture -- /usr/local/bin/wp "--path=$ROOT" "$@"; }
wp_site core download --version=6.8.2 --locale=en_US
wp_site config create --dbname=fpfixture --dbuser=fpfixture "--dbpass=$dbpass" --dbhost=localhost
unset dbpass
wp_site core install --url=http://localhost:18080 --title=Fixture --admin_user=fixtureadmin \
  --admin_password="$(openssl rand -hex 24)" --admin_email=fixture@example.test --skip-email
wp_site config set WP_REDIS_PATH "/run/fusionpanel/redis/$SITE.sock" --type=constant
wp_site config set WP_REDIS_PREFIX "fp-$SITE:" --type=constant
wp_site plugin install redis-cache --activate
printf '<?php echo "uid=" . posix_geteuid();' > "$ROOT/health.php"
chown fpfixture:fpfixture "$ROOT/health.php"
install -d -m 700 /var/lib/fusionpanel-s42/restic
RESTIC_PASSWORD=disposable-s42-fixture-password restic --no-cache -r /var/lib/fusionpanel-s42/restic init
