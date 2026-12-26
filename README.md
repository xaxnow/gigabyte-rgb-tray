<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/icon-light.png" />
    <source media="(prefers-color-scheme: light)" srcset="assets/icon-dark.png" />
    <img src="assets/icon-light.png" alt="Gigabyte RGB Tray Icon" width="128" />
  </picture>
</p>

<h1 align="center">Gigabyte RGB Tray</h1>

<p align="center">托盘或快捷键快速设置技嘉主板相关的灯光效果和风扇设置</p>

基于 **Rust** 编写的超轻量级 Windows 状态栏常驻工具，用于替代臃肿的 **Gigabyte Control Center (GCC)** 中的 RGB Fusion 与风扇控制模块。

---

## 相比官方 Gigabyte Control Center (GCC) 的优势

| 对比维度 | Gigabyte RGB Tray | 官方 Gigabyte Control Center (GCC) |
| :--- | :--- | :--- |
| **启动与交互方式** | 状态栏常驻，**右键菜单 + 全局快捷键**秒切模式 | 需打开庞大的主界面，层级深、切换慢 |
| **资源占用与体积** | Rust 原生编译，RGB 主程序单文件不足 1 MB、空闲几乎 0% CPU | 安装包数百 MB，常驻多个后台服务，内存占用高 |
| **无捆绑、零广告** | 纯净开源，仅做灯效与风扇控制 | 捆绑驱动更新器、推广组件、各种附加模块 |
| **驱动安全性** | RGB 控制走纯用户态 USB HID（**无需内核驱动**）；风扇控制基于 `LibreHardwareMonitorLib 0.9.6` + **PawnIO** 签名驱动（不再使用易报毒的 `WinRing0`） | 依赖官方闭源驱动与多个常驻系统服务 |
| **免安装 / 便携** | RGB 主程序单文件即开即用；风扇桥接支持自包含单文件打包（**对方无需安装 .NET**） | 必须走完整安装流程 |
| **静默高权限自启** | 通过 **Windows 计划任务（登录时延迟 15 秒 + `InteractiveToken` + `HighestAvailable`）** 静默提权启动，不弹 UAC | 安装多个常驻 `SYSTEM` 服务 |
| **音乐律动体验** | 30 FPS 直驱、三频（低/中/高音）识别 + 瞬态鼓点差值增强，支持单色流转与彩虹波浪两种律动 | 模式有限，响应延迟较高 |
| **自定义颜色** | 托盘一键打开原生调色板输入精确 RGB，也支持在 `config.json` 中直接填写 `#RRGGBB` 十六进制色值 | 需在主界面逐项点击应用 |
| **退出安全性** | 退出程序或切回 BIOS 默认时，自动向主板发送 `restore` 交还 Smart Fan 6 控制 | 后台异常时偶发风扇策略异常 |

---

## 功能特性

### 1. RGB 灯光控制（纯 Rust，零驱动依赖）
已基于技嘉 `AORUS ELITE AX`（`ITE IT5702`, `VID 0x048D / PID 0x5702`）抓包 **1:1 还原官方报文协议**，亮度与丝滑渐变效果均已对齐官方 GCC：
- **恒亮 (`Static`)**
- **呼吸 (`Breathing`)**：平滑渐亮 → 渐暗至熄灭 → 停顿循环
- **闪烁 (`Flash`)**
- **双重闪烁 (`Double Flash`)**：精确 4 步状态机（闪两下 → 熄灯停顿）
- **彩虹波浪 - 硬件 (`Hardware Wave`)**：主板硬件原生多色波浪
- **彩虹波浪 - 丝滑渐变 (`GCC Wave`)**：复刻官方 `cc 32 01/03` + `0x58/0x59` 30 FPS 直驱 32 珠彩虹流，零闪烁
- **音乐律动 (`Music Reactive`)**：基于 Windows WASAPI 系统声音内录，三频（低/中/高音）+ 瞬态鼓点差值增强 + Gamma 1.8 视觉亮度曲线
- **音乐律动 - 彩虹波浪 (`Music Wave`)**：32 珠彩虹波浪流转叠加音乐节拍亮度律动
- **关灯 (`Off`)**

其他灯控特性：
- 除音乐律动与关灯外，其余模式自动以**满亮度 (`0xFF`)** 下发；
- 内置 **7 种纯色预设** + **原生调色板自定义 RGB** + `config.json` `#RRGGBB` 十六进制色值；
- 备选支持 **OpenRGB SDK** 后端（`127.0.0.1:6742`），方便未来联动显卡/内存条。

### 2. 风扇曲线与温控（可选组件 `fan-bridge.exe`）
*注：所有 RGB 灯效、快捷键、动态光效开关、托盘图标切换均**不依赖** `fan-bridge.exe`，只有风扇调速与温度/转速读取使用该组件。*
- 基于 **`LibreHardwareMonitorLib 0.9.6`（PawnIO 后端）**；
- 启动 `fan-bridge.exe` 时自动静默执行 `sc.exe start PawnIO`（确保 `Manual` 模式的 PawnIO 驱动已就绪）；
- 5 档模式：**BIOS 默认** / **静音 (`Silent`)** / **标准 (`Standard`)** / **游戏 (`Gaming`)** / **满速 (`Full Speed 100%`)**；
- 支持分段线性温度-转速曲线与 `2°C` 迟滞防抖（可在 `config.json` 的 `fan_curves` 中自定义每个节点）；
- 鼠标悬停托盘图标实时查看 **CPU 温度 / GPU 温度 / 最高风扇 RPM**；
- 支持在托盘右键 **风扇曲线 → 选择 fan-bridge.exe 路径...** 热切换自定义路径。

### 3. 图标、系统集成与全局快捷键

| 快捷键 | 功能 |
| :--- | :--- |
| `Ctrl + Alt + R` | 循环切换灯光模式 |
| `Ctrl + Alt + C` | 循环切换纯色预设 |
| `Ctrl + Alt + O` | 一键开灯 / 关灯 |
| `Ctrl + Alt + F` | 循环切换风扇模式（静音 / 标准 / 游戏 / 满速） |

- **自适应黑白托盘图标**：内置定制七彩虹音乐律动图标（`.exe` 多尺寸图标 `assets/app.ico` + 双版本托盘图标），默认**跟随 Windows 深浅色模式**（夜间模式自动用白底图标，日间模式自动用黑底图标），也可在右键 **“托盘图标 (Tray Icon)”** 手动切换；
- **纯计划任务开机自启动**：托盘右键一键开关，自动创建 **`LogonTrigger` + 延迟 15 秒 + `InteractiveToken` + `HighestAvailable`** 计划任务（开机静默提权不弹 UAC，同时自动清理旧的注册表 `Run` 残留）；
- **Windows 动态光效开关**：托盘右键一键切换 Windows 11 的 **“在我的设备上使用动态光效”**（`HKCU\Software\Microsoft\Lighting\AmbientLightingEnabled`）；
- **单实例防多开**：基于 Windows 命名互斥量 `Local\GigabyteRgbTraySingleInstance` 防止重复启动；
- **快捷配置入口**：托盘右键支持一键 **打开配置文件 (`config.json`)** 与 **打开配置目录 (`AppData`)**。

---

## 编译与打包

### 1. 编译 RGB 主程序（纯 Rust）
需安装 Rust 工具链（`rustup`）与 Visual Studio C++ 生成工具：
```powershell
cargo build --release
```
生成文件：`target\release\gigabyte-rgb-tray.exe`（已嵌入 `assets/app.ico`，无控制台黑框）。

### 2. 打包风扇桥接组件（可选，免安装 .NET 运行时）
```powershell
dotnet publish fan-bridge/fan-bridge.csproj -c Release -r win-x64 --self-contained true -p:PublishSingleFile=true
```
将生成的 `fan-bridge.exe`（及同目录 `MonoPosixHelper.dll`、`libMonoPosixHelper.dll`）与 `gigabyte-rgb-tray.exe` 放在同一目录即可，或在托盘菜单手动指定路径。

---

## 首次使用步骤（启用完整 RGB + 风扇控制）
1. 仅使用 RGB 灯控：直接双击运行 `gigabyte-rgb-tray.exe`；
2. 如需同时控制主板风扇与读取 CPU 温度：
   - 安装一次 [PawnIO](https://pawnio.eu/) 驱动；
   - **右键 `gigabyte-rgb-tray.exe` → 以管理员身份运行**；
   - 在托盘右键勾选 **“开机自启动”**（会创建登录后延迟 15 秒的最高权限计划任务，以后重启即可静默生效，不再弹 UAC 框）。

---

## 配置文件
配置文件位于 `%APPDATA%\gigabyte-rgb-tray\config.json`（首次切换设置后自动生成），支持：
- `backend`：`auto` / `hid` / `openrgb` / `mock`
- `color_hex`：例如 `"#FF4500"`
- `icon_theme`：`auto` / `white` / `black`
- `rainbow_effect_id` / `rainbow_smooth_effect_id`：硬件波浪效果 ID
- `fan_curves`：自定义静音/标准/游戏三档的温度-转速曲线节点
- `fan_bridge_path`：自定义 `fan-bridge.exe` 路径

## 注意事项
- 使用前请关闭或卸载 **Gigabyte Control Center (GCC)** 的 RGB 模块，避免 HID 抢占冲突。
- 如遇灯效被系统接管，可在托盘菜单中直接关闭 **Windows 动态光效 (Dynamic Lighting)**。
- 推荐在技嘉 BIOS 的 **Smart Fan 6** 中也设置一条静音/标准曲线，确保锁屏未登录或退出本程序时风扇同样安静。

## 开源致谢
- [OpenRGB](https://openrgb.org/) / [liquidctl](https://github.com/liquidctl/liquidctl)
- [LibreHardwareMonitor](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor) & [PawnIO](https://pawnio.eu/)
- [tray-icon](https://github.com/tauri-apps/tray-icon) / [global-hotkey](https://github.com/tauri-apps/global-hotkey) / [hidapi-rs](https://github.com/ruabmbua/hidapi-rs) / [cpal](https://github.com/RustAudio/cpal)
