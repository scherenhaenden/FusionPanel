#!/bin/sh
set -eu
# Preserve the managed directory's host ownership when initializing this fixture.
if [ ! -e /var/www/html/index.php ]; then
  cp -a /usr/src/wordpress/. /var/www/html/
  chown -R "${FP_FIXTURE_UID}:${FP_FIXTURE_GID}" /var/www/html
  chmod -R g+rwX /var/www/html/wp-content
fi
exec docker-entrypoint.sh apache2-foreground
