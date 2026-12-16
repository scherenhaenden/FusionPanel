ARG UBUNTU_BASE=ubuntu:24.04@sha256:77eb101c607d6e3d4f5ad0c8a02c2136c689b98aba1f359e6502ba517e5c57ec
FROM ${UBUNTU_BASE}
ENV DEBIAN_FRONTEND=noninteractive
RUN sed -i "s|http://security.ubuntu.com/ubuntu|http://archive.ubuntu.com/ubuntu|g" /etc/apt/sources.list.d/ubuntu.sources \
    && apt-get -o Acquire::Retries=3 update && apt-get -o Acquire::Retries=3 install --no-install-recommends -y \
    ca-certificates bind9 bind9-utils bind9-dnsutils dovecot-imapd dovecot-lmtpd \
    opendkim opendkim-tools openssl postfix python3 \
    && rm -rf /var/lib/apt/lists/*
COPY sprint11/mail-entrypoint.sh /usr/local/bin/mail-entrypoint.sh
COPY sprint50/mail-dkim-entrypoint.sh /usr/local/bin/mail-dkim-entrypoint.sh
RUN chmod 0755 /usr/local/bin/mail-entrypoint.sh /usr/local/bin/mail-dkim-entrypoint.sh
ENTRYPOINT ["/usr/local/bin/mail-entrypoint.sh"]
