FROM ubuntu:24.04
ENV DEBIAN_FRONTEND=noninteractive container=docker
RUN apt-get update && apt-get install -y --no-install-recommends \
    systemd systemd-sysv dbus nginx libnginx-mod-http-modsecurity \
    fail2ban apparmor apparmor-utils quota e2fsprogs iproute2 util-linux \
    ca-certificates curl procps && rm -rf /var/lib/apt/lists/*
RUN useradd --uid 1001 --create-home fpquota
COPY fusionpanel-s41-acceptance /usr/local/bin/fp-acceptance
COPY exercise.sh /usr/local/bin/fp-exercise
RUN chmod 0755 /usr/local/bin/fp-acceptance /usr/local/bin/fp-exercise
STOPSIGNAL SIGRTMIN+3
CMD ["/sbin/init"]
