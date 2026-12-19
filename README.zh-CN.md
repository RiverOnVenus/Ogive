# Ogive

[English](README.md) | [简体中文](README.zh-CN.md)

面向 Arch Linux（`pacman`）的高性能只读依赖图、磁盘占用归因与卸载模拟工具。

Ogive 使用 Rust 并行直接解析 `/var/lib/pacman`，在后端预计算多种体积指标与图布局，并通过嵌入单个二进制的 WebGL 前端（`Sigma.js` v3 + `Graphology` + Preact）流畅渲染数千个软件包。

## 快速开始

```bash
pnpm --dir web install
pnpm --dir web build
cargo build --release --locked

# 启动本地 WebGL 可视化界面（对 /var/lib/pacman 只读）
./target/release/ogive serve --open

# 终端查询
./target/release/ogive size --by exclusive --top 20
./target/release/ogive why glibc
./target/release/ogive orphans
./target/release/ogive whatif firefox

# 单文件离线 HTML 报告
./target/release/ogive export -o ogive-report.html
```

## 探索卸载影响

按 `/` 搜索，使用方向键和 Enter 选择软件包。选择 **1 hop** 或 **2 hops** 查看它的依赖与被依赖项。双击节点可将直接邻域居中显示。按 Escape 返回全局视图。**View** 菜单控制节点大小、配色、布局与过滤条件。

选择 **Repository clusters** 或 **Package groups** 可按来源或软件包组比较软件包。可按软件包组或拓扑层级过滤，也可在详情面板中使用 **Hide node** 暂时隐藏某个软件包。**View** 可恢复单个节点或全部隐藏项。这些控件只影响绘制结果。

悬停到软件包上可将其固定，选中软件包会以脉冲圆环固定它，同时附近节点继续移动。标记沿直接连线从被依赖方移动到依赖方。缩放控件旁的播放按钮用于在会话间保留动画开关状态。Ogive 同时遵循系统的减少动态效果偏好。

打开 **View → Virtual dependencies**，搜索需求名称并查看满足版本约束的已安装提供者。选择任一侧的软件包可查看详情。

在排行榜中选择 **+** 或按住 Shift 点击节点可开始模拟。在 **Kept by** 下展开某个软件包，可查看一并移除它能额外释放多少空间。例如在仓库目录运行 `ogive --no-sync --dbpath tests/fixtures/basic serve --open`，选择 `app-a` 可回收 12 KiB。再加入 `meta-pkg` 会释放 `lib-shared`，估算值变为 16 KiB。

估算值累加已安装软件包的体积。复制命令前请检查受影响的应用程序。默认命令保留 pacman 的备份行为。仅在需要 `-n` 时启用 **Skip configuration backups** 或传入 `whatif --nosave`。Ogive 不会执行该命令。

## x86_64 分发

安装锁定的前端依赖后运行 `bash scripts/package-release.sh`。脚本构建内嵌前端的二进制，更新 `packaging/ogive-bin/PKGBUILD` 中的版本与校验和，并在 `target/dist` 下生成压缩包、SHA-256 校验文件与 `ogive-bin` 元数据。校验并构建本地 Arch 软件包，不进行安装。

```bash
cd target/dist
sha256sum -c ogive-*-linux.tar.gz.sha256
cp ogive-*-linux.tar.gz ogive-bin/
cd ogive-bin
makepkg --clean
```

正式 `PKGBUILD` 与 `.SRCINFO` 位于 `packaging/ogive-bin`。推送与 Cargo 版本对应的 `v` 开头标签时，CI 运行检查并创建草稿发布。`*-aur.tar.gz` 压缩包包含指向该发布的 `PKGBUILD` 与 `.SRCINFO`。请先发布二进制压缩包，再将元数据提交到 AUR。

## 主要功能

- **零 FFI 纯 Rust 解析器：** 直接读取 `/var/lib/pacman/local/*/desc`、`/etc/pacman.conf` 与多种格式的 `/var/lib/pacman/sync/*.db`（`gzip`、`zstd`、`xz`、未压缩 `tar`），不链接 `libalpm.so`。
- **多指标体积归因：** 计算 `isize`（已安装体积）、`csize`（`-Rc` 级联）、`cssize`（`-Rcs` 递归回收）、`exclusive_size`（`-Rs` 独占体积）与 `shared_apportioned_size`。
- **后端预计算布局：** 服务器计算层级、力导向、仓库与软件包组布局坐标。浏览器只执行过渡动画，不运行物理模拟。
- **卸载模拟器：** 预览共享阻塞项、备选提供者、每次选择带来的额外空间与建议的 `pacman` 命令。
- **CLI 与离线 HTML 导出：** 在终端查看体积排行、显式安装包追踪路径（`why`）与卸载模拟结果，或为无图形界面的服务器导出自包含 HTML 报告。

## 文档

完整文档索引见 [docs/README.md](docs/README.md)：

- [系统架构](docs/architecture.md)
- [子系统参考](docs/subsystems/README.md)
- [CLI 与 API 参考](docs/reference/cli-and-api.md)

## 许可证

基于 [GNU General Public License v3.0 or later](LICENSE)（`GPL-3.0-or-later`）许可。
