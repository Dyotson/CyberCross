# Build from the workspace root:
#   docker build -f crates/cc-hub/Dockerfile -t cc-hub .
FROM docker.io/library/rust:1-slim-bookworm AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
RUN cargo build --release --locked -p cc-hub --bin cc-hub \
 && strip target/release/cc-hub

FROM gcr.io/distroless/cc-debian12:nonroot
COPY --from=build /src/target/release/cc-hub /usr/local/bin/cc-hub
USER nonroot:nonroot
ENV CC_HUB_LISTEN=0.0.0.0:27077
EXPOSE 27077/udp
# The hub keeps nothing worth flushing, and as PID 1 it would ignore SIGTERM, so
# "docker stop" would otherwise wait out its timeout.
STOPSIGNAL SIGKILL
ENTRYPOINT ["/usr/local/bin/cc-hub"]
