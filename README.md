# Gigabyte RGB Tray

> 托盘或快捷键快速设置技嘉主板相关的灯光效果和风扇设置

基于 **Rust** 编写的超轻量级 Windows 状态栏常驻工具，用于替代臃肿的 **Gigabyte Control Center (GCC)** 中的 RGB Fusion 与风扇控制模块。

---

## 相比官方 Gigabyte Control Center (GCC) 的优势

| 对比维度 | Gigabyte RGB Tray | 官方 Gigabyte Control Center (GCC) |
| :--- | :--- | :--- |
| **启动与交互方式** | 状态栏常驻，**右键菜单 + 全局快捷键**秒切模式 | 需打开庞大的主界面，层级深、切换慢 |
| **资源占用与体积** | Rust 原生编译，RGB 主程序单文件仅几 MB、常驻内存几 MB、空闲 0% CPU | 安装包数百 MB，常驻多个后台服务，内存占用高 |
| **无捆绑、零广告** | 纯净开源，仅做灯效与风扇控制 | 捆绑驱动更新器、推广组件、各种附加模块 |
| **驱动安全性** | RGB 控制走纯用户态 USB HID（**无需内核驱动**）；风扇控制基于 `LibreHardwareMonitorLib 0.9.6` + **PawnIO** 签名驱动 | 依赖官方闭源驱动与多个常驻系统服务 |
| **免安装 / 便携** | RGB 主程序单文件即开即用；风扇桥接支持自包含单文件打包（**对方无需安装 .NET**） | 必须走完整安装流程 |
| **音乐律动体验** | 30 FPS 直驱、三频（低/中/高音）识别 + 瞬态鼓点差值增强，支持单色流转与彩虹波浪两种律动 | 模式有限，响应延迟较高 |
| **自定义颜色** | 托盘一键打开原生调色板输入精确 RGB，也支持在 `config.json` 中直接填写 `#RRGGBB` 十六进制色值 | 需在主界面逐项点击应用 |
| **退出安全性** | 退出程序或切回 BIOS 默认时，自动向主板发送 `restore` 交还 Smart Fan 6 控制 | 后台异常时偶发风扇策略异常 |

---

## 功能特性

### 1. RGB 灯光控制（纯 Rust，零驱动依赖）
已基于技嘉 `AORUS ELITE AX`（`ITE IT5702`, `VID 0x048D / PID 0x5702`）抓包 **1:1 还原官方报文协议**，亮度与丝滑渐变效果均已对齐官方 GCC：
- **恒亮 (`Static`)**
- **呼吸 (`Breathing`)**：渐亮 → 渐暗至熄灭 → 停顿循环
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
*注：所有 RGB 灯效、快捷键、动态光效开关、开机自启动均**不依赖** `fan-bridge.exe`，只有风扇调速与温度/转速读取使用该组件。*
- 基于 **`LibreHardwareMonitorLib 0.9.6`（PawnIO 后端，避免旧版 `WinRing0` 杀毒软件报毒）**；
- 5 档模式：**BIOS 默认** / **静音 (`Silent`)** / **标准 (`Standard`)** / **游戏 (`Gaming`)** / **满速 (`Full Speed 100%`)**；
- 支持分段线性温度-转速曲线与 `2°C` 迟滞防抖（可在 `config.json` 的 `fan_curves` 中自定义每个节点）；
- 鼠标悬停托盘图标实时查看 **CPU 温度 / GPU 温度 / 最高风扇 RPM**；
- 支持在托盘右键 **风扇曲线 → 选择 fan-bridge.exe 路径...** 热切换自定义路径。

### 3. 系统集成与全局快捷键

| 快捷键 | 功能 |
| :--- | :--- |
| `Ctrl + Alt + R` | 循环切换灯光模式 |
| `Ctrl + Alt + C` | 循环切换纯色预设 |
| `Ctrl + Alt + O` | 一键开灯 / 关灯 |
| `Ctrl + Alt + F` | 循环切换风扇模式（静音 / 标准 / 游戏 / 满速） |

- **开机自启动**：托盘右键一键开关（读写 `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`，无需管理员权限）。
- **Windows 动态光效开关**：托盘右键一键切换 Windows 11 的 **“在我的设备上使用动态光效”**（`HKCU\Software\Microsoft\Lighting\AmbientLightingEnabled`）。

---

## 编译与打包

### 1. 编译 RGB 主程序（纯 Rust）
需安装 Rust 工具链（`rustup`）与 Visual Studio C++ 生成工具：
```powershell
cargo build --release
```
生成文件：`target\release\gigabyte-rgb-tray.exe`（无控制台黑框，双击即在状态栏常驻）。

### 2. 打包风扇桥接组件（可选，免安装 .NET 运行时）
```powershell
dotnet publish fan-bridge/fan-bridge.csproj -c Release -r win-x64 --self-contained true -p:PublishSingleFile=true
```
将生成的 `fan-bridge\bin\Release\net10.0-windows\win-x64\publish\fan-bridge.exe`（及同目录 `MonoPosixHelper` `.dll`）与 `gigabyte-rgb-tray.exe` 放在同一目录即可，或在托盘菜单手动指定路径。

> **注意**：主板风扇调速需要安装一次 [PawnIO](https://pawnio.eu/) 驱动，并以**管理员身份**运行主程序。

---

## 配置文件
配置文件位于 `%APPDATA%\gigabyte-rgb-tray\config.json`（首次切换设置后自动生成），支持：
- `backend`：`auto` / `hid` / `openrgb` / `mock`
- `color_hex`：例如 `"#FF4500"`
- `rainbow_effect_id` / `rainbow_smooth_effect_id`：硬件波浪效果 ID
- `fan_curves`：自定义静音/标准/游戏三档的温度-转速曲线节点
- `fan_bridge_path`：自定义 `fan-bridge.exe` 路径

## 注意事项
- 使用前请关闭或卸载 **Gigabyte Control Center (GCC)** 的 RGB 模块，避免 HID 抢占冲突。
- 如遇灯效被系统接管，可在托盘菜单中直接关闭 **Windows 动态光效 (Dynamic Lighting)**。

## 开源致谢
- [OpenRGB](https://openrgb.org/) / [liquidctl](https://github.com/liquidctl/liquidctl)
- [LibreHardwareMonitor](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor) & [PawnIO](https://pawnio.eu/)
- [tray-icon](https://github.com/tauri-apps/tray-icon) / [global-hotkey](https://github.com/tauri-apps/global-hotkey) / [hidapi-rs](https://github.com/ruabmbua/hidapi-rs) / [cpal](https://github.com/RustAudio/cpal)
