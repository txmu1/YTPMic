#!/bin/bash
# Сборочное окружение YTP Mic 2 (Rust → Windows exe), Claude Developer, 19.12.2026.
# rustup и cargo — в /data/agent/rust (переживают перезапуск машины); mingw-w64 ставится через apt вне /data/agent,
# поэтому после перезапуска машины этот скрипт нужно запустить снова.
set -e
export RUSTUP_HOME=/data/agent/rust/rustup CARGO_HOME=/data/agent/rust/cargo
mkdir -p /data/agent/rust/dl
if ! command -v x86_64-w64-mingw32-gcc >/dev/null || ! command -v cc >/dev/null || ! command -v pkg-config >/dev/null; then
  DEBIAN_FRONTEND=noninteractive apt-get update -qq
  # mingw — сборка exe; gcc и pkg-config с заголовками Wayland/xkbcommon — тестовая сборка окна под Linux;
  # mesa и xvfb — снимки окна без экрана.
  DEBIAN_FRONTEND=noninteractive apt-get install -y -qq mingw-w64 gcc libc6-dev pkg-config libwayland-dev libxkbcommon-dev \
    libgl1-mesa-dri libegl1 libxkbcommon-x11-0 libxcursor1 libxrandr2 libxi6 xvfb >/dev/null
fi
if [ -x /usr/bin/x86_64-w64-mingw32-gcc-posix ]; then
  update-alternatives --set x86_64-w64-mingw32-gcc /usr/bin/x86_64-w64-mingw32-gcc-posix >/dev/null || true
  update-alternatives --set x86_64-w64-mingw32-g++ /usr/bin/x86_64-w64-mingw32-g++-posix >/dev/null || true
fi
if [ ! -x "$CARGO_HOME/bin/cargo" ]; then
  curl -sSf https://sh.rustup.rs -o /data/agent/rust/dl/rustup-init.sh
  cd /data/agent/rust && sh /data/agent/rust/dl/rustup-init.sh -y --no-modify-path --profile minimal --default-toolchain stable
fi
"$CARGO_HOME/bin/rustup" target add x86_64-pc-windows-gnu
"$CARGO_HOME/bin/cargo" --version
"$CARGO_HOME/bin/rustc" --version
x86_64-w64-mingw32-gcc --version | head -1
echo SETUP_OK
