FROM busybox:1.36
RUN mkdir -p /srv/www

COPY index.html /srv/www/index.html
RUN chmod 0444 /srv/www/index.html

VOLUME ["/srv/data"]

EXPOSE 8080
STOPSIGNAL SIGKILL

CMD ["busybox", "httpd", "-f", "-p", "0.0.0.0:8080", "-h", "/srv/www"]
