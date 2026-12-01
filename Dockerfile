# syntax=docker/dockerfile:1

FROM node:24-slim AS web
WORKDIR /web
# .npmrc har engine-strict, så att fel Node-version stoppar bygget.
COPY web/package.json web/package-lock.json web/.npmrc ./
RUN npm ci
COPY web/ ./
RUN npm run build

FROM rust:1.99.1-slim-bookworm AS build
# Samma version som rust-toolchain.toml, men utan nedladdning av rustfmt och clippy.
ENV RUSTUP_TOOLCHAIN=1.99.1
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates crates
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked -p sn-server --bin sn-server --bin seed \
 && cp target/release/sn-server target/release/seed /usr/local/bin/

FROM gcr.io/distroless/cc-debian12:nonroot
WORKDIR /app
COPY --from=build /usr/local/bin/sn-server /usr/local/bin/seed /app/
COPY --from=web /web/build /app/web
ENV SN_BIND=0.0.0.0:8090 \
    SN_WEB_DIST=/app/web
EXPOSE 8090
ENTRYPOINT ["/app/sn-server"]
