# The tag keeps digest updates on this release. The image and the package
# snapshot that it installs from change together.
ARG BUILDER_IMAGE=ubuntu:24.04@sha256:562111b88caa79c71391c0c4d3c2114a7d5c35915c20561fd893cb1e07929e6b
FROM docker.io/library/alpine:3.25.0@sha256:9a02d613f3a6d99870f9a9dd74a8cd2fe7cd1e61ff8d0b44381464e26b8b8d0d AS bootstrap-roots

FROM ${BUILDER_IMAGE}

COPY --chmod=0755 ubuntu-snapshot-apt.sh /usr/local/bin/ubuntu-snapshot-apt
COPY ubuntu-snapshot/dists/ /var/lib/hiewbie-ubuntu-snapshot/dists/

# Each fallback to the next mirror uses one APT retry. A pinned package that the
# live mirrors have replaced is only on Ubuntu Snapshot, the third mirror. The
# install step bounds each download pass and resumes a stalled one.
RUN --mount=type=bind,from=bootstrap-roots,source=/etc/ssl/certs/ca-certificates.crt,target=/run/bootstrap-ca.pem \
    printf 'Acquire::https::CaInfo "/run/bootstrap-ca.pem";\n' > /run/bootstrap-apt.conf \
    && export APT_CONFIG=/run/bootstrap-apt.conf \
    && ubuntu-snapshot-apt \
    && ubuntu-snapshot-apt install \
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
ARG BUILDER_IMAGE
ENV HIEWBIE_BUILDER_IMAGE="${BUILDER_IMAGE}"
ENV HIEWBIE_BUILDER_SNAPSHOT="20261129T100000Z"
