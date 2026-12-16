#!/usr/bin/env bash
set -euo pipefail
export LC_ALL=C
disk=/var/tmp/fp-quota.img
mountpoint=/mnt/fp-quota
site=11111111-1111-4111-8111-111111111111
mounted=0
cleanup() {
  set +e
  systemctl stop "fusionpanel-site-$site.service" 2>/dev/null
  if test -f "/etc/apparmor.d/fusionpanel-site-$site"; then
    apparmor_parser -R "/etc/apparmor.d/fusionpanel-site-$site" || echo 'AppArmor cleanup failed' >&2
  fi
  ip link del fp-test 2>/dev/null
  if (( mounted )); then
    fp-acceptance quota-clear || echo 'quota cleanup failed' >&2
    quotaoff -u "$mountpoint" || echo 'quotaoff failed' >&2
    umount "$mountpoint" || echo 'unmount failed' >&2
  fi
  rm -f "$disk"
}
trap cleanup EXIT
for command in systemctl systemd-analyze nginx fail2ban-client apparmor_parser aa-status repquota setquota mkfs.ext4 quotacheck quotaon ip tc curl runuser; do
  command -v "$command" >/dev/null || { echo "missing $command" >&2; exit 1; }
done
systemctl is-system-running --wait || test "$(systemctl is-system-running)" = degraded
aa-status >/dev/null
echo '=== versions ==='
systemctl --version | head -1
nginx -v
fail2ban-client --version
tc -V
repquota --version | head -1
echo '=== isolated quota ==='
mkdir -p "$mountpoint"
truncate -s 256M "$disk"
mkfs.ext4 -q -F "$disk"
mount -o loop,usrquota "$disk" "$mountpoint"
mounted=1
quotacheck -cum "$mountpoint"
quotaon -u "$mountpoint"
chmod 0777 "$mountpoint"
fp-acceptance quota-set
set +e
runuser -u fpquota -- dd if=/dev/zero of="$mountpoint/limited" bs=1M count=16 conv=fsync 2>/tmp/fp-dd-error
status=$?
set -e
test "$status" -ne 0
grep -q 'Disk quota exceeded' /tmp/fp-dd-error
rm -f "$mountpoint/limited" /tmp/fp-dd-error
fp-acceptance quota-clear
echo '=== isolated traffic control ==='
ip link add fp-test type dummy
ip link set fp-test up
fp-acceptance network-set
tc -j class show dev fp-test | grep -q '7f00:1'
fp-acceptance network-clear
echo '=== nginx and host security ==='
echo '# managed fixture' > /etc/nginx/conf.d/fp-rate.conf
systemctl start nginx
systemctl start fail2ban
mkdir -p "/srv/fusionpanel/sites/$site"
cat > "/etc/systemd/system/fusionpanel-site-$site.service" <<'UNIT'
[Unit]
Description=Disposable FusionPanel acceptance site
[Service]
ExecStart=/bin/sleep infinity
[Install]
WantedBy=multi-user.target
UNIT
systemctl daemon-reload
systemctl start "fusionpanel-site-$site.service"
fp-acceptance nginx-rate
grep -qx 'limit_rate 4096;' /etc/nginx/conf.d/fp-rate.conf
cat > /etc/nginx/fp-fixture-rules.conf <<'RULES'
SecRule REQUEST_HEADERS:Host "@streq blocked.invalid" "id:100001,phase:1,deny,status:403,log"
RULES
chmod 0644 /etc/nginx/fp-fixture-rules.conf
fp-acceptance security
nginx -t
nginx -T > /tmp/fp-nginx-config 2>&1
grep -q 'SecRuleEngine On' /tmp/fp-nginx-config
test "$(curl -s -o /dev/null -w '%{http_code}' http://127.0.0.1/)" = 200
test "$(curl -s -o /dev/null -w '%{http_code}' -H 'Host: blocked.invalid' http://127.0.0.1/)" = 403
grep -q 'Content-Security-Policy' /tmp/fp-nginx-config
fail2ban-client status nginx-http-auth
test "$(systemctl show -p Slice --value "fusionpanel-site-$site.service")" = fusionpanel-sites.slice
test "$(systemctl show -p AppArmorProfile --value "fusionpanel-site-$site.service")" = "fusionpanel-site-$site"
test "$(systemctl show -p ActiveState --value "fusionpanel-site-$site.service")" = active
aa-status | grep -q "fusionpanel-site-$site"
echo '=== validation failure and rollback ==='
echo 'invalid_fixture_directive on;' > /etc/nginx/conf.d/fp-invalid.conf
fp-acceptance rollback
rm /etc/nginx/conf.d/fp-invalid.conf
nginx -t
echo '=== acceptance complete ==='
