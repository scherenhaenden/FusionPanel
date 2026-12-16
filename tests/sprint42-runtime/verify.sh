#!/usr/bin/env bash
set -euo pipefail
source "$(dirname "$0")/guard.sh"
[[ "$(id -u)" == 0 ]] || exit 1
step="${1:?step required}"
case "$step" in
  bind)
    dig @127.0.0.1 bind.fixture.test DNSKEY +dnssec +noall +answer | grep -q 'RRSIG'
    ;;
  pdns)
    dig @127.0.0.1 -p 15353 pdns.fixture.test SOA +dnssec +noall +answer | grep -q 'RRSIG'
    ;;
  mail)
    [[ "$(postconf -h relayhost)" == '[relay.fixture.test]:587' ]]
    [[ "$(postconf -h smtp_tls_security_level)" == encrypt ]]
    systemctl is-active --quiet postfix rspamd
    timeout 5 bash -c 'exec 3<>/dev/tcp/127.0.0.1/11332'
    timeout 5 bash -c 'exec 3<>/dev/tcp/127.0.0.1/25; read -r line <&3; [[ "$line" == 220* ]]'
    ;;
  php)
    expected="$(cat /srv/fusionpanel/s42-fixture.uid)"
    [[ "$(curl --fail --silent --show-error --max-time 10 http://127.0.0.1:18080/health.php)" == "uid=$expected" ]]
    ;;
  wordpress)
    runuser -u fpfixture -- /usr/local/bin/wp --path=/srv/fusionpanel/sites/11111111-1111-4111-8111-111111111111 core is-installed
    ;;
  redis)
    test -f /srv/fusionpanel/sites/11111111-1111-4111-8111-111111111111/wp-content/object-cache.php
    runuser -u fpfixture -- /usr/local/bin/wp --path=/srv/fusionpanel/sites/11111111-1111-4111-8111-111111111111 cache set s42 verified
    [[ "$(runuser -u fpfixture -- /usr/local/bin/wp --path=/srv/fusionpanel/sites/11111111-1111-4111-8111-111111111111 cache get s42)" == verified ]]
    ;;
  stage)
    test -f /srv/fusionpanel/staging/wp-core-22222222-2222-4222-8222-222222222222/wp-includes/version.php
    test ! -e /srv/fusionpanel/staging/wp-core-22222222-2222-4222-8222-222222222222/wp-config.php
    test ! -e /srv/fusionpanel/staging/wp-core-22222222-2222-4222-8222-222222222222/wp-content
    ;;
  restic)
    cmp /srv/fusionpanel/sites/11111111-1111-4111-8111-111111111111/health.php /srv/fusionpanel/staging/restored/health.php
    ;;
  *) exit 2 ;;
esac
echo "$step live verification passed"
