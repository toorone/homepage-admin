# syntax=docker/dockerfile:1
FROM rust:1-bookworm AS build
WORKDIR /src

# Cache dependencies: build a dummy crate first.
COPY Cargo.toml Cargo.lock ./
RUN mkdir src && echo 'fn main() {}' > src/main.rs && touch src/lib.rs \
    && cargo build --release --locked \
    && rm -rf src target/release/deps/homepage_admin* target/release/deps/libhomepage_admin* \
       target/release/.fingerprint/homepage-admin-*

# Real sources. templates/ and askama.toml are needed at compile time only;
# assets are embedded with include_bytes!/include_str!.
COPY askama.toml ./
COPY templates ./templates
COPY assets ./assets
COPY src ./src
RUN touch src/main.rs src/lib.rs && cargo build --release --locked

FROM gcr.io/distroless/cc-debian12
COPY --from=build /src/target/release/homepage-admin /homepage-admin
# License texts: ours and the vendored front-end files'.
COPY LICENSE THIRD_PARTY_NOTICES.md assets/instrument-sans-OFL.txt /licenses/
EXPOSE 3001
# No shell or curl in this image: the binary probes itself (GET /healthz on BIND).
HEALTHCHECK --interval=30s --timeout=5s --start-period=10s CMD ["/homepage-admin","--healthcheck"]
ENTRYPOINT ["/homepage-admin"]
