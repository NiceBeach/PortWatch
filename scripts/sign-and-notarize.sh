#!/bin/bash
# PortWatch 完整签名公证脚本
# 使用前先修改下面的配置

set -e

# ============ 配置区（改成你的） ============
APPLE_ID="你的Apple ID邮箱"           # 如: zhangsan@gmail.com
TEAM_ID="你的Team ID"                 # 如: ABC123DEF4（10位字母数字）
CERT_NAME="Developer ID Application: 你的名字 (TEAM_ID)"  # 如: Developer ID Application: Zhang San (ABC123DEF4)
PASSWORD="@keychain:AC_PASSWORD"      # 不用改，用钥匙串里存的
# ==========================================

APP_NAME="PortWatch"
PROJECT_ROOT="/Users/huanglei/my-projects/PortWatch"
APP_PATH="$PROJECT_ROOT/src-tauri/target/release/bundle/macos/PortWatch.app"
DMG_PATH="$PROJECT_ROOT/src-tauri/target/release/bundle/dmg/PortWatch_0.1.0_x64.dmg"
ZIP_PATH="/tmp/PortWatch.zip"
ENTITLEMENTS="$PROJECT_ROOT/src-tauri/entitlements.plist"

echo "================================"
echo "🔐 PortWatch 签名公证工具"
echo "================================"
echo ""

# 检查配置
if [[ "$APPLE_ID" == "你的Apple ID邮箱" ]]; then
    echo "❌ 请先修改脚本里的 APPLE_ID、TEAM_ID、CERT_NAME"
    exit 1
fi

# 检查 App 是否存在
if [[ ! -d "$APP_PATH" ]]; then
    echo "❌ App 不存在，请先构建：bun run tauri build"
    exit 1
fi

echo "📦 Step 1: 签名 App..."
codesign --deep --force --verify --verbose \
  --sign "$CERT_NAME" \
  --options runtime \
  --entitlements "$ENTITLEMENTS" \
  "$APP_PATH"

echo "✅ 签名成功"
echo ""

echo "📦 Step 2: 打包成 zip..."
ditto -c -k --keepParent "$APP_PATH" "$ZIP_PATH"
echo "✅ 打包完成"
echo ""

echo "📤 Step 3: 提交公证（需等待 1-5 分钟）..."
xcrun notarytool submit "$ZIP_PATH" \
  --apple-id "$APPLE_ID" \
  --team-id "$TEAM_ID" \
  --password "$PASSWORD" \
  --wait

echo "✅ 公证成功"
echo ""

echo "📌 Step 4: Staple 公证结果..."
xcrun stapler staple "$APP_PATH"
echo "✅ Staple 完成"
echo ""

echo "💿 Step 5: 重新打包 DMG..."
rm -f "$DMG_PATH"
cd "$PROJECT_ROOT"
bun run tauri build

echo ""
echo "🎉 完成！"
echo ""
echo "📂 输出文件："
echo "   App:  $APP_PATH"
echo "   DMG:  $DMG_PATH"
echo ""
echo "🔍 验证签名："
codesign -dv --verbose=4 "$APP_PATH" 2>&1 | grep -E "Authority|Identifier|TeamIdentifier"
echo ""
echo "🔍 验证公证："
spctl --assess --verbose --type execute "$APP_PATH" 2>&1
echo ""
echo "✅ 现在可以上传到 GitHub Release 了！"
