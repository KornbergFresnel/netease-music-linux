# 网易云音乐 · Ubuntu 桌面客户端

一款为 Ubuntu Desktop 打造的网易云音乐第三方桌面客户端：原生窗口与系统托盘、实时逐行歌词与桌面歌词悬浮窗、桌面媒体控制与全局快捷键，支持在线畅听、歌单管理与本地音乐播放。

## 界面预览

| 发现音乐 | 每日推荐 |
| --- | --- |
| ![发现音乐](docs/screenshots/discover.png) | ![每日推荐](docs/screenshots/daily-recommend.png) |
| 私人 FM | 沉浸歌词 |
| ![私人 FM](docs/screenshots/private-fm.png) | ![沉浸歌词](docs/screenshots/lyrics.png) |
| 歌单详情 | 外观与主题 |
| ![歌单详情](docs/screenshots/playlist.png) | ![外观与主题](docs/screenshots/theme.png) |
| 桌面歌词悬浮窗 | |
| ![桌面歌词悬浮窗](docs/screenshots/desktop-lyrics-toolbar.png) | |

## 功能

### 在线音乐
- **发现音乐**：每日推荐歌曲、官方排行榜（飙升榜、新歌榜、原创榜、热歌榜）与常用功能入口
- **私人 FM**：无限播放个性化推荐，支持喜欢 / 不感兴趣 / 下一首 / 换一批，一批播完自动续播
- **搜索**：按歌名、歌手或专辑搜索曲库
- **歌单详情**：查看歌单信息与完整曲目，一键播放全部或随机播放

### 账号与歌单
- **扫码登录**：使用网易云音乐 App 扫码登录，登录态保存在系统钥匙串中
- **我的歌单**：查看创建和收藏的歌单，以及「我喜欢的音乐」
- **红心**：歌曲列表与播放栏均可一键喜欢 / 取消喜欢
- **歌单管理**：新建、编辑（名称与简介）、删除歌单，向自己的歌单添加或移除歌曲

### 播放与歌词
- **完整播放控制**：播放 / 暂停、上一首 / 下一首、拖动进度、音量、随机播放、单曲循环 / 列表循环
- **歌曲渐入渐出**：切歌时新旧曲目交叉淡化，暂停 / 继续播放与列表结尾平滑淡入淡出；可在设置中调整时长（关闭 / 0.5–3 秒）
- **预加载后续歌曲**：播放当前曲目时后台提前下载队列中接下来的 2 首歌曲，切歌时无需等待；可在设置中关闭
- **音质选择**：标准 / 较高 / 极高 / 无损，无版权或非 VIP 曲目自动降级
- **本地缓存**：播放过的歌曲自动缓存，再次播放无需重新下载；可设置缓存上限并清理缓存
- **网络代理**：支持 HTTP / HTTPS / SOCKS5 代理
- **沉浸歌词页**：随播放进度逐行高亮，支持翻译与点击歌词跳转
- **桌面歌词**：独立透明悬浮窗，默认始终置顶、不被其他窗口遮挡；可拖动，与播放进度实时同步；鼠标靠近歌词时右上角显示工具栏（移开后自动隐藏），可切换始终置顶、调节不透明度（20%–100%）或隐藏

### 本地音乐
- 添加任意本地目录，扫描并播放 MP3 / FLAC / M4A / MP4 / OGG / WAV
- 自动读取标题、歌手、专辑、时长与内嵌封面，支持关键词筛选
- 本地文件直接解码播放，无需联网

### 桌面集成
- **系统托盘**：显示 / 隐藏主窗口、播放控制、桌面歌词与退出；关闭主窗口时最小化到托盘
- **桌面媒体控制**：支持 GNOME 顶栏媒体卡片、锁屏控制与媒体键（兼容 `playerctl` 等工具）
- **切歌通知**：切歌时弹出系统通知，可在设置中关闭
- **全局快捷键**：媒体键（播放 / 暂停、上一首、下一首、停止）以及 `Ctrl+Alt+Space`、`Ctrl+Alt+←`、`Ctrl+Alt+→`、`Ctrl+Alt+L`（桌面歌词）

### 外观与主题
- **明暗模式**：跟随系统（随主机 / GNOME 的浅色、深色外观实时切换）、浅色、深色
- **内置配色**：网易云红、GitHub、One Dark、Dracula、Nord、Solarized，每套均包含浅色与深色样式

### 文件与协议关联
- 音频文件关联：在文件管理器中双击音频文件即可用本应用打开播放
- `netease://` 协议：支持 `netease://playlist/<id>`、`netease://song/<id>`、`netease://fm`（`.deb` 安装后生效）

## 安装

### 系统要求

- Ubuntu 22.04 / 24.04 / 26.04（X11 或 Wayland，x86_64）
- GNOME 桌面如需显示托盘图标，请安装 *AppIndicator and KStatusNotifierItem Support* 扩展

### 使用 .deb 安装（推荐）

从源码构建后（或获取到 `.deb` 安装包后）执行：

```bash
sudo apt install "./src-tauri/target/release/bundle/deb/Netease Linux_0.3.1_amd64.deb"
```

安装完成后可在应用菜单中找到「网易云音乐」，同时会注册桌面启动器、图标、音频文件关联与 `netease://` 协议关联。卸载：

```bash
sudo apt remove netease-linux
```

### 使用 AppImage

```bash
chmod +x "Netease Linux_0.3.1_amd64.AppImage"
./"Netease Linux_0.3.1_amd64.AppImage"
```

- 系统无 FUSE 时可使用 `./"Netease Linux_0.3.1_amd64.AppImage" --appimage-extract-and-run`
- AppImage 为单文件便携运行，不会自动注册桌面启动器、文件关联与协议关联；需要这些集成请使用 `.deb`

### 从源码运行与构建

环境要求：Node.js 20+、npm、Rust stable（[rustup.rs](https://rustup.rs)），以及系统依赖：

```bash
sudo bash scripts/install-deps.sh
```

```bash
npm install
npm run tauri dev      # 开发模式运行
npm run tauri build    # 构建 .deb 与 .AppImage，产物位于 src-tauri/target/release/bundle/
```

也可以只构建其中一种：

```bash
npm run tauri build -- --bundles deb
npm run tauri build -- --bundles appimage
```

## 使用说明

- **登录**：点击左下角「登录网易云音乐」或设置页的「扫码登录」，用网易云音乐 App 扫描二维码即可。
- **数据位置**：
  - 配置：`~/.config/netease-linux/`
  - 数据：`~/.local/share/netease-linux/`（`music.db`、本地音乐封面 `local_covers/`）
  - 缓存：`~/.cache/netease-linux/`（`audio/`、`cover/`）
- **深链示例**：

  ```bash
  xdg-open "netease://playlist/123456"
  xdg-open "netease://song/186016"
  xdg-open "netease://fm"
  ```

- **设置**：可调整外观与主题、在线播放音质、歌曲渐入渐出时长、后续歌曲预加载、桌面歌词（含始终置顶与不透明度）、切歌通知、音频缓存上限、网络代理，以及查看版本和数据位置。

## 常见问题

- **托盘图标不显示**：GNOME 需安装并启用 *AppIndicator and KStatusNotifierItem Support* 扩展；托盘菜单中「退出」才会真正退出应用。
- **Wayland 下部分快捷键无效**：系统可能占用部分组合键，此时仍可通过媒体键或桌面媒体控制操作播放；桌面歌词在 Wayland 会话下可正常始终置顶，不支持鼠标穿透。
- **某首歌无法播放**：无版权或需要 VIP 的歌曲会提示不可播放或自动降级音质。
- **AppImage 提示 FUSE 相关错误**：使用 `--appimage-extract-and-run` 参数运行。

## 免责声明

本项目仅供个人学习与研究使用，与网易云音乐官方无关；不提供绕过会员 / 版权的功能，不内置灰歌解锁或共享账号。请遵守相关服务条款与法律法规。
