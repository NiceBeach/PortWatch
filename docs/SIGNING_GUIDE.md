# 签名公证操作指南

## 前置条件

1. ✅ Apple Developer 账号（$99/年）
2. ✅ Mac 电脑
3. ✅ Xcode（从 App Store 安装）

---

## 操作步骤

### 一、获取信息

打开终端，运行：

```bash
# 查看 Team ID
security find-identity -v -p codesigning

# 会显示类似：
# 1) ABC123DEF4 "Developer ID Application: Zhang San (ABC123DEF4)"
#    ^^^^^^^^^^ 这是 Team ID
#                 ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^ 这是证书名称
```

记下：
- **Team ID**: 10位字母数字（如 `ABC123DEF4`）
- **证书名称**: 完整名称（如 `Developer ID Application: Zhang San (ABC123DEF4)`）

---

### 二、存储密码到钥匙串

```bash
# 先在 appleid.apple.com 生成 App 专用密码

# 然后存储到钥匙串
xcrun notarytool store-credentials \
  --apple-id "你的Apple ID邮箱" \
  --team-id "你的Team ID" \
  --password "App专用密码" \
  AC_PASSWORD
```

---

### 三、修改脚本

编辑 `scripts/sign-and-notarize.sh`，修改前三行：

```bash
APPLE_ID="zhangsan@gmail.com"          # 你的 Apple ID
TEAM_ID="ABC123DEF4"                    # 你的 Team ID
CERT_NAME="Developer ID Application: Zhang San (ABC123DEF4)"  # 完整证书名
```

---

### 四、执行签名

```bash
cd /Users/huanglei/my-projects/PortWatch

# 添加执行权限
chmod +x scripts/sign-and-notarize.sh

# 运行
./scripts/sign-and-notarize.sh
```

等待 5-10 分钟，看到 "✅ 现在可以上传到 GitHub Release 了！" 就成功了。

---

## 常见问题

### Q: codesign 报错 "no identity found"

**原因**: 证书没安装

**解决**:
```bash
# 打开 Xcode，登录 Apple ID
open -a Xcode
# Xcode → Settings → Accounts → + → Apple ID

# 或手动下载证书
# 访问 developer.apple.com → Certificates → Download
# 双击 .cer 文件安装
```

### Q: notarytool 报错 "You must first sign the app"

**原因**: 签名步骤失败

**解决**: 检查证书名称是否正确
```bash
# 查看可用证书
security find-identity -v -p codesigning
```

### Q: 公证失败 "The signature of the binary is invalid"

**原因**: entitlements 文件有问题或签名参数错误

**解决**: 确保用了 `--options runtime` 和 `--entitlements`

### Q: 用户还是报"无法验证"

**原因**: 没有 Staple

**解决**: 确保执行了 `xcrun stapler staple`

---

## 验证清单

运行完脚本后，手动验证：

```bash
# 1. 验证签名
codesign -dv --verbose=4 \
  ./src-tauri/target/release/bundle/macos/PortWatch.app

# 应该看到:
# Authority=Developer ID Application: ...
# TeamIdentifier=你的Team ID

# 2. 验证公证
spctl --assess --verbose --type execute \
  ./src-tauri/target/release/bundle/macos/PortWatch.app

# 应该显示:
# accepted
# source=Notarized Developer ID

# 3. 验证 DMG 里的 App
# 双击 DMG → 打开 → 右键 App → 显示简介
# 应该看到 "已签名" 和公证信息
```

---

## 时间线

| 步骤 | 耗时 |
|------|------|
| 注册 Apple Developer | 1-2天（首次） |
| 安装证书 | 5分钟 |
| 存储密码 | 2分钟 |
| 签名 | 30秒 |
| 公证 | 1-5分钟 |
| Staple | 5秒 |
| **总计** | 首次 2天 / 之后 **10分钟** |

---

## 成本

- Apple Developer: **$99/年**
- 签名工具: 免费（Xcode 自带）
- 公证: 免费
- DMG 打包: 免费

**一次性投入 $99，之后无限次使用。**
