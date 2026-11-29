# MXU Web

`mxu-only-web` 是 Linux 浏览器服务分支。GitHub Actions 构建 React 静态资源和独立 Rust 二进制，并发布 x86_64、aarch64 两种构建产物。二进制内含前端，默认监听 `127.0.0.1:63180`。适用于无 X11、Wayland 和 WebKitGTK 的环境。

将产物中的 `mxu` 放在已有的 PI 项目安装根目录，确保同级包含 `interface.json` 及匹配架构的 `maafw/`。安装和运行 Agent 时保留项目原有相对路径。运行 `chmod +x mxu` 和 `./mxu`，在浏览器访问 `http://127.0.0.1:63180`。远程开发通过 SSH 转发该端口。部署配置中的 `settings.webServerPort` 可调整监听端口。

Axum 直接持有 PI 配置、MaaFramework 运行状态以及 WebSocket 广播器。桌面通知和进程提权在此模式不可用。服务面向本地受信任用户，浏览器使用同源 API。
