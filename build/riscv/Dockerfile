FROM docker.io/library/alpine:3.23.8@sha256:644c1ad8fc45cc581ab1b5ea7ec1bebc9b037fd4801ad697ca124deb3f9c9332 AS bootstrap-roots

FROM ubuntu@sha256:562111b88caa79c71391c0c4d3c2114a7d5c35915c20561fd893cb1e07929e6b

COPY --chmod=0755 ubuntu-snapshot-apt.sh /usr/local/bin/ubuntu-snapshot-apt
COPY ubuntu-snapshot/dists/ /var/lib/hiewbie-ubuntu-snapshot/dists/

# Each fallback to the next mirror uses one APT retry. A pinned package that the
# live mirrors have replaced is only on Ubuntu Snapshot, the third mirror.
RUN --mount=type=bind,from=bootstrap-roots,source=/etc/ssl/certs/ca-certificates.crt,target=/run/bootstrap-ca.pem \
    printf 'Acquire::https::CaInfo "/run/bootstrap-ca.pem";\n' > /run/bootstrap-apt.conf \
    && export APT_CONFIG=/run/bootstrap-apt.conf \
    && ubuntu-snapshot-apt riscv64 \
    && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends -o Acquire::Retries=8 -o Acquire::https::Timeout=30 \
        ca-certificates curl cpio gcc libc6-dev python3 \
        gcc-riscv64-linux-gnu=4:13.2.0-7ubuntu1 \
        gcc-13-riscv64-linux-gnu=13.3.0-6ubuntu2~24.04.1cross1 \
        binutils-riscv64-linux-gnu=2.42-4ubuntu2.11 \
        libc6-riscv64-cross=2.39-0ubuntu8cross1 \
        libc6-dev-riscv64-cross=2.39-0ubuntu8cross1 \
        qemu-system-misc=1:8.2.2+ds-0ubuntu1.18 \
    && rm /run/bootstrap-apt.conf

RUN curl --fail --location --retry 3 --silent --show-error \
        https://static.rust-lang.org/rustup/archive/1.28.2/x86_64-unknown-linux-gnu/rustup-init \
        -o /tmp/rustup-init \
    && echo '20a06e644b0d9bd2fbdbfd52d42540bdde820ea7df86e92e533c073da0cdd43c  /tmp/rustup-init' | sha256sum -c - \
    && chmod 755 /tmp/rustup-init \
    && /tmp/rustup-init -y --no-modify-path --profile minimal --default-toolchain 1.100.1 \
        --target riscv64gc-unknown-linux-gnu \
    && rm /tmp/rustup-init
ENV PATH="/root/.cargo/bin:${PATH}"
ENV HIEWBIE_BUILDER_IMAGE="ubuntu@sha256:562111b88caa79c71391c0c4d3c2114a7d5c35915c20561fd893cb1e07929e6b"
ENV HIEWBIE_BUILDER_SNAPSHOT="20261129T100000Z"
