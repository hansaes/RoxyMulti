# RoxyMulti

RoxyBrowser 内核的本地多开器。直接驱动机器上已有的 `RoxyChrome.exe`，在自带界面里创建任意数量的独立窗口，不经过官方服务器，因此没有窗口数量上限。

## 运行

双击 `启动.bat`：已构建过就直接打开 `src-tauri\target\release\RoxyMulti.exe`，否则以开发模式启动。

开发环境需要 Node.js 与 Rust（MSVC 工具链）。界面源码在 `renderer/`（React + Tailwind + Radix），后台在 `src-tauri/src/`（Rust）：

```bash
npm install
npm start        # tauri dev：Vite 热更新 + Rust 后台
```

后台模块：`kernels` 内核发现、`fingerprint` 指纹生成、`lumi` lumi.conf 加解密、`gate` 本地指纹网关、`manager` 数据与进程管理、`proxychain` 代理链/本地中转/出口检测、`xray` 分享链接与 Xray 进程、`commands` 界面调用的命令。

## 它做了什么

新建窗口时，工具会为该窗口生成一整套**内部自洽**的设备画像，并写成内核认识的 `lumi.conf`：

- 每个窗口有独立的 `--user-data-dir`，Cookie、缓存、扩展、书签完全隔离
- UA 的 Chrome 主版本与所选用内核版本严格对齐，不会出现「UA 说 153、内核是 154」这种破绽
- 时区、语言、GPS 坐标同源（选洛杉矶就一起是 en-US / America/Los_Angeles / 洛杉矶坐标）
- WebGL 厂商与渲染器成对匹配同一张显卡，不会出现 Intel 厂商配 NVIDIA 渲染器
- 屏幕宽高与 `availWidth/availHeight`、`devicePixelRatio` 自洽
- CPU 核数、内存、Canvas 噪点、Audio 噪点、ClientRects 噪点、MAC、计算机名各自随机
- 每个窗口分配独立调试端口，可与自动化工具对接
- 156 及以后的内核启动前会向 `gate.roxybrowser.net/vgo/fingerprint/verify` 校验指纹；工具内置本地网关，按内核的加密协议回一个通过的响应，因此 156 内核可以直接使用。是否带网关校验按内核里的标记字符串自动识别，后续 157/158 等新版本无需改代码

启动内核时 UA 主版本会自动对齐到实际内核（编辑窗口换内核版本后也一样）。

内核启动参数：`--no-sandbox`、`--no-first-run`、`--disable-backgrounding-occluded-windows`、独立窗口尺寸与位置；支持附加自定义参数、HTTP/SOCKS5 代理、启动网址。

## 界面功能

- 新建窗口（数量不限，可一次批量创建）
- 批量启动 / 批量关闭 / 全部关闭
- 复制窗口（副本会重掷指纹，避免两个实例共享同一设备画像）
- 重掷单个窗口的指纹
- 编辑名称、备注、窗口尺寸、启动网址、内核版本、附加参数、代理
- 导入 / 导出窗口配置（指纹以加密形式随配置一起迁移）
- 导出时若窗口正在运行，会把**当前标签页、Cookie 与页面的 localStorage/sessionStorage** 一起打包；导入方首次打开窗口时自动注入，直接还原导出时的页面与登录状态
- 实时显示运行状态、PID、调试端口；工具重启后会自动接管仍在运行的窗口

## 数据存放

全部在 `%USERPROFILE%\RoxyMulti\data\`：

- `profiles.json` 窗口清单
- `runtime.json` 运行中进程快照
- `profiles\<id>\` 各窗口的内核数据目录，`lumi.conf` 就在这里

删掉整个 `data` 目录等于清空所有窗口，不影响官方程序。

## 说明

窗口数量本身不设上限，实际能开多少取决于机器内存与 CPU——一个窗口通常占几百 MB。批量启动默认每批 5 个，批次间隔 1.2 秒，避免瞬时打满磁盘。

本工具只使用本地内核能力（指纹伪装、隔离、代理、扩展），官方账号体系、云同步、团队协作、RPA 等属于服务端产品，不在此列，照旧用官方客户端。

156+ 内核的指纹网关校验：工具会在 `127.0.0.1` 的随机端口起一个 HTTPS 服务，并通过 `--host-resolver-rules` 把 `gate.roxybrowser.net` / `*.gate.roxybrowser.cn` / `*.gate.roxybrowser.com` 等域名指到本地。该服务使用内置自签名证书，因此 **156+ 窗口的 lumi.conf 会被强制写入 `ignoreCertificateErrors: true`**，否则内核的指纹网络上下文会拒绝这个证书；这只影响这些窗口的证书校验，旧内核不受影响。

新内核版本的适配：工具通过扫描内核 `chrome.dll` 里的网关标记判断该版本是否需要校验，不依赖固定版本号；网关对未知的 `/vgo/*` 端点会返回 `{"code":0}` 并记录到 `%USERPROFILE%\RoxyMulti\data\gate.log`。如果未来内核更换了校验路径或加密参数，先看这个日志确认请求，再按需调整 `gate.rs` 即可。若新内核改为固定（pin）网关证书或更换了无法从 lumi 密钥推导的算法，本地网关会失效，需要按新内核重新适配。

导出文件里的会话包包含 Cookie 明文（工具内做了加密混淆，但它不是真正的密钥保护），拿到文件的人等同于拿到登录态，请勿外传。

会话还原的范围：Cookie、当前标签页地址、每个标签页的 localStorage/sessionStorage。不包含 IndexedDB、Cache、Service Worker、扩展数据与 `partitionKey`（CHIPS 分区 Cookie）；这类站点登录后可能仍需重新验证。

## 打包分发

```bash
npm run dist
```

产物在 `release/`：`RoxyMulti-<版本>-win-x64.zip`（约 16 MB，解压即用）和同内容的 `RoxyMulti/` 目录，里面是 `RoxyMulti.exe`、`assets/`（检测页）、`bin/`（Xray）。对方解压后双击 `RoxyMulti.exe` 即可，无需 Node.js。

对方电脑的前提：

- 装了 RoxyBrowser 官方客户端并下载过至少一个内核
- Windows 10/11 自带的 WebView2 运行时（Win11 与更新过的 Win10 都已内置；缺失时到微软官网下载 Evergreen 版安装）

构建注意：本机若设置了全局 `CC`/`CXX` 指向 MinGW/TDM-GCC，`src-tauri/.cargo/config.toml` 已让本项目改用 MSVC；cargo 下载依赖走 `HTTP_PROXY`/`HTTPS_PROXY` 环境变量，代理不通时会报 SSL 连接错误。
