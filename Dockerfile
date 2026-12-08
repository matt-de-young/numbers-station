# syntax=docker/dockerfile:1

# Build from the repository root (build.rs reads ../proto):
#   docker build -t numbers-service:dev .

# The channel in rust-toolchain.toml; CI passes it as a build arg. That file
# isn't copied in, so rustup uses the image's toolchain instead of
# downloading another.
ARG RUST_VERSION=1.100

FROM rust:${RUST_VERSION}-slim-trixie AS build
WORKDIR /src/numbers-service
# Build the dependencies first, against stub sources, so they're cached in
# their own layer (locally and in CI's layer cache) and a source change only
# recompiles the crate itself. build.rs and the protos are real, since the
# generated code depends on them.
COPY proto /src/proto
COPY numbers-service/Cargo.toml numbers-service/Cargo.lock numbers-service/build.rs ./
RUN mkdir src \
    && echo 'fn main() {}' > src/main.rs \
    && touch src/lib.rs \
    && cargo build --release --locked \
    && rm -rf src
COPY numbers-service/src src
# COPY keeps the files' timestamps, which can be older than the stubs'.
RUN touch src/main.rs src/lib.rs \
    && cargo build --release --locked

# glibc, libgcc and CA certificates, no shell; runs as uid 65532.
FROM gcr.io/distroless/cc-debian13:nonroot
COPY --from=build /src/numbers-service/target/release/numbers-service /usr/local/bin/numbers-service
# The default, [::1], isn't reachable from outside the container. [::] also
# accepts IPv4 connections.
ENV NUMBERS_ADDRESS=[::]:50051
EXPOSE 50051
ENTRYPOINT ["/usr/local/bin/numbers-service"]
