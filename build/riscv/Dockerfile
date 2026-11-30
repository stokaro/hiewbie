FROM ubuntu@sha256:562111b88caa79c71391c0c4d3c2114a7d5c35915c20561fd893cb1e07929e6b

COPY --chmod=0755 install-snapshot-packages.sh /usr/local/bin/install-snapshot-packages

RUN apt-get update -o APT::Update::Error-Mode=any \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm /etc/apt/sources.list.d/ubuntu.sources \
    && printf '%s\n' \
        'deb [arch=amd64 check-valid-until=no] https://snapshot.ubuntu.com/ubuntu/20261129T100000Z/ noble main universe' \
        'deb [arch=amd64 check-valid-until=no] https://snapshot.ubuntu.com/ubuntu/20261129T100000Z/ noble-updates main universe' \
        'deb [arch=riscv64] https://ports.ubuntu.com/ubuntu-ports/ noble main universe' \
        > /etc/apt/sources.list.d/hiewbie.list \
    && dpkg --add-architecture riscv64 \
    && apt-get update -o APT::Update::Error-Mode=any -o Acquire::Retries=2 -o Acquire::https::Timeout=30 \
    && install-snapshot-packages 20261129T100000Z \
        curl cpio gcc libc6-dev python3 \
        gcc-riscv64-linux-gnu=4:13.2.0-7ubuntu1 \
        gcc-13-riscv64-linux-gnu=13.3.0-6ubuntu2~24.04.1cross1 \
        binutils-riscv64-linux-gnu=2.42-4ubuntu2.11 \
        libc6-riscv64-cross=2.39-0ubuntu8cross1 \
        libc6-dev-riscv64-cross=2.39-0ubuntu8cross1 \
        qemu-system-misc=1:8.2.2+ds-0ubuntu1.18

RUN curl --fail --location --retry 3 --silent --show-error \
        https://static.rust-lang.org/rustup/archive/1.28.2/x86_64-unknown-linux-gnu/rustup-init \
        -o /tmp/rustup-init \
    && echo '20a06e644b0d9bd2fbdbfd52d42540bdde820ea7df86e92e533c073da0cdd43c  /tmp/rustup-init' | sha256sum -c - \
    && chmod 755 /tmp/rustup-init \
    && /tmp/rustup-init -y --no-modify-path --profile minimal --default-toolchain 1.90.0 \
        --target riscv64gc-unknown-linux-gnu \
    && rm /tmp/rustup-init
ENV PATH="/root/.cargo/bin:${PATH}"
ENV HIEWBIE_BUILDER_IMAGE="ubuntu@sha256:562111b88caa79c71391c0c4d3c2114a7d5c35915c20561fd893cb1e07929e6b"
ENV HIEWBIE_BUILDER_SNAPSHOT="20261129T100000Z"
