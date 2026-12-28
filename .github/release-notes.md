## 更新内容

### 新功能

- **摸鱼小窗可以在鼠标移开时隐藏文字**：把鼠标移进小窗，点工具条上的「文字常显」，切成「移开隐藏」。之后鼠标一离开，文字就看不见了；移回来还在刚才读到的地方。默认不隐藏，选过一次会记住（[d06f7b7](https://github.com/MoYiC6/fanqie-desktop/commit/d06f7b7)，[#46](https://github.com/MoYiC6/fanqie-desktop/issues/46)）
- **书籍详情页显示在读人数和评分**：有些书查不到评分，查不到就不显示（[9d37f99](https://github.com/MoYiC6/fanqie-desktop/commit/9d37f99)，[#46](https://github.com/MoYiC6/fanqie-desktop/issues/46)）

### 问题修复

- **Windows 上段评里的图片和部分头像显示不出来**：这些图片是 HEIC 格式，Windows 版原先打不开，配图是空的，头像变成默认图标。现在能正常显示，点开也能看大图（[ce67cef](https://github.com/MoYiC6/fanqie-desktop/commit/ce67cef)，[#47](https://github.com/MoYiC6/fanqie-desktop/pull/47)，感谢 @3255762055）

> 1.2.1 及以后的版本会在应用内自动更新到这一版；1.2.0 及更早版本需要手动下载安装一次。

## 下载

| 系统 | 文件 |
| --- | --- |
| macOS（Apple 芯片） | `*-mac-arm64.dmg` |
| macOS（Intel） | `*-mac-x64.dmg` |
| Windows | `*-win-x64.exe` |
| Linux | `*-linux-x86_64.AppImage` |

## 首次打开

安装包没有用 Apple / 微软的开发者证书签名，首次打开需要手动放行：

- **macOS**：提示"无法验证开发者"时，在「系统设置 → 隐私与安全性」里点"仍要打开"。如果提示"已损坏，无法打开"，在终端执行 `xattr -cr /Applications/番茄小说.app`。
- **Windows**：SmartScreen 拦截时，点"更多信息 → 仍要运行"。
- **Linux**：执行 `chmod +x fanqie-desktop-*.AppImage` 后运行。

装好之后不用再手动下载新版：应用启动时会检查更新，确认后在后台下载安装，重启即生效（v1.2.1 起）。

## 免责声明

本项目是非官方第三方客户端，仅供学习与技术研究，严禁商用。使用前请阅读 [免责声明](https://github.com/MoYiC6/fanqie-desktop/blob/main/DISCLAIMER.md)。
