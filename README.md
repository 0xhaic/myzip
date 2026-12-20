# MyZip

> 原生 macOS 压缩包管理工具 —— 融合 Bandizip 高效率交互与 macOS HIG 克制质感，基于 **Rust + GPUI 0.3.0** 与内置 **7-Zip 26.06** 引擎打造。

---

## 核心特性

- **多格式浏览与全局检索**
  - 支持 `.7z`、`.zip`、`.rar`、`.tar`、`.tar.gz` / `.tgz`、`.tar.xz` / `.txz`、`.tar.bz2` / `.tbz2`、`.gz`、`.bz2`、`.xz`、`.zst`、`.iso`、`.dmg`、`.cab`、`.wim`、`.arj`、`.lzh` 及分卷 `.001` 等格式浏览与解压。
  - 高密度目录树侧边栏 + 可排序多选文件表（名称 / 压缩后大小 / 原始大小 / 压缩率 / 修改日期 / 类型）、目录/平铺视图切换、实时 `⌘F` 搜索与面包屑导航。
- **Bandizip 标志性智能解压（Smart Auto-Extract）**
  - 自动分析顶层结构：单根文件夹直接解压避免双层套娃；多顶层项目或单文件自动以压缩包名新建子目录；解压弹窗内提供实时输出路径预览。
  - 内置 Zip Slip 路径穿越与危险软/硬链接安全校验。
- **极速预览与双击打开**
  - `Space` 空格键快速打开右侧预览抽屉（支持纯文本/代码等宽预览、图片居中预览与目录/属性摘要，受 16 MB 安全阈值保护）。
  - 双击压缩包内文件自动单文件解压至 `/tmp/myzip-open/...`（`0700` 隔离目录 + 符号/硬链接安全拦截）并调用 macOS 系统默认应用打开；双击文件夹进入目录。
- **多格式压缩与加密**
  - 支持创建 `.7z`、`.zip`、`.tar`、`.tar.gz`、`.tar.xz`、`.tar.bz2`，6 档压缩级别（0～9）、固实压缩、分卷压缩、默认排除 `.DS_Store` / `._*` / `__MACOSX`。
  - 支持 AES-256 加密与 `.7z` 文件头/文件名加密（`-mhe=on`）；支持 `.7z` / `.zip` / `.tar` 原地添加与删除条目，以及一键完整性测试（`⌘T`）。
- **原生 macOS 访达右键菜单扩展（`MyZip ▸`）**
  - 内置沙盒化 Finder Sync Extension（`MyZipFinderSync.appex`），在访达右键菜单提供带透明图标的「MyZip ▸」折叠子菜单，按选中类型动态展示压缩/解压操作。
  - 在「偏好设置 → 右键菜单」中支持可视化勾选自定义菜单项（实时生效无需重启访达）及一键「启用扩展 / 停用扩展」。
- **原生 macOS 体验**
  - 浅色 / 深色 / 跟随系统三套外观即时切换，统一标题栏与原生菜单栏，全窗口拖拽打开或打包，完整键盘快捷键：
    `⌘O` 打开 · `⌘N` 新建 · `⌘E` 智能解压 · `⇧⌘E` 解压到… · `⌘T` 测试 · `⌘F` 搜索 · `Space` 快速预览 · `⌘I` 属性 · `⌘,` 偏好设置 · `⌫` 返回上级。

---

## 环境要求

- **操作系统**：macOS 13.0+（Apple Silicon / `arm64`）
- **工具链**：Rust（`cargo` / `rustc`，支持 Rust 2024 edition）与 Xcode Command Line Tools（用于编译原生 `MyZipFinderSync.appex` 及 `codesign` / `sips` / `iconutil`）
- **说明**：项目启用了 `gpui_platform` 的 `runtime_shaders` 特性，构建无需额外下载 Xcode `MetalToolchain`。

---

## 快速开始

### 1. 拉取内置 7-Zip 二进制引擎（首次克隆后执行）

```bash
./scripts/fetch-7z.sh
```

脚本会从官方渠道下载 **7-Zip 26.06 (macOS arm64)**、校验 SHA256（对照 `vendor/7z/manifest.json`）并解压 `7zz` 到 `vendor/7z/7zz`。

### 2. 运行测试与静态检查

```bash
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

> **测试隔离提示**：QA 或实机脚本测试偏好设置时，请通过环境变量 `MYZIP_SETTINGS_PATH=/tmp/xxx/settings.json` 与 `MYZIP_FINDER_MENU_PATH=/tmp/xxx/finder_menu.json` 指向临时文件，避免改写真实用户配置 `~/Library/Application Support/MyZip/settings.json`。

### 3. 本地开发运行

```bash
cargo run -p myzip-app
# 或直接指定压缩包路径启动浏览：
cargo run -p myzip-app -- /path/to/archive.7z
```

### 4. 打包 Release `MyZip.app`

```bash
./scripts/package-app.sh --release
```

打包产物位于 `target/release/MyZip.app`，内嵌：
- `Contents/MacOS/myzip-app`（链接 `CoreText.framework`）
- `Contents/Resources/bin/7zz`（7-Zip 26.06 arm64）
- `Contents/Resources/MyZip.icns`
- `Contents/PlugIns/MyZipFinderSync.appex`（独立带 `com.apple.security.app-sandbox = true` 签名）

### 5. 安装至 `/Applications/MyZip.app` 并注册访达扩展

```bash
# 使用 ditto 拷贝以完整保留签名与权限
ditto target/release/MyZip.app /Applications/MyZip.app

# 注销工作区旧路径，将 LaunchServices 与 PlugInKit 唯一指向 /Applications/MyZip.app
LSREG="/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister"
pluginkit -r "$(pwd)/target/release/MyZip.app/Contents/PlugIns/MyZipFinderSync.appex" 2>/dev/null || true
"$LSREG" -u "$(pwd)/target/release/MyZip.app" 2>/dev/null || true

"$LSREG" -f /Applications/MyZip.app
pluginkit -a /Applications/MyZip.app/Contents/PlugIns/MyZipFinderSync.appex
pluginkit -e use -i com.myzip.app.FinderSync

# 将常用压缩格式（zip / 7z / rar / tar / gz / bz2 / xz / zst 等）设为 MyZip 默认打开程序
./scripts/set-default-handlers.sh
```

> 也可直接在启动后的 MyZip 内打开 **偏好设置（`⌘,`）→ 右键菜单** 一键启用/停用或跳转「系统设置 → 访达扩展」管理扩展。

---

## 仓库目录结构

```text
myzip/
├── Cargo.toml                      # Rust Workspace 配置（myzip-core + myzip-app）
├── Cargo.lock                      # 依赖版本锁文件
├── crates/
│   ├── myzip-core/                 # 压缩引擎封装、解析器、目录树、智能解压与安全校验
│   │   ├── src/                    # engine.rs / models.rs / parser.rs / tree.rs / security.rs / ops.rs
│   │   └── tests/                  # 真实 7zz 集成与安全回归测试
│   └── myzip-app/                  # GPUI 原生 macOS 客户端
│       └── src/
│           ├── main.rs             # 应用入口、CLI / on_open_urls / myzip:// 协议分发
│           ├── app.rs              # 控制器、异步任务调度、访达扩展与右键动作执行
│           ├── state.rs            # 应用状态、偏好持久化、Finder 菜单配置同步
│           ├── theme.rs            # Light / Dark / System 设计 Token 与布局常量
│           ├── icons.rs            # 内嵌 41 枚单色 SVG 与应用图标资源
│           ├── menus.rs            # macOS 原生菜单栏与全局/上下文快捷键
│           └── views/              # 欢迎页、浏览窗、侧边栏、文件表、预览抽屉与全套弹窗
├── finder-extension/               # 原生 macOS Finder Sync Extension (Objective-C)
│   ├── MyZipFinderSync.m
│   ├── Info.plist
│   ├── MyZipFinderSync.entitlements
│   └── build-extension.sh
├── assets/                         # 应用图标（SVG/PNG/ICNS）与 41 枚单色 SVG 图标
├── packaging/Info.plist            # MyZip.app Info.plist（UTI 关联 + myzip:// URL Scheme）
├── scripts/
│   ├── fetch-7z.sh                 # 官方 7-Zip 二进制拉取与 SHA256 校验脚本
│   └── package-app.sh              # Release/Debug .app 打包、内嵌扩展与签名脚本
├── vendor/7z/                      # 7-Zip 校验清单（manifest.json）与开源许可（License.txt）
└── docs/bandizip-mac-spec.md       # Bandizip macOS 视觉与交互设计规范
```

---

## 开源许可

- 本项目源码采用 **MIT License** 开源。
- 内置的 7-Zip (`7zz`) 引擎遵循其原始开源协议（GNU LGPL / BSD-3-Clause 等），完整许可条款见 [`vendor/7z/License.txt`](vendor/7z/License.txt)。
