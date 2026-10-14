# SPDX-License-Identifier: MIT
# Build environment for GRT Snek OS and GRT Chik OS.
# Pinned to Debian stable so a build on any host produces the same ISO.
FROM debian:trixie-slim

ENV DEBIAN_FRONTEND=noninteractive
RUN apt-get update && apt-get install --no-install-recommends -y \
      live-build \
      debootstrap \
      xorriso \
      squashfs-tools \
      isolinux syslinux-common \
      grub-efi-amd64-bin grub-common \
      mtools dosfstools \
      ca-certificates \
      apt-utils \
      rsync \
      file \
      xz-utils \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /build
