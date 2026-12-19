# Netease Linux

网易云音乐 **Ubuntu Desktop** 客户端，基于 **Tauri v2**（Rust + WebKitGTK）。

> 当前状态：**Phase 5 体验完善与打包发布已完成**（可编译运行、已产出安装包）。在 Phase 2 真实接口、Phase 3 rodio 真实音频播放与 Phase 4 Ubuntu 桌面集成（MPRIS2、切歌通知、全局快捷键、缓存管理、网络代理）之上，新增私人 FM（播放 / 喜欢 / 不感兴趣 / 切歌）、歌曲红心 / 取消、歌单创建 / 编辑 / 删除 / 加歌 / 移歌、本地音乐扫描（`lofty` 读取标签与内嵌封面）与本地文件直接解码播放、`.deb` / `.AppImage` 打包配置、`.desktop` 启动器、音频文件关联与 `netease://` 协议关联。后续补强：封面 / 头像 URL 统一升级为 HTTPS（修复打包后 CSP 拦截导致列表缩略封面空白）；新增「外观与主题」，支持跟随主机 / GNOME 浅色 / 深色实时切换、手动浅色 / 深色模式，并内置 6 套开发者常用配色。

## 技术栈

| 模块 | 选型 |
|---|---|
| 桌面框架 | Tauri v2（`tray-icon` 托盘、`protocol-asset` 本地封面协议、`single-instance`、`window-state`、`opener`、`notification`、`global-shortcut`） |
| 前端 | React 19 + TypeScript + Vite + Tailwind CSS v4 + Zustand + TanStack Query + lucide-react |
| 协议层 | `src-tauri/src/ncm_api/`（Rust 原生 weapi/eapi/linuxapi，二维码登录、歌单/推荐/搜索/歌词/播放地址/私人 FM/红心/歌单管理） |
| 音频引擎 | `src-tauri/src/audio/`（rodio 0.23 = cpal 0.18 输出 + symphonia 解码；流式下载缓存、本地文件直接解码、异步加载管线、250ms 进度 ticker） |
| 本地音乐 | `lofty` 0.26 读取 MP3 / FLAC / M4A / MP4 / OGG / WAV 标签与内嵌封面（封面提取到 XDG 数据目录，经 `asset:` 协议展示） |
| 本地存储 | SQLite（`rusqlite` bundled）+ XDG 目录（`directories`）+ GNOME Keyring（`keyring`，不可用时回退 0600 文件） |
| 桌面集成 | MPRIS2（`mpris-server` 0.11 / zbus 6）、托盘（libayatana-appindicator3）、桌面歌词独立窗口、切歌通知（`notification`）、全局快捷键（`global-shortcut`） |

详细方案与参考资料：[docs/实现方案.md](docs/实现方案.md)

## 环境要求

- Ubuntu 22.04 / 24.04 / 26.04（Ubuntu Desktop，X11 或 Wayland）
- Node.js 20+ 与 npm
- Rust stable（[rustup.rs](https://rustup.rs)）
- 系统依赖：

```bash
sudo bash scripts/install-deps.sh
```

脚本内容即：

```bash
sudo apt-get install -y libwebkit2gtk-4.1-dev build-essential curl wget file \
  libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev \
  libasound2-dev libdbus-1-dev patchelf
```

> 如果 npm / crates.io 下载缓慢，可使用镜像：
> `npm install --registry=https://registry.npmmirror.com`；
> Cargo 可在 `~/.cargo/config.toml` 配置 `rsproxy` / `USTC` 稀疏索引镜像。

## 开发

```bash
npm install
npm run tauri dev      # 启动 Vite (1420) + Tauri 窗口
```

仅构建前端 / 仅检查 Rust：

```bash
npm run build
cd src-tauri && cargo check
```

Rust 单元测试、接口探针与真实播放探针：

```bash
cd src-tauri
cargo test --lib                    # 加解密 / Cookie / 歌词归一化 / JSON 映射 / 播放索引与音量单测
cargo run --example api_probe       # 真实请求：榜单、歌单、搜索、歌词、播放地址、二维码 unikey…
# 可选：连同 Keyring 写入→读取→清除一起验证（会临时写入并清除条目）
NCM_PROBE_KEYRING=1 cargo run --example api_probe
# 真实播放探针（需已登录）：播放地址 → 下载缓存 → rodio 解码输出 → 进度/Seek/暂停/曲末检测
# 以 5% 音量播放《孤勇者》数秒，首次会下载约 10MB 音频到 ~/.cache/netease-linux/audio/
cargo run --example audio_probe
# 代理链路探针：进程内启动最小 HTTP CONNECT / SOCKS5 本地代理，验证 API 经代理、非法地址拒绝与直连恢复
cargo run --example proxy_probe
# Phase 5 接口探针（需已登录，会创建临时歌单并清理、对一首 FM 歌曲标记不感兴趣）
# 验证私人 FM、喜欢/取消、歌单创建/编辑/加歌/移歌/删除
cargo run --example phase5_probe
# 本地扫描探针：读取指定目录下的音频标签与内嵌封面并输出结果
cargo run --example local_scan_probe -- ~/Music ~/.local/share/netease-linux/local_covers
```

MPRIS2 可用 `gdbus` / `busctl` / `playerctl` 检查（应用运行时）：

```bash
gdbus call --session --dest org.mpris.MediaPlayer2.netease-linux \
  --object-path /org/mpris/MediaPlayer2 \
  --method org.freedesktop.DBus.Properties.GetAll org.mpris.MediaPlayer2.Player
```

## 打包

```bash
npm run tauri build                 # 生成 .deb 与 .AppImage（见 src-tauri/target/release/bundle/）
npm run tauri build -- --bundles deb
npm run tauri build -- --bundles appimage
```

- `.deb` 产物：`src-tauri/target/release/bundle/deb/Netease Linux_0.1.0_amd64.deb`（约 5.2 MiB），可用 `sudo apt install "./src-tauri/target/release/bundle/deb/Netease Linux_0.1.0_amd64.deb"` 安装。
- `.AppImage` 产物：`src-tauri/target/release/bundle/appimage/Netease Linux_0.1.0_amd64.AppImage`（约 86.8 MiB），`chmod +x` 后可直接运行；无 FUSE 环境可用 `--appimage-extract-and-run`。
- `.desktop` 模板：[src-tauri/linux/netease-linux.desktop](src-tauri/linux/netease-linux.desktop)（`bundle.linux.deb.desktopTemplate`），包含 `Exec=netease-linux %U`、`Icon=netease-linux`、`StartupWMClass=netease-linux`、`Categories=AudioVideo;Audio;Music;`、中文 `Name[zh_CN]=网易云音乐`，并声明 `MimeType=audio/mpeg;audio/flac;audio/mp4;audio/ogg;audio/wav;x-scheme-handler/netease;`。
- 文件关联：`tauri.conf.json` 的 `bundle.fileAssociations` 声明 MP3 / FLAC / M4A+MP4 / OGG / WAV（`role: Editor`）；`netease://` 协议关联由自定义 `.desktop` 模板的 `MimeType` 注册。再次启动时由 `tauri-plugin-single-instance` 回调把参数交给已有实例；`desktop/deeplink.rs` 收集 `netease://...` 与存在的音频文件路径并推入 `AppState.pending_open`，同时发出 `deeplink://open` 事件，前端 `lib/deeplink.ts` 通过 `deeplink_take_pending` 取出并处理（支持 `netease://playlist/<id>`、`netease://song/<id>`、`netease://fm` 以及本地音频文件直接播放）。
- 图标：`bundle.icon` 已包含 32 / 64 / 128 / 128@2x / 512 等多尺寸 PNG，`.deb` 会安装到 `/usr/share/icons/hicolor/`。
- 本地封面：`app.security.assetProtocol` 启用并限定作用域为 `$DATA/netease-linux/local_covers/**`（`$DATA` 即 `~/.local/share`），前端通过 `convertFileSrc` 加载；清除封面缓存不会删除本地音乐封面。

## 目录结构

```text
├── assets/logo.svg               # 图标源文件（npx tauri icon assets/logo.svg -o src-tauri/icons）
├── docs/实现方案.md               # 完整实现方案与参考链接
├── scripts/install-deps.sh       # Ubuntu 系统依赖安装脚本
├── src/                          # 前端
│   ├── api/tauri.ts              # invoke / listen 强类型封装（播放器、设置、ncm_*、local_music_*、deeplink_*）
│   ├── stores/                   # player.ts、auth.ts、ui.ts、toast.ts、theme.ts（Zustand）
│   ├── lib/                      # format.ts、play.ts（歌曲/本地曲目 → 播放队列）、likes.ts（红心 query/mutation）、lyric.ts、deeplink.ts、theme.ts（主题与内置配色）
│   ├── components/               # Sidebar、PlayerBar、LoginModal、SongTable、PlaylistCard、AddToPlaylistDialog、Toaster、StateViews、PageHeader
│   ├── pages/                    # Discover / PrivateFm / Search / PlaylistDetail / LocalMusic / Settings / Lyrics
│   └── windows/desktop-lyrics/   # 桌面歌词独立窗口入口 (desktop-lyrics.html)
└── src-tauri/
    ├── tauri.conf.json           # 两个窗口 + CSP（图片允许 https:/http:）+ assetProtocol + fileAssociations + deb/appimage 配置
    ├── linux/netease-linux.desktop # .desktop 启动器模板（Exec %U、MimeType、中文名称）
    ├── capabilities/default.json # 能力权限
    ├── examples/api_probe.rs     # 真实接口连通性探针
    ├── examples/audio_probe.rs   # 真实播放链路探针（地址 → 缓存 → rodio 输出）
    ├── examples/proxy_probe.rs   # 代理链路探针（本地 HTTP CONNECT / SOCKS5 代理 → 真实 API）
    ├── examples/phase5_probe.rs  # Phase 5 接口探针（FM / 红心 / 歌单管理）
    ├── examples/local_scan_probe.rs # 本地音乐扫描探针（lofty 标签与封面）
    └── src/
        ├── lib.rs                # 插件注册、托盘、AppState（含 pending_open）、命令注册
        ├── local_music.rs        # 目录配置、递归扫描、lofty 读标签、封面提取与稳定 ID
        ├── commands/             # app_info、lyrics_toggle、player_*、settings_*、cache_*、proxy_set、ncm_*、local_music_*、deeplink_take_pending
        ├── audio/                # mod.rs 播放状态机与异步加载（含本地文件分支）、engine.rs、cache.rs
        ├── ncm_api/              # 协议层：crypto.rs、cookie.rs、auth.rs、models.rs、client.rs、proxy.rs
        ├── desktop/              # tray.rs、lyrics.rs、mpris.rs、notifications.rs、shortcuts.rs、deeplink.rs、会话类型检测
        └── storage/              # XDG 路径、music.db（settings / play_history）
```

## 已具备（Phase 5）

**体验完善与打包发布（Phase 5）**

- **私人 FM**（`PrivateFm.tsx`）：
  - 接口：weapi `/api/v1/radio/get` 返回旧版歌曲结构（`artists` / `album.picUrl` / `duration`），`ncm_api::models` 已兼容新旧两种歌曲 JSON；`/api/radio/trash/add` 标记「不感兴趣」（`alg: "RT"`）
  - 页面：渐变主卡片（封面、歌名、歌手 · 专辑、播放 / 暂停、喜欢 / 已喜欢、不感兴趣、下一首、添加到歌单）+ 「本次 FM 推荐」列表（点击任意首播放）；「换一批」主动刷新；一批播完后自动拉取下一批；不感兴趣会将该曲移出当前列表并自动切到下一批
  - 局限性：FM 自动续播仅在私人 FM 页面打开期间生效（离开页面后不会在后台自动续请求）
- **红心 / 取消喜欢**（`lib/likes.ts`）：
  - 接口：weapi `/api/song/like`（`alg: "itc"`, `trackId`, `like`）与 `/api/song/like/get`（`uid`）；`ncm_liked_ids` 拉取当前用户红心 ID 列表
  - 前端：TanStack Query 缓存 `["likedIds"]`，`useLikeSong` 乐观更新并失败回滚；歌曲列表（`SongTable`）与底部播放栏（`PlayerBar`）均有红心按钮，操作后自动刷新「我喜欢的音乐」与歌单详情，并弹出 toast 提示
- **歌单管理**（`PlaylistDetail.tsx`、`AddToPlaylistDialog.tsx`）：
  - 新建歌单：名称（最多 40 字符）+ 私密选项 → weapi `/api/playlist/create`
  - 编辑歌单：名称与简介 → `/api/playlist/update/name` + `/api/playlist/desc/update`（分别调用，兼容性最好）
  - 删除歌单：二次确认 → `/api/playlist/remove`（`ids`）；仅对本人创建的歌单显示编辑 / 删除 / 移除曲目操作
  - 添加 / 移除曲目：`/api/playlist/manipulate/tracks`（`op: add|del`、`pid`、`trackIds` 为 JSON 字符串数组、`imme: "true"`；返回 `code=512` 时自动加倍重试）；任意歌曲行可打开「添加到歌单」弹窗选择自己的歌单
- **本地音乐**（`src-tauri/src/local_music.rs`、`commands/local_music.rs`、`pages/LocalMusic.tsx`）：
  - 目录管理：默认 `~/Music`（若存在），可在本地音乐页添加 / 移除任意目录并持久化到 SQLite `settings.local_music_dirs`（支持 `~` 展开、去重）
  - 扫描：递归遍历目录（跳过隐藏文件/目录），支持 `.mp3/.flac/.m4a/.mp4/.ogg/.wav`；`lofty` 读取标题 / 歌手 / 专辑 / 时长与内嵌封面；标签缺失时回退为文件名、`未知歌手`、空专辑、时长 0；解析失败的文件记为警告并继续（最多列出 50 条）；封面写入 `~/.local/share/netease-linux/local_covers/local_<id>.<ext>`（同一封面不重复写盘）
  - 曲目 ID：路径的 FNV-1a 64 位哈希截断到 53 位（非 0），对 JS 安全且稳定
  - 播放：`audio::Track` 新增可选 `local_path`，加载管线优先检测本地文件是否存在并直接 `AudioEngine::load_file` 解码，不走网络 / 封面缓存；本地曲目不查询在线歌词
  - 页面：目录标签、扫描 / 重新扫描、关键词筛选（歌名 / 歌手 / 专辑 / 文件名）、列表点击播放（队列为当前筛选结果）、加载中与错误提示、toast 汇总
- **桌面关联与协议**（`desktop/deeplink.rs`、`commands/deeplink.rs`、`lib/deeplink.ts`）：
  - 单实例回调参数与首次启动 `argv` 均收集 `netease://...` 与已存在的音频文件路径，写入 `AppState.pending_open` 并发出 `deeplink://open`；前端挂载时与收到事件时调用 `deeplink_take_pending` 处理
  - 支持：`netease://playlist/<id>`、`netease://song/<id>`、`netease://fm`（以及 `radio` 别名）、本地音频文件（读取标签后立即播放）
- **外观与主题**（`lib/theme.ts`、`stores/theme.ts`、`index.css`、`pages/Settings.tsx`）：
  - 明暗模式：`跟随系统`（默认）/ `浅色` / `深色`；跟随系统时同时监听 Tauri 窗口主题事件（Linux 下 tao 通过 XDG Portal `org.freedesktop.appearance color-scheme` 感知主机切换并同步 GTK `gtk-application-prefer-dark-theme`）与 `matchMedia("(prefers-color-scheme: dark)")` 兜底，主机切换浅色 / 深色时界面实时更新
  - 内置配色：网易云红（默认）、GitHub、One Dark、Dracula、Nord、Solarized，每套配色各含浅色 / 深色两组 CSS 变量（`html[data-theme][data-scheme]`），`@theme inline` 映射为 Tailwind 语义色；发现页 Hero 与歌单封面占位渐变改用 `accent / accent-deep` 变量，不再硬编码玫瑰色
  - 持久化：SQLite `settings.theme_mode` / `settings.theme_palette`，同时写入 `localStorage` 镜像（`netease-linux.theme.*`），`bootstrapTheme()` 在 React 挂载前套用，避免启动闪烁；桌面歌词窗口入口同样先套用镜像主题
  - 设置页新增「外观与主题」卡片：明暗模式分段按钮（显示当前系统 / 生效明暗）、6 套配色的浅色 + 深色迷你界面缩略预览与选中态
- **封面不显示修复**（`ncm_api/client.rs::cover_url`、`src-tauri/tauri.conf.json`）：
  - 现象：安装后的 `.deb` 在「每日推荐」等列表里歌曲缩略封面为空白
  - 原因：网易云接口返回的封面 / 头像地址多为 `http://p*.music.126.net/...`，生产 CSP 的 `img-src` 未包含 `http:`，被 WebView 拦截（开发代理与 Mock 使用 `data:` SVG 未暴露该问题）
  - 修复：`cover_url()` 统一将 `http://` 与协议相对 `//` 地址升级为 `https://`（CDN 支持 HTTPS，实测返回 200 image/jpg），保留已有 query 并继续追加 `param={size}y{size}`；CSP `img-src` 同时加入 `http:` 以兼容头像等未经过 `cover_url` 的地址
- **打包与发布**：
  - `.deb` 实测产物：`src-tauri/target/release/bundle/deb/Netease Linux_0.1.0_amd64.deb`（约 5.2 MiB），包含 `/usr/bin/netease-linux`、`/usr/share/applications/Netease Linux.desktop`、`/usr/share/icons/hicolor/{32x32,64x64,128x128,256x256@2,512x512}/apps/netease-linux.png` 与 asset 协议所需 `libgsttauriasset.so`；`desktop-file-validate` 通过；`update-desktop-database` 生成的 `mimeinfo.cache` 正确登记 5 种音频 MIME 与 `x-scheme-handler/netease`
  - `.AppImage` 实测产物：`src-tauri/target/release/bundle/appimage/Netease Linux_0.1.0_amd64.AppImage`（约 86.8 MiB）；`--appimage-extract` 校验内部包含 `usr/bin/netease-linux`、`AppRun`、`apprun-hooks/linuxdeploy-plugin-gtk.sh`、`Netease Linux.desktop`（`desktop-file-validate` 通过）及 GTK / GStreamer 依赖库；`APPIMAGE_EXTRACT_AND_RUN=1` 冒烟启动成功（MPRIS2 服务注册、全局快捷键注册，运行 8 秒后由测试超时结束）。首次打包需联网下载 AppImage 工具链（`AppRun-x86_64`、`linuxdeploy-07333c6-x86_64`、`linuxdeploy-plugin-appimage` 缓存在 `~/.cache/tauri/`），`appimagetool` 还需下载 `runtime-x86_64`；本次构建中曾因网络中断失败一次，重试后成功。
- **测试与验证**：
  - `cargo test --lib` 32 项通过（新增歌单 creator 映射 / 旧版 FM 歌曲映射 / 歌单名校验 / 本地目录规范化与 `~` 展开 / 扩展名与封面格式识别 / 路径 ID 稳定性 / 不存在的目录报错 / 深链参数解析 / 封面 URL 升级 HTTPS）
  - 主题：浏览器 + Mock Tauri（模拟 `plugin:window|theme`、`tauri://theme-changed` 与 `matchMedia`）验证跟随系统时主机浅色 ↔ 深色实时切换、手动浅色 / 深色不被主机切换覆盖、6 套配色即时生效并写入 `settings_set` / localStorage、刷新后从镜像恢复无闪烁、发现页与设置页在浅色 / 深色与多套配色下渲染正常
  - 真实接口探针 `cargo run --example phase5_probe`：`personal_fm` 返回 3 首；`liked_ids` 读取 → 对 FM 曲目 like → 验证出现 → unlike → 验证消失；创建歌单 → 改名 / 改简介 → 加歌 → 校验曲目数 → 移歌 → 删除 → 校验歌单消失；`fm_trash` 返回成功（探针退出前恢复状态，`failures=0`）
  - 本地扫描探针 `local_scan_probe`：对生成的带标签 MP3 / WAV / 损坏 MP3 夹具验证标签、时长、PNG 封面提取、回退标题与警告、隐藏文件与非音频文件忽略、`read_files` 按路径读取
  - 本地播放：通过音频引擎探针验证 MP3 与 WAV 本地文件经 `load_file` 真实解码输出，播放位置随真实时间推进
  - 前端：`npm run build`（`tsc --noEmit && vite build`）通过；浏览器 + Mock Tauri（含事件监听与 `convertFileSrc`）验证私人 FM 播放 / 喜欢 / 不感兴趣 / 下一首 / 添加到歌单、列表与播放栏红心、歌单新建 / 编辑 / 删除 / 移除曲目、本地音乐目录增删 / 扫描 / 筛选 / 播放、`netease://` 与本地文件深链处理、toast 提示

## 已具备（Phase 4）

**桌面集成与系统设置（Phase 4）**

- **MPRIS2 D-Bus 服务**（`desktop/mpris.rs`）：注册 `org.mpris.MediaPlayer2.netease-linux`，实现 Root + Player 接口：
  - 属性：`PlaybackStatus`、`Metadata`（`xesam:title/artist/album/artUrl`、`mpris:length`、`mpris:trackid`）、`Position`、`Volume`、`LoopStatus`、`Shuffle`、`CanGoNext/Previous` 等；状态变化由 `audio::emit` 经无界通道投递到专用 MPRIS 线程（`mpris_server::Player` 为 `!Send`，运行在独立线程的 current-thread tokio runtime + `LocalSet`）
  - 外部控制：`Play / Pause / PlayPause / Stop / Next / Previous / Seek / SetPosition / LoopStatus / Shuffle / Volume / Raise / Quit` 直接进入同一播放状态机；大跨度位置变化触发 `Seeked` 信号
  - 实测（应用运行 + `gdbus`）：服务成功注册；`GetAll` Root/Player 属性正确；通过 D-Bus 设置 `LoopStatus=Playlist`、`Shuffle=true`、`Volume=0.42` 后经状态机回写到属性；`PlayPause/Play/Pause/Next/Previous/Stop` 调用无错误
- **切歌桌面通知**（`desktop/notifications.rs`）：`finish_loaded` 在曲目真正开始播放后通过 `tauri-plugin-notification` 发送「歌名 / 歌手 · 专辑」通知；同曲单曲循环不重复弹；设置页可开关（`settings.notifications_enabled`，默认开启）
- **全局快捷键**（`desktop/shortcuts.rs`）：媒体键 `MediaPlayPause / MediaTrackNext / MediaTrackPrevious / MediaStop`，以及备用组合键 `Ctrl+Alt+Space`（播放/暂停）、`Ctrl+Alt+←/→`（上/下一首）、`Ctrl+Alt+L`（桌面歌词）；注册失败仅记录日志不影响运行（当前环境实测 8 个中 7 个注册成功）
- **缓存管理**（`commands/cache.rs` + `audio/cache.rs`）：`cache_stats` 统计音频 / 封面缓存大小与文件数；`cache_clear(kind: audio|cover|all)` 清理；`audio/cache.rs::enforce_limit` 在新下载后按 `settings.cache_limit_mb`（默认 1024 MB，0 = 不限制）按最旧 mtime 删除至上限约 80%，跳过 `.part`
- **网络代理**（`ncm_api/proxy.rs` + `commands/proxy.rs`）：支持 `http://` / `https://` / `socks5://` / `socks5h://`，校验 scheme / 主机 / 端口后同时重建 `NcmClient` 与 `AudioCache` 的 reqwest 客户端并持久化 `settings.proxy_url`，启动时自动恢复；实测 `cargo run --example proxy_probe` 经本地 HTTP CONNECT 与 SOCKS5 代理访问真实 `toplist` 成功，清除代理后直连成功且代理无新增流量，非法地址被拒绝
- **设置页**：新增「桌面集成」（桌面歌词、切歌通知开关、MPRIS2 状态、快捷键说明、托盘最小化）、「缓存管理」（占用统计、清理按钮、上限选择）、「网络代理」（当前状态、地址输入、保存/清除、错误提示）卡片；开发状态更新为 Phase 4
- 测试：`cargo test --lib` 21 项通过（新增 MPRIS 状态映射 / 艺人拆分 / TrackId 校验、缓存上限回收与统计清理、代理校验与客户端构建）；`cargo check --all-targets` / `cargo build` / `npm run build` 通过；设置页通过浏览器 + Mock Tauri invoke 验证代理非法/保存/清除、缓存清理与上限切换、通知开关

## 已具备（Phase 3）

**音频引擎与播放（Phase 3）**

- `audio/engine.rs`：rodio 0.23（cpal 0.18 输出 + symphonia 解码），启动时于主线程打开系统默认输出设备（`DeviceSinkBuilder::open_default_sink`，失败时降级为可读错误信息）；逐曲创建 `Player`，支持播放 / 暂停、Seek、音量、进度读取与曲末检测
- `audio/cache.rs`：按播放地址流式下载音频到 `~/.cache/netease-linux/audio/{songId}_{level}.{ext}`（`.part` 临时文件 + 原子重命名、HTTP 状态 / Content-Type / 大小校验）；命中本地缓存时不再请求播放地址，离线也能重播已缓存曲目
- `audio/mod.rs`：异步加载管线（解析播放地址 → 下载 / 命中缓存 → 解码播放）与单调递增的 `load_seq` 取消机制，快速连续切歌不会出现旧曲目覆盖新曲目；后台 ticker 每 250ms 读取真实播放位置并处理曲末（停止 / 单曲循环 / 列表循环 / 随机下一首）
- 播放命令全部作用于真实音频：`player_toggle_play`、`player_next`、`player_prev`（播放超过 3 秒回本曲开头）、`player_play_queue`、`player_seek`、`player_set_volume`、`player_toggle_shuffle`、`player_cycle_repeat`；`PlayerState` 新增 `error` 字段用于展示友好错误（如无版权曲目 `code=404` →「暂无播放权限（可能需要 VIP 或已下架）」）
- 音质切换：设置页选择 `standard / higher / exhigh / lossless`（默认 `exhigh` 320k MP3），持久化到 SQLite `settings.audio_level`，对下一首生效
- 前端：播放栏展示缓冲中 / 播放失败错误、拖动进度条松手后 Seek、点击曲目信息或「歌词」按钮进入沉浸歌词页；歌词页解析 LRC + 翻译（`src/lib/lyric.ts`），按真实进度逐行高亮并自动居中滚动，点击任意行跳转播放；桌面歌词窗口同步当前歌词行、翻译与下一行预告
- 真实播放验证（`cargo run --example audio_probe`，已登录）：`song_url(孤勇者, exhigh)` 返回 320k MP3 地址（10.2MB，weapi 回退）；下载缓存命中（第二次 0ms）；输出设备打开为 48kHz 立体声 F32；解码总时长 256s；播放进度按真实时间推进；Seek / 暂停 / 恢复 / 曲末 `is_finished` 全部通过；《晴天》返回友好 404 提示

**协议层 `ncm_api`（Phase 2）**

- `weapi`（AES-128-CBC ×2 + 文本 RSA）、`eapi`（MD5 签名 + AES-128-ECB）、`linuxapi`（AES-128-ECB），含往返单元测试
- 请求封装：设备 Cookie 注入、`Set-Cookie` 合并、错误码归一化（`NcmError`）
- 登录态：二维码 unikey 生成 + 轮询（800 过期 / 801 等待 / 802 待确认 / 803 成功），`/api/nuser/account/get` 校验，退出登录
- 凭据存储：GNOME Keyring（Secret Service）优先；不可用时回退 `~/.config/netease-linux/session.cookie`（0600）；仅在 `MUSIC_U` 存在时写入
- 接口：排行榜 `toplist`、歌单详情（`v6/playlist/detail` + 分片 `v3/song/detail`，默认最多 500 首）、用户歌单、每日推荐、云搜索（分页）、歌词（LRC + 翻译 + 逐字 yrc）、播放地址（`v1` + `encodeType=flac`，`-460` 自动回退 weapi；无 URL 时映射为带中文说明的 `NcmError::Api`）
- Tauri 异步命令：`ncm_session_info`、`ncm_login_qr_start`、`ncm_login_qr_check`、`ncm_logout`、`ncm_user_playlists`、`ncm_playlist_detail`、`ncm_recommend_songs`、`ncm_toplist`、`ncm_search`、`ncm_lyric`、`ncm_song_url`

**前端**

- 发现页：官方排行榜卡片（点击进入详情）、每日推荐列表（播放全部 / 点击任意歌曲播放）
- 歌单页：我的歌单网格（登录后）、歌单/榜单详情（播放全部、随机播放、曲目表）
- 搜索页：真实搜索 + 分页（每页 30 首）
- 扫码登录弹窗（`qrcode.react` 渲染二维码，2 秒轮询，成功后自动刷新账号与歌单）
- 侧边栏账号区（头像 / 昵称 / VIP 标识 / 退出登录）、「我喜欢的音乐」直达红心歌单；未登录时引导扫码
- 设置页账号卡片（UID、VIP、凭据存储方式：Keyring / 文件）
- 点击歌曲列表即通过 `player_play_queue` 以真实曲目元数据替换队列并开始真实播放

**基础框架（Phase 1）**

- 三栏布局：侧边导航 / 内容区 / 底部播放栏，跟随系统深色/浅色主题
- 播放栏：播放/暂停、上一首/下一首、进度拖动、音量、随机、列表循环/单曲循环（Rust 状态机 + `player://state` 事件，Phase 3 起由真实音频引擎驱动）
- 系统托盘菜单：显示/隐藏主窗口、播放/暂停、上一首、下一首、桌面歌词、退出
- 主窗口关闭 → 隐藏到托盘；托盘「退出」真正退出；单实例唤起
- 窗口尺寸/位置记忆（`tauri-plugin-window-state`，不跟踪歌词窗口）
- 桌面歌词独立透明置顶窗口（可拖动；Wayland 下不做鼠标穿透；Phase 3 起跟随播放进度同步歌词）
- 本地 SQLite 初始化（`~/.local/share/netease-linux/music.db`）、XDG 缓存目录 `audio/`、`cover/`
- 设置页展示应用信息、会话类型（Wayland/X11）、XDG 目录

### 已知限制（Phase 3 验证结论）

- **播放地址与音质**：`/api/song/enhance/player/url/v1` 在本机出口 IP 下走 eapi 会触发风控 `-460`，`song_url()` 自动回退 weapi（参数需带 `encodeType: "flac"`，否则 HTTP 400）；登录后 weapi 可返回真实地址：`standard` → 128k MP3、`higher` → 192k MP3、`exhigh` → 320k MP3、`lossless` → FLAC。无版权 / 非 VIP 曲目返回 `data[0].code=404` 且无 URL，已映射为中文错误提示（不会崩溃）。
- **播放方式**：当前为「下载完成（或命中缓存）后解码播放」，未做边下边播 / 预取下一首 / 淡入淡出无缝切歌，切歌时可能有短暂停顿；缓存上限回收已按最旧 mtime 实现（`cache_limit_mb`），但未做纯 LRU 访问计数。
- **歌词**：解析并高亮标准 LRC 行与翻译（tlyric），尚未使用逐字 yrc 做逐字高亮；无歌词时显示「纯音乐 / 暂无歌词」。
- **歌词来源**：新版 `/api/song/lyric/v1` 的 `lrc.lyric` 已改为逐行 JSON 格式且部分歌曲仅含制作信息，故经典 LRC 取自 `/api/song/lyric`，`yrc` 取自 v1，缺失时自动做格式归一化。
- **搜索排序**：由服务端决定（本机实测「周杰伦 晴天」首位为翻唱版本，各加密方式与接口组合结果一致）。
- **设备指纹**：`deviceId` / `WNMCID` / `_ntes_nuid` 每次启动随机生成（未持久化）；后续可持久化到 SQLite 以保持设备指纹一致。
- **无输出设备 / 无声**：输出设备打开失败时，播放状态进入 Error 并在播放栏显示「音频输出设备不可用」；若系统静音或默认设备错误，请在设置中检查系统输出设备。

### 已知限制（Phase 5 验证结论）

- **私人 FM**：自动续播依赖私人 FM 页面挂载；`不感兴趣` 为不可撤销的服务端记录（探针中已实际消耗一首 FM 推荐）。
- **创建歌单返回值**：`/api/playlist/create` 返回的 `playlist` 可能缺少 `creator.userId`，`NcmClient::create_playlist` 会用当前登录用户补齐 `creator_id`；列表仍以重新拉取的 `ncm_user_playlists` 为准。
- **歌单编辑**：名称与简介分别调用 `/api/playlist/update/name`、`/api/playlist/desc/update`（批量接口在此环境返回 404，未采用）；暂不支持编辑标签、封面与隐私状态。
- **本地音乐**：不写入 SQLite 曲库，每次进入页面或点击扫描时重新扫描；不支持 CUE 分轨、歌词文件（.lrc）与专辑艺术家细分；内嵌封面提取后会保留在 `~/.local/share/netease-linux/local_covers/`（无自动清理）；本地播放依赖 rodio 支持的格式（MP3 / FLAC / M4A/MP4 / OGG / WAV），损坏文件以警告跳过。
- **深链**：`netease://` 仅处理 playlist / song / fm 三种目标，未接入官方客户端全部协议参数；依赖 `.desktop` 中的 `x-scheme-handler/netease` 注册（由桌面环境加载 `.desktop` 后生效），`.AppImage` 不自动注册 MIME / 协议关联。
- **.AppImage**：运行依赖系统 FUSE（无 FUSE 环境可用 `--appimage-extract-and-run`）；不自动注册文件关联、协议关联与桌面图标，需要这些集成时请使用 `.deb`。产物约 86.8 MiB（内含 GTK / GStreamer 依赖库）。

## 路线图

- **Phase 4**（已完成，2026-12-19）：MPRIS2（D-Bus 媒体卡片/锁屏/媒体键）、切歌通知、全局快捷键、代理设置、缓存管理
- **Phase 5**（已完成，2026-12-19）：私人 FM、红心、歌单管理、本地音乐扫描（lofty）、`.deb` / `.AppImage` 打包配置与桌面关联
- **Phase 5 补强**（2026-12-19）：封面 URL 升级 HTTPS 与 CSP 放行修复缩略封面空白；外观与主题（跟随系统实时明暗切换 + 手动模式 + 6 套内置开发者配色）
- **后续可拓展**：评论、专辑 / 歌手详情、MV 播放、用户主页；听歌识曲、均衡器与更丰富的桌面歌词样式；本地曲库持久化与增量扫描；边下边播与预取

## Linux 桌面注意事项

- **托盘**：Tauri 在 Linux 上不触发托盘点击事件，左键点击只会弹出菜单（因此采用菜单优先设计）；GNOME 需要安装 *AppIndicator and KStatusNotifierItem Support* 扩展才能显示托盘图标。
- **MPRIS2**：总线名 `org.mpris.MediaPlayer2.netease-linux`，对象路径 `/org/mpris/MediaPlayer2`；GNOME 顶栏媒体卡片、锁屏控制与 `playerctl` 均通过它工作。
- **全局快捷键**：`tauri-plugin-global-shortcut` 在 Linux 上基于 X11 grab；Wayland 原生会话中组合键可能被合成器拦截或无法注册，但媒体键通常由桌面环境通过 MPRIS2 转发，仍可控制播放。当前环境（X11/XWayland）实测 `MediaPlayPause` 因 global-hotkey 的 scancode 映射报 `Unknown scancode`，其余 3 个媒体键与 4 个 `Ctrl+Alt` 组合键注册成功。
- **Wayland**：桌面歌词为可拖动、不穿透的悬浮窗；X11 下可扩展为鼠标穿透。
- **图标**：`assets/logo.svg` 为占位图标，可自行替换后重新生成。

## 免责声明

本项目仅供个人学习与研究使用，与网易云音乐官方无关；不提供绕过会员/版权的功能，不内置灰歌解锁或共享账号。请遵守相关服务条款与法律。
