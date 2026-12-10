FROM docker.io/library/alpine:3.23.8@sha256:644c1ad8fc45cc581ab1b5ea7ec1bebc9b037fd4801ad697ca124deb3f9c9332 AS bootstrap-roots

FROM ubuntu@sha256:562111b88caa79c71391c0c4d3c2114a7d5c35915c20561fd893cb1e07929e6b

COPY --chmod=0755 ubuntu-snapshot-apt.sh /usr/local/bin/ubuntu-snapshot-apt
COPY ubuntu-snapshot/dists/ /var/lib/hiewbie-ubuntu-snapshot/dists/

# Each fallback to the next mirror uses one APT retry. A pinned package that the
# live mirrors have replaced is only on Ubuntu Snapshot, the third mirror.
RUN --mount=type=bind,from=bootstrap-roots,source=/etc/ssl/certs/ca-certificates.crt,target=/run/bootstrap-ca.pem \
    printf 'Acquire::https::CaInfo "/run/bootstrap-ca.pem";\n' > /run/bootstrap-apt.conf \
    && export APT_CONFIG=/run/bootstrap-apt.conf \
    && ubuntu-snapshot-apt \
    && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends -o Acquire::Retries=8 -o Acquire::https::Timeout=30 \
        ca-certificates curl gcc libc6-dev python3 xz-utils \
        clang-18=1:18.1.3-1ubuntu1 \
        lld-18=1:18.1.3-1ubuntu1 \
        genisoimage=9:1.1.11-3.5 \
        qemu-system-x86=1:8.2.2+ds-0ubuntu1.18 \
        qemu-system-arm=1:8.2.2+ds-0ubuntu1.18 \
        qemu-efi-aarch64=2024.02-2ubuntu0.10 \
    && rm /run/bootstrap-apt.conf

ARG FREEBSD_TARGET
ARG RUST_VERSION
RUN curl --fail --location --retry 3 --silent --show-error \
        https://static.rust-lang.org/rustup/archive/1.28.2/x86_64-unknown-linux-gnu/rustup-init \
        -o /tmp/rustup-init \
    && echo '20a06e644b0d9bd2fbdbfd52d42540bdde820ea7df86e92e533c073da0cdd43c  /tmp/rustup-init' | sha256sum -c - \
    && chmod 755 /tmp/rustup-init \
    && /tmp/rustup-init -y --no-modify-path --profile minimal --default-toolchain "$RUST_VERSION" \
        --target "$FREEBSD_TARGET" \
    && rm /tmp/rustup-init

ENV PATH="/root/.cargo/bin:${PATH}"
ENV RUSTUP_TOOLCHAIN="${RUST_VERSION}"
ENV HIEWBIE_BUILDER_IMAGE="ubuntu@sha256:562111b88caa79c71391c0c4d3c2114a7d5c35915c20561fd893cb1e07929e6b"
ENV HIEWBIE_BUILDER_SNAPSHOT="20261129T100000Z"
