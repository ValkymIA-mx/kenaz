# Baseline for x86-64 guests: Debian stable, whose glibc (2.41) is older than
# every Linux guest's, including LX1 (Ubuntu 26.04, glibc 2.43).
# Must use the same base as the aarch64 image: cargo shares build scripts
# (target/debug/build) between --target builds, so a build script linked
# against a newer glibc fails to run in the older container.
# Re-pin when Debian stable moves to a new release (docs/runbooks/dev-environment-fedora.md, D12).
FROM docker.io/library/debian:13

RUN apt-get update \
 && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
      ca-certificates gcc libc6-dev pkg-config \
      libpcsclite-dev libudev-dev libfontconfig-dev libwayland-dev libxkbcommon-dev \
 && rm -rf /var/lib/apt/lists/*
