ARG WORDPRESS_BASE
FROM ${WORDPRESS_BASE}
ARG RUNTIME_GID
RUN groupmod -g "${RUNTIME_GID}" www-data && chgrp -R www-data /var/www
ARG RUNTIME_UID
ENV FP_FIXTURE_UID=${RUNTIME_UID} FP_FIXTURE_GID=${RUNTIME_GID}
COPY fixture-entrypoint.sh /usr/local/bin/fixture-entrypoint
RUN chmod 0555 /usr/local/bin/fixture-entrypoint
ENTRYPOINT ["/usr/local/bin/fixture-entrypoint"]
