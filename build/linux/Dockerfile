# The glibc of this release is the oldest one that the archives need to run.
ARG BUILDER_IMAGE=ubuntu:22.04@sha256:f8094bc50f643efc04935a4bc01e4050c7e117cfaefc6653c8215aa876f7762f
FROM ${BUILDER_IMAGE}

RUN sed -i 's/^deb /deb [arch=amd64] /' /etc/apt/sources.list \
    && dpkg --add-architecture arm64 \
    && for pocket in jammy jammy-updates jammy-security; do \
        printf 'deb [arch=arm64] http://ports.ubuntu.com/ubuntu-ports %s main universe\n' "$pocket"; \
    done > /etc/apt/sources.list.d/arm64.list \
    && apt-get update -o Acquire::Retries=2 \
    && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
        ca-certificates curl cpio gcc libc6-dev gcc-aarch64-linux-gnu libc6-dev-arm64-cross \
        qemu-system-x86 qemu-system-arm python3 xfsprogs btrfs-progs

RUN curl --fail --location --retry 3 --silent --show-error \
        https://static.rust-lang.org/rustup/archive/1.28.2/x86_64-unknown-linux-gnu/rustup-init \
        -o /tmp/rustup-init \
    && echo '20a06e644b0d9bd2fbdbfd52d42540bdde820ea7df86e92e533c073da0cdd43c  /tmp/rustup-init' | sha256sum -c - \
    && chmod 755 /tmp/rustup-init \
    && /tmp/rustup-init -y --no-modify-path --profile minimal --default-toolchain 1.101.0 \
        --target aarch64-unknown-linux-gnu \
    && rm /tmp/rustup-init

ENV PATH="/root/.cargo/bin:${PATH}"
ARG BUILDER_IMAGE
ENV HIEWBIE_BUILDER_IMAGE="${BUILDER_IMAGE}"
