FROM ubuntu:24.04
RUN apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends openssh-server openssh-client ca-certificates libssl3t64 libsqlite3-0 libgcc-s1 python3 && rm -rf /var/lib/apt/lists/* \
    && useradd --create-home --shell /bin/sh fpterminal && passwd -d fpterminal \
    && mkdir -p /run/sshd /opt/fp-s44 && chmod 700 /opt/fp-s44
CMD ["sleep", "infinity"]
