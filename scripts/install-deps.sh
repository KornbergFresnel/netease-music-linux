#!/usr/bin/env bash
# 安装 Ubuntu/Debian 上构建与运行 Netease Linux（Tauri v2）所需的系统依赖。
# 用法：sudo bash scripts/install-deps.sh
set -euo pipefail

if [[ "${EUID}" -ne 0 ]]; then
  echo "请使用 root 运行：sudo bash scripts/install-deps.sh" >&2
  exit 1
fi

apt-get update
apt-get install -y \
  # Tauri v2 基础依赖（https://v2.tauri.app/start/prerequisites/）
  libwebkit2gtk-4.1-dev \
  build-essential \
  curl \
  wget \
  file \
  libxdo-dev \
  libssl-dev \
  libayatana-appindicator3-dev \
  librsvg2-dev \
  # 音频输出（Phase 3：cpal / ALSA）与 D-Bus（MPRIS2）
  libasound2-dev \
  libdbus-1-dev \
  # 打包工具
  patchelf

echo "系统依赖安装完成。接下来请确保已安装 Rust（https://rustup.rs）与 Node.js 20+。"
