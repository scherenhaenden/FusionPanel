ARG WORDPRESS_BASE
FROM ${WORDPRESS_BASE}
ARG RUNTIME_GID
RUN groupmod -g "${RUNTIME_GID}" www-data && chgrp -R www-data /var/www
