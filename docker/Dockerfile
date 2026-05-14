FROM rust:alpine AS builder
RUN apk add --no-cache musl-dev binutils
WORKDIR /app

COPY Cargo.toml Cargo.lock ./
COPY src/ src/
COPY templates/ templates/
RUN cargo build --release && strip -s target/release/rompatcher && cp target/release/rompatcher /

FROM alpine:3.19
RUN mkdir -p /data /db /roms
COPY --from=builder /rompatcher /
COPY ui/ /ui/
COPY templates/config.toml /etc/rompatcher/config.toml
COPY docker/entrypoint.sh /entrypoint.sh
RUN chmod +x /entrypoint.sh
EXPOSE 3000
ENTRYPOINT ["/entrypoint.sh"]