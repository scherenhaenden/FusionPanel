FROM ubuntu:24.04
RUN apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends python3 ca-certificates libssl3t64 libsqlite3-0 libgcc-s1 && rm -rf /var/lib/apt/lists/* \
    && mkdir -p /opt/fp-s43
COPY --chmod=0755 docker-shim.py /usr/local/bin/docker
COPY --chmod=0644 upstream.py /opt/fp-s43/upstream.py
CMD ["sleep", "infinity"]
