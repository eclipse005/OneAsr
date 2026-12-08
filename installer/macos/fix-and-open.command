#!/bin/bash
# OneAsr macOS one-click install helper.
# Terminal: type "bash " (with a space), drag this file in, then press Enter.
# Inside the disk image this file is named 安装 OneAsr.command.
#
# OneAsr macOS 一键安装。终端输入 bash 加空格，把本文件拖进去再回车。
# 磁盘映像里的文件名是「安装 OneAsr.command」。

set -euo pipefail

APP_NAME="OneAsr.app"
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
SRC_APP="${SCRIPT_DIR}/${APP_NAME}"
DST_DIR="/Applications"
DST_APP="${DST_DIR}/${APP_NAME}"

cd "${HOME}" 2>/dev/null || true

if /usr/bin/defaults read -g AppleLocale 2>/dev/null | /usr/bin/grep -qi '^zh'; then
  ZH=1
else
  ZH=0
fi

if [ "$ZH" = 1 ]; then
  TITLE="OneAsr 安装助手"
  TITLE_FAIL="OneAsr 安装失败"
  BTN="好"
  MSG_NO_APP="没有找到 ${APP_NAME}。请把「安装 OneAsr.command」和 ${APP_NAME} 放在同一个磁盘映像窗口里，再运行一次。"
  MSG_NO_DST="安装失败：${DST_DIR} 不存在。"
  MSG_COPY_FAILED="安装失败：没能写入「应用程序」文件夹。请手动把 OneAsr 拖进「应用程序」，再运行一次本脚本。"
  MSG_MISSING="安装失败：复制之后没有找到 ${DST_APP}。"
  MSG_FIX_FAILED="清除下载拦截失败。请打开「终端」执行： sudo xattr -cr /Applications/OneAsr.app"
  MSG_STILL_QUARANTINED="下载拦截标记还在。请打开「终端」执行： sudo xattr -cr /Applications/OneAsr.app"
  MSG_LAUNCH_FAILED="已经安装完成，但自动启动失败。请到「应用程序」文件夹里双击 OneAsr。"
  MSG_DONE=$'搞定。OneAsr 已安装并启动。\n\n首次运行会下载语音模型（几百 MB 起），界面里会显示进度。\n现在可以推出磁盘映像了。'
else
  TITLE="OneAsr Installer"
  TITLE_FAIL="OneAsr Install Failed"
  BTN="OK"
  MSG_NO_APP="Could not find ${APP_NAME}. Keep 安装 OneAsr.command and ${APP_NAME} in the same disk-image window, then run this script again."
  MSG_NO_DST="Install failed: ${DST_DIR} does not exist."
  MSG_COPY_FAILED="Install failed: could not write to the Applications folder. Drag OneAsr into Applications, then run this script again."
  MSG_MISSING="Install failed: ${DST_APP} was not found after copying."
  MSG_FIX_FAILED="Could not clear the download block. Open Terminal and run: sudo xattr -cr /Applications/OneAsr.app"
  MSG_STILL_QUARANTINED="The quarantine mark is still there. Open Terminal and run: sudo xattr -cr /Applications/OneAsr.app"
  MSG_LAUNCH_FAILED="Installed, but the app did not launch. Double-click OneAsr in your Applications folder."
  MSG_DONE=$'Done. OneAsr is installed and running.\n\nThe first launch downloads the speech models (a few hundred MB); progress shows in the app.\nYou can eject this disk image now.'
fi

note() {
  printf '%s\n' "$1"
  /usr/bin/osascript - "$1" "$TITLE" "$BTN" >/dev/null 2>&1 <<'EOF' || true
on run argv
  display dialog (item 1 of argv) buttons {item 3 of argv} default button 1 with title (item 2 of argv) with icon note
end run
EOF
}

halt() {
  printf 'Error: %s\n' "$1" >&2
  /usr/bin/osascript - "$1" "$TITLE_FAIL" "$BTN" >/dev/null 2>&1 <<'EOF' || true
on run argv
  display dialog (item 1 of argv) buttons {item 3 of argv} default button 1 with title (item 2 of argv) with icon caution
end run
EOF
  exit 1
}

run_admin() {
  /usr/bin/osascript - "$1" >/dev/null 2>&1 <<'EOF'
on run argv
  do shell script (item 1 of argv) with administrator privileges
end run
EOF
}

if [ ! -d "${SRC_APP}" ] && [ ! -d "${DST_APP}" ]; then
  halt "$MSG_NO_APP"
fi

if [ ! -d "${DST_DIR}" ]; then
  halt "$MSG_NO_DST"
fi

SRC_Q="$(printf '%q' "${SRC_APP}")"
DST_Q="$(printf '%q' "${DST_APP}")"

if [ -d "${SRC_APP}" ]; then
  echo "Installing ${APP_NAME} to ${DST_DIR}..."
  COPY_CMD="/bin/rm -rf ${DST_Q} && /usr/bin/ditto ${SRC_Q} ${DST_Q}"
  if ! /bin/sh -c "${COPY_CMD}" >/dev/null 2>&1; then
    run_admin "${COPY_CMD}" || halt "$MSG_COPY_FAILED"
  fi
fi

if [ ! -d "${DST_APP}" ]; then
  halt "$MSG_MISSING"
fi

echo "Clearing quarantine and signing ${APP_NAME}..."
SIGN_CMD="/usr/bin/xattr -cr ${DST_Q}; \
/usr/bin/find ${DST_Q}/Contents -type f \( -name '*.dylib' -o -name '*.so' \) -exec /usr/bin/codesign --force --sign - {} + 2>/dev/null || true; \
[ -f ${DST_Q}/Contents/MacOS/bin/ffmpeg ] && /usr/bin/codesign --force --sign - ${DST_Q}/Contents/MacOS/bin/ffmpeg || true; \
[ -f ${DST_Q}/Contents/MacOS/oneasr-cli ] && /usr/bin/codesign --force --sign - ${DST_Q}/Contents/MacOS/oneasr-cli || true; \
[ -f ${DST_Q}/Contents/MacOS/oneasr ] && /usr/bin/codesign --force --sign - ${DST_Q}/Contents/MacOS/oneasr || true; \
/usr/bin/codesign --force --deep --sign - ${DST_Q}"

if ! /bin/sh -c "${SIGN_CMD}" >/dev/null 2>&1; then
  run_admin "${SIGN_CMD}" || halt "$MSG_FIX_FAILED"
fi

if /usr/bin/xattr -p com.apple.quarantine "${DST_APP}" >/dev/null 2>&1; then
  halt "$MSG_STILL_QUARANTINED"
fi

echo "Launching ${APP_NAME}..."
/usr/bin/open "${DST_APP}" >/dev/null 2>&1 || halt "$MSG_LAUNCH_FAILED"

note "$MSG_DONE"
