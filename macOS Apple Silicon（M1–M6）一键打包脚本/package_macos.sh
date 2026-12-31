#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (c) 2026 JoJiu (Jojiu Viewer). All rights reserved.
#
# One-click Apple Silicon (M1-M6, aarch64-apple-darwin) .app & .zip packager.
# Must be executed on macOS (Apple Silicon or Intel macOS with Xcode CLT + Rust toolchain).

set -euo pipefail

if [ "$(uname -s)" != "Darwin" ]; then
  echo "Error: macOS .app packaging must be run on macOS (Darwin), not $(uname -s)." >&2
  exit 1
fi

# Locate project root automatically whether invoked from root or from script folder
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
if [ -f "${SCRIPT_DIR}/../Cargo.toml" ]; then
  PROJECT_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"
elif [ -f "${PWD}/Cargo.toml" ]; then
  PROJECT_ROOT="${PWD}"
else
  echo "Error: Cargo.toml not found. Please run from Jojiu-Viewer root or script folder." >&2
  exit 1
fi
cd "${PROJECT_ROOT}"

APP_NAME="Jojiu Viewer"
BUNDLE_ID="com.jojiu.viewer"
VERSION="2.0.0"
ZIP_NAME="Jojiu-Viewer-V${VERSION}-macOS-Universal.zip"
DMG_NAME="Jojiu-Viewer-V${VERSION}-macOS-Universal.dmg"

export MACOSX_DEPLOYMENT_TARGET="12.0"

# Optional flag: set JOJIU_NO_DEFAULT_FEATURES=1 for clean-room public OSS releases
# without the experimental nikon-he-native feature (see LEGAL.md §1.5).
CARGO_FEATURE_ARGS=()
if [ "${JOJIU_NO_DEFAULT_FEATURES:-0}" = "1" ]; then
  echo "==> Building clean-room public release (without nikon-he-native)..."
  CARGO_FEATURE_ARGS=(--no-default-features)
fi

echo "==> Building macOS Universal binary (arm64 Apple Silicon + x86_64 Intel, minOS 12.0)..."
rustup target add aarch64-apple-darwin x86_64-apple-darwin || true
cargo build --release --locked --target aarch64-apple-darwin -p jojiu_ui --bin jojiu_ui ${CARGO_FEATURE_ARGS[@]+"${CARGO_FEATURE_ARGS[@]}"}
cargo build --release --locked --target x86_64-apple-darwin -p jojiu_ui --bin jojiu_ui ${CARGO_FEATURE_ARGS[@]+"${CARGO_FEATURE_ARGS[@]}"}

DIST_DIR="dist/macos"
APP_DIR="${DIST_DIR}/${APP_NAME}.app"
rm -rf "${DIST_DIR}"
mkdir -p "${APP_DIR}/Contents/MacOS" "${APP_DIR}/Contents/Resources" "${APP_DIR}/Contents/Frameworks"

lipo -create \
  "target/aarch64-apple-darwin/release/jojiu_ui" \
  "target/x86_64-apple-darwin/release/jojiu_ui" \
  -output "${APP_DIR}/Contents/MacOS/jojiu_ui"
chmod +x "${APP_DIR}/Contents/MacOS/jojiu_ui"
lipo -info "${APP_DIR}/Contents/MacOS/jojiu_ui"

# Bundle GPL-3.0-or-later license, changelog & legal notices inside app Resources
for doc in LICENSE LEGAL.md README.md CHANGELOG.md; do
  if [ -f "${doc}" ]; then
    cp "${doc}" "${APP_DIR}/Contents/Resources/${doc}"
  fi
done

# Bundle macOS application icon (ico/jojiuViewer.icns)
ICON_PLIST_ENTRY=""
if [ -f "ico/jojiuViewer.icns" ]; then
  cp "ico/jojiuViewer.icns" "${APP_DIR}/Contents/Resources/jojiuViewer.icns"
  ICON_PLIST_ENTRY="  <key>CFBundleIconFile</key><string>jojiuViewer</string>"
  echo "==> Embedded macOS icon: ico/jojiuViewer.icns"
else
  echo "Warning: ico/jojiuViewer.icns not found; app will use default icon."
fi

# Ensure @executable_path and @executable_path/../Frameworks are in rpath for dynamic libraries
install_name_tool -add_rpath "@executable_path" "${APP_DIR}/Contents/MacOS/jojiu_ui" 2>/dev/null || true
install_name_tool -add_rpath "@executable_path/../Frameworks" "${APP_DIR}/Contents/MacOS/jojiu_ui" 2>/dev/null || true

# Bundle optional libmpv (LGPL-2.1-or-later) & LibRaw (LGPL-2.1 / CDDL-1.0) into
# architecture-specific Frameworks/<arch>/ so Universal .app works out-of-the-box on BOTH
# Apple Silicon (arm64) and Intel (x86_64) Macs with zero manual setup!
HOST_ARCH="$(uname -m)"
BREW_PREFIX="$(brew --prefix 2>/dev/null || echo /opt/homebrew)"
FRAMEWORKS_DIR="${APP_DIR}/Contents/Frameworks/${HOST_ARCH}"
mkdir -p "${FRAMEWORKS_DIR}"

MPV_CANDIDATES=("./libmpv.2.dylib" "./libs/libmpv.2.dylib")
RAW_CANDIDATES=("./libraw_r.dylib" "./libraw.dylib" "./libs/libraw_r.dylib" "./libs/libraw.dylib")
if [ "${JOJIU_BUNDLE_HOMEBREW:-0}" = "1" ]; then
  MPV_CANDIDATES+=("${BREW_PREFIX}/lib/libmpv.2.dylib" "${BREW_PREFIX}/lib/libmpv.dylib")
  RAW_CANDIDATES+=("${BREW_PREFIX}/lib/libraw_r.dylib" "${BREW_PREFIX}/lib/libraw.dylib")
fi

vendor_src_map=""
for mpv_lib in "${MPV_CANDIDATES[@]}"; do
  if [ -f "${mpv_lib}" ]; then
    real_mpv="$(python3 -c 'import os,sys; print(os.path.realpath(sys.argv[1]))' "${mpv_lib}" 2>/dev/null || echo "${mpv_lib}")"
    cp -L "${mpv_lib}" "${FRAMEWORKS_DIR}/libmpv.2.dylib"
    chmod 755 "${FRAMEWORKS_DIR}/libmpv.2.dylib"
    vendor_src_map="${vendor_src_map}libmpv.2.dylib=$(dirname "${real_mpv}")"$'\n'
    echo "==> Bundled ${HOST_ARCH} libmpv into Contents/Frameworks/${HOST_ARCH} from ${mpv_lib}"
    break
  fi
done

for raw_lib in "${RAW_CANDIDATES[@]}"; do
  if [ -f "${raw_lib}" ]; then
    real_raw="$(python3 -c 'import os,sys; print(os.path.realpath(sys.argv[1]))' "${raw_lib}" 2>/dev/null || echo "${raw_lib}")"
    cp -L "${raw_lib}" "${FRAMEWORKS_DIR}/libraw.dylib"
    chmod 755 "${FRAMEWORKS_DIR}/libraw.dylib"
    vendor_src_map="${vendor_src_map}libraw.dylib=$(dirname "${real_raw}")"$'\n'
    echo "==> Bundled ${HOST_ARCH} LibRaw into Contents/Frameworks/${HOST_ARCH} from ${raw_lib}"
    break
  fi
done

# Recursively vendor transitive Homebrew/local dylib dependencies inside Contents/Frameworks/<arch>
# and rewrite @rpath / @loader_path / Homebrew load commands to @loader_path/<name> so the .app runs
# out-of-the-box on any Mac without requiring Homebrew to be installed!
if ls "${FRAMEWORKS_DIR}"/*.dylib >/dev/null 2>&1; then
  echo "==> Self-containing transitive ${HOST_ARCH} dylib dependencies in ${FRAMEWORKS_DIR}..."
  changed=1
  while [ "${changed}" -eq 1 ]; do
    changed=0
    for fw in "${FRAMEWORKS_DIR}"/*.dylib; do
      [ -f "${fw}" ] || continue
      fw_base="$(basename "${fw}")"
      fw_src_dir="$(printf '%s' "${vendor_src_map}" | awk -F= -v k="${fw_base}" '$1==k {print $2; exit}')"
      while IFS= read -r dep; do
        [ -z "${dep}" ] && continue
        case "${dep}" in
          /System/*|/usr/lib/*|@executable_path/*)
            continue
            ;;
        esac
        dep_name="$(basename "${dep}")"
        if [ ! -f "${FRAMEWORKS_DIR}/${dep_name}" ]; then
          resolved=""
          if [[ "${dep}" == @loader_path/* ]]; then
            rel="${dep#@loader_path/}"
            if [ -n "${fw_src_dir}" ] && [ -f "${fw_src_dir}/${rel}" ]; then
              resolved="${fw_src_dir}/${rel}"
            fi
          elif [ -f "${dep}" ]; then
            resolved="${dep}"
          elif [[ "${dep}" == @rpath/* ]]; then
            rel="${dep#@rpath/}"
            for base_dir in "${BREW_PREFIX}/lib" "${BREW_PREFIX}/opt" "/opt/homebrew/lib" "/usr/local/lib"; do
              if [ -f "${base_dir}/${rel}" ]; then
                resolved="${base_dir}/${rel}"
                break
              fi
            done
          fi
          if [ -n "${resolved}" ] && [ -f "${resolved}" ]; then
            real_res="$(python3 -c 'import os,sys; print(os.path.realpath(sys.argv[1]))' "${resolved}" 2>/dev/null || echo "${resolved}")"
            cp -L "${resolved}" "${FRAMEWORKS_DIR}/${dep_name}"
            chmod 755 "${FRAMEWORKS_DIR}/${dep_name}"
            vendor_src_map="${vendor_src_map}${dep_name}=$(dirname "${real_res}")"$'\n'
            changed=1
          fi
        fi
      done < <(otool -L "${fw}" | awk 'NR>1 {print $1}')
    done
  done

  for fw in "${FRAMEWORKS_DIR}"/*.dylib; do
    [ -f "${fw}" ] || continue
    chmod 755 "${fw}"
    fw_base="$(basename "${fw}")"
    install_name_tool -id "@loader_path/${fw_base}" "${fw}" 2>/dev/null || true
    while IFS= read -r dep; do
      [ -z "${dep}" ] && continue
      case "${dep}" in
        /System/*|/usr/lib/*)
          continue
          ;;
        *)
          dep_name="$(basename "${dep}")"
          if [ -f "${FRAMEWORKS_DIR}/${dep_name}" ]; then
            install_name_tool -change "${dep}" "@loader_path/${dep_name}" "${fw}" 2>/dev/null || true
          fi
          ;;
      esac
    done < <(otool -L "${fw}" | awk 'NR>1 {print $1}')
  done
fi

# Merge pre-vendored Intel x86_64 Frameworks if provided by CI (true dual-arch out-of-the-box!)
if [ -n "${JOJIU_EXTRA_X86_64_FRAMEWORKS:-}" ] && [ -d "${JOJIU_EXTRA_X86_64_FRAMEWORKS}" ]; then
  mkdir -p "${APP_DIR}/Contents/Frameworks/x86_64"
  cp -L "${JOJIU_EXTRA_X86_64_FRAMEWORKS}"/*.dylib "${APP_DIR}/Contents/Frameworks/x86_64/" 2>/dev/null || true
  chmod 755 "${APP_DIR}/Contents/Frameworks/x86_64"/*.dylib 2>/dev/null || true
  echo "==> Merged pre-vendored x86_64 Frameworks ($(ls -1 "${APP_DIR}/Contents/Frameworks/x86_64"/*.dylib 2>/dev/null | wc -l | tr -d ' ') dylibs)"
fi

cat > "${APP_DIR}/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>${APP_NAME}</string>
  <key>CFBundleDisplayName</key><string>${APP_NAME}</string>
  <key>CFBundleIdentifier</key><string>${BUNDLE_ID}</string>
  <key>CFBundleVersion</key><string>${VERSION}</string>
  <key>CFBundleShortVersionString</key><string>${VERSION}</string>
  <key>CFBundleGetInfoString</key><string>${APP_NAME} V${VERSION} — Native Lossless Media, RAW, Video, CAD &amp; 3D Studio (GPL-3.0-or-later)</string>
  <key>NSHumanReadableCopyright</key><string>Copyright © 2026 JoJiu. Licensed under GNU GPL v3.0 or later.</string>
  <key>CFBundleExecutable</key><string>jojiu_ui</string>
  <key>CFBundlePackageType</key><string>APPL</string>
${ICON_PLIST_ENTRY}
  <key>LSMinimumSystemVersion</key><string>12.0</string>
  <key>LSArchitecturePriority</key>
  <array>
    <string>arm64</string>
    <string>x86_64</string>
  </array>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSSupportsAutomaticGraphicsSwitching</key><true/>
  <key>CFBundleDocumentTypes</key>
  <array>
    <dict>
      <key>CFBundleTypeName</key><string>Supported Media, RAW, Video, CAD &amp; 3D</string>
      <key>CFBundleTypeRole</key><string>Viewer</string>
      <key>LSHandlerRank</key><string>Alternate</string>
      <key>CFBundleTypeExtensions</key>
      <array>
        <string>jpg</string><string>jpeg</string><string>png</string><string>webp</string>
        <string>tif</string><string>tiff</string><string>bmp</string><string>gif</string>
        <string>ico</string><string>icns</string><string>tga</string><string>qoi</string>
        <string>pcx</string><string>sgi</string><string>jp2</string>
        <string>heic</string><string>heif</string><string>avif</string><string>jxl</string>
        <string>exr</string><string>hdr</string><string>pfm</string><string>fits</string>
        <string>psd</string><string>psb</string><string>svg</string><string>pdf</string>
        <string>ai</string><string>pptx</string><string>cbz</string><string>cbr</string><string>cdr</string><string>eps</string><string>ps</string><string>md</string><string>markdown</string><string>dwg</string><string>dxf</string>
        <string>stl</string><string>3mf</string><string>obj</string><string>glb</string><string>gltf</string><string>ply</string>
        <string>nef</string><string>nrw</string><string>arw</string><string>cr2</string><string>cr3</string><string>crw</string>
        <string>dng</string><string>raf</string><string>orf</string><string>rw2</string><string>pef</string><string>srw</string>
        <string>iiq</string><string>3fr</string><string>fff</string><string>x3f</string><string>mrw</string><string>kdc</string>
        <string>mp4</string><string>m4v</string><string>mov</string><string>mkv</string><string>webm</string>
        <string>avi</string><string>wmv</string><string>flv</string><string>ts</string><string>mts</string><string>m2ts</string>
        <string>hevc</string><string>h265</string><string>265</string><string>h264</string><string>av1</string>
      </array>
    </dict>
  </array>
</dict>
</plist>
EOF

# Ad-hoc sign every vendored dylib (both arm64 & x86_64) then sign the .app bundle
find "${APP_DIR}/Contents/Frameworks" -type f -name "*.dylib" -exec codesign --force --sign - {} \; 2>/dev/null || true
codesign --force --deep --sign - "${APP_DIR}" || true

echo "==> Creating native one-click macOS Uninstaller app..."
UNINS_APP="${DIST_DIR}/Uninstall ${APP_NAME}.app"
UNINS_SCRIPT="${DIST_DIR}/uninstall_jojiu.applescript"
cat > "${UNINS_SCRIPT}" <<'APPLESCRIPT'
set confirmDlg to display dialog "确定彻底卸载 玖九查看器 (Jojiu Viewer)？" & return & return & "将自动执行以下操作：" & return & "• 退出正在运行的玖九查看器" & return & "• 还原全部图像/RAW/矢量文件的系统默认打开方式" & return & "• 清空全部配置、偏好设置与缓存残留" & return & "• 将 Jojiu Viewer.app 移入废纸篓" buttons {"取消", "彻底卸载"} default button "取消" with icon caution with title "卸载 玖九查看器 / Uninstall Jojiu Viewer"
if button returned of confirmDlg is not "彻底卸载" then
    return
end if

try
    do shell script "killall jojiu_ui >/dev/null 2>&1 || true"
end try
delay 0.4

-- Restore OS file associations & clean config/caches via the app binary before removing bundle
set appBin to "/Applications/Jojiu Viewer.app/Contents/MacOS/jojiu_ui"
try
    do shell script "if [ -x " & quoted form of appBin & " ]; then " & quoted form of appBin & " --uninstall-cleanup >/dev/null 2>&1 || true; fi"
end try

-- Ensure all user leftovers are completely wiped even if app was already deleted manually
try
    do shell script "rm -rf \"$HOME/.config/JojiuViewer\" \"$HOME/Library/Caches/com.jojiu.viewer\" \"$HOME/Library/Application Support/JojiuViewer\" \"$HOME/Library/Saved Application State/com.jojiu.viewer.savedState\" \"$HOME/Library/Preferences/com.jojiu.viewer.plist\""
end try

-- Move /Applications/Jojiu Viewer.app to Trash (fallback to rm -rf)
try
    do shell script "if [ -d '/Applications/Jojiu Viewer.app' ]; then osascript -e 'tell application \"Finder\" to delete POSIX file \"/Applications/Jojiu Viewer.app\"' >/dev/null 2>&1 || rm -rf '/Applications/Jojiu Viewer.app'; fi"
end try

display dialog "✓ 玖九查看器已彻底卸载！" & return & "所有文件关联已还原，配置、缓存与附带文件已全部清空。" buttons {"完成"} default button "完成" with title "卸载完成 / Uninstall Complete"
APPLESCRIPT

osacompile -o "${UNINS_APP}" "${UNINS_SCRIPT}"
rm -f "${UNINS_SCRIPT}"
if [ -f "ico/jojiuViewer.icns" ]; then
  cp "ico/jojiuViewer.icns" "${UNINS_APP}/Contents/Resources/droplet.icns"
fi
codesign --force --deep --sign - "${UNINS_APP}" || true

echo "==> Packing ${ZIP_NAME}..."
(cd "${DIST_DIR}" && ditto -c -k --sequesterRsrc --keepParent "${APP_NAME}.app" "../../${ZIP_NAME}")

echo "==> Creating drag-and-drop installer ${DMG_NAME} (with Uninstall ${APP_NAME}.app)..."
DMG_STAGE="${DIST_DIR}/dmg_stage"
rm -rf "${DMG_STAGE}"
mkdir -p "${DMG_STAGE}"
cp -R "${APP_DIR}" "${DMG_STAGE}/${APP_NAME}.app"
cp -R "${UNINS_APP}" "${DMG_STAGE}/Uninstall ${APP_NAME}.app"
ln -s /Applications "${DMG_STAGE}/Applications"
rm -f "${PROJECT_ROOT}/${DMG_NAME}"
hdiutil create -volname "${APP_NAME} V${VERSION}" -srcfolder "${DMG_STAGE}" -ov -format UDZO "${PROJECT_ROOT}/${DMG_NAME}"
rm -rf "${DMG_STAGE}"

echo "==> Done: ${PROJECT_ROOT}/${ZIP_NAME} and ${PROJECT_ROOT}/${DMG_NAME}"
