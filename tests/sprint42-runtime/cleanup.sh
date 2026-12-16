#!/usr/bin/env bash
set -euo pipefail
source "$(dirname "$0")/guard.sh"
[[ "$(id -u)" == 0 ]] || exit 1
[[ -f /srv/fusionpanel/.s42-owned ]] || { echo "No fixture ownership marker; nothing to remove"; exit 0; }
# Only fixture-owned services and paths on the disposable hosted VM.
systemctl stop fusionpanel-pdns.service fusionpanel-redis-s42.service 2>/dev/null || true
rm -f /etc/systemd/system/fusionpanel-pdns.service /etc/systemd/system/fusionpanel-redis-s42.service
systemctl daemon-reload
if [[ -f /etc/fusionpanel-s42/named.conf.options.original ]]; then
  cp -a /etc/fusionpanel-s42/named.conf.options.original /etc/bind/named.conf.options
fi
if [[ -f /etc/fusionpanel-s42/named.conf.local.original ]]; then
  cp -a /etc/fusionpanel-s42/named.conf.local.original /etc/bind/named.conf.local
fi
if [[ -f /etc/fusionpanel-s42/postfix-main.cf.original ]]; then
  cp -a /etc/fusionpanel-s42/postfix-main.cf.original /etc/postfix/main.cf
fi
if [[ -f /etc/fusionpanel-s42/rspamd-proxy.original ]]; then
  cp -a /etc/fusionpanel-s42/rspamd-proxy.original /etc/rspamd/local.d/worker-proxy.inc
elif [[ -f /etc/fusionpanel-s42/configs-backed-up ]]; then
  rm -f /etc/rspamd/local.d/worker-proxy.inc
fi
rm -f /etc/nginx/conf.d/fusionpanel-s42.conf /etc/nginx/fusionpanel-s42.inc
if [[ -f /etc/fusionpanel-s42/nginx-default.original ]]; then
  ln -sfn "$(cat /etc/fusionpanel-s42/nginx-default.original)" /etc/nginx/sites-enabled/default
fi
systemctl reload named postfix rspamd nginx 2>/dev/null || true
systemctl stop "php$(cat /srv/fusionpanel/s42-fixture.php-version 2>/dev/null || echo 8.3)-fpm.service" 2>/dev/null || true
rm -f /etc/php/*/fpm/pool.d/fusionpanel-11111111-1111-4111-8111-111111111111.conf
rm -f /etc/bind/fusionpanel-s42/unsigned.zone /etc/bind/fusionpanel-s42/signed.zone
rm -rf /etc/bind/fusionpanel-s42/keys /etc/bind/fusionpanel-s42
rm -rf /etc/fusionpanel-s42 /var/lib/fusionpanel-s42 /run/fusionpanel/redis /srv/fusionpanel
rmdir /run/fusionpanel 2>/dev/null || true
rm -f /usr/local/bin/wp
mysql -e "DROP DATABASE IF EXISTS fpfixture; DROP USER IF EXISTS 'fpfixture'@'localhost';" 2>/dev/null || true
id fpfixture >/dev/null 2>&1 && userdel --remove fpfixture || true
