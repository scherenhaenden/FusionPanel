FROM nginx:alpine
ARG REV_BODY="revision-a-ok"
ARG HEALTH_STATUS="200"
ARG HEALTH_BODY="ok"
RUN printf 'server {\n  listen 80;\n  location = /health {\n    return %s "%s";\n  }\n  location / {\n    return 200 "%s";\n  }\n}\n' \
  "$HEALTH_STATUS" "$HEALTH_BODY" "$REV_BODY" > /etc/nginx/conf.d/default.conf
