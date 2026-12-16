ARG UBUNTU_BASE=ubuntu:24.04@sha256:77eb101c607d6e3d4f5ad0c8a02c2136c689b98aba1f359e6502ba517e5c57ec
FROM ${UBUNTU_BASE}

ENV DEBIAN_FRONTEND=noninteractive

RUN apt-get -o Acquire::By-Hash=force -o Acquire::Retries=3 -o Acquire::http::No-Cache=true update \
    && apt-get install --no-install-recommends -y \
      nginx \
      ca-certificates \
      libgcc-s1 \
      util-linux \
    && dpkg-query -W nginx nginx-common \
    && rm -rf /var/lib/apt/lists/* \
    && mkdir -p /etc/nginx/fusionpanel

COPY start-node.sh /usr/local/bin/start-sprint3-node.sh
RUN chmod 0555 /usr/local/bin/start-sprint3-node.sh

ENTRYPOINT ["/usr/local/bin/start-sprint3-node.sh"]
