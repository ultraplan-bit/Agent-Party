# Agent Party 图标

当前采用石墨灰底的圆脚铃铛猫：奶白猫身、眨眼表情、橙色项圈与铃铛，身体和尾巴呼应 A + P。

## 源文件

- [`src/assets/icons/logo.svg`](../../src/assets/icons/logo.svg)：完整彩色图标，也是侧栏、关于页和前端 favicon 共用的 SVG。
- [`tray/macos/status-template.svg`](tray/macos/status-template.svg)：同一只猫的单色猫头，用于 macOS 菜单栏；眼睛为透明镂空，由系统按菜单栏外观着色。

## 重新生成

安装项目依赖后，在仓库根目录运行：

```sh
pnpm icons:generate
```

该命令使用项目已安装的 Tauri CLI，更新本目录的桌面和移动端图标、macOS 的 24/48/72 px 托盘模板，以及深链接生成器内联的 32/64 px 图标。后者继续支持直接从磁盘打开。Flatpak 使用本目录的 `128x128.png`。

修改图案时编辑 SVG 源文件，再运行生成命令；PNG、ICO、ICNS 和工具页内联图均为生成产物。`dmg-background.png` 是独立的安装引导背景，不属于图标生成产物。
