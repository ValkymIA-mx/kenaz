# Baseline for ARM64 Linux: Debian stable, the only ARM64 Linux guest (LX5).
# Re-pin when Debian stable moves to a new release (docs/runbooks/dev-environment-fedora.md, D12).
FROM docker.io/library/debian:13

# gcc/libc6-dev link the x86-64 build scripts (build.rs runs inside the container);
# gcc-aarch64-linux-gnu links the ARM64 binary.
RUN dpkg --add-architecture arm64 \
 && apt-get update \
 && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
      ca-certificates pkg-config \
      gcc libc6-dev \
      gcc-aarch64-linux-gnu libc6-dev-arm64-cross \
      libpcsclite-dev:arm64 libudev-dev:arm64 libfontconfig-dev:arm64 \
      libwayland-dev:arm64 libxkbcommon-dev:arm64 \
 && rm -rf /var/lib/apt/lists/*

ENV CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER=aarch64-linux-gnu-gcc \
    CC_aarch64_unknown_linux_gnu=aarch64-linux-gnu-gcc \
    PKG_CONFIG_ALLOW_CROSS=1 \
    PKG_CONFIG_LIBDIR=/usr/lib/aarch64-linux-gnu/pkgconfig:/usr/share/pkgconfig
