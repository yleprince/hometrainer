FROM alpine:3.22
RUN apk add --no-cache sqlite tzdata
COPY backup.sh /usr/local/bin/backup.sh
CMD ["/usr/local/bin/backup.sh", "--daemon"]
