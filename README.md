# 耳机控件 · 小米 / 红米耳机桌面控件

> [!WARNING]
> - **Vibecoding 产物，不保证稳定性**：本项目主要由 AI 辅助（Vibecoding）构建，仅供个人使用与学习参考，不保证在所有 Windows 环境或硬件配置下的稳定性。
> - **多机型未完全验证适配**：目前仅在 **Redmi Buds 6 青春版**（杰理 RCSP 方案）完成实机验证；其余小米/红米机型（经典蓝牙 SPP/MIUI/小爱、`0xAF00` BLE GATT、Google Fast Pair）均为按协议规范进行的通用适配，**未逐款实机测试**。部分强制双向认证或私有加密机型可能自动降级为仅显示电量或控制系统音量。
> - **欢迎提交 Issue**：接收 Issue！如遇兼容性问题、Bug 或希望补充新机型适配，欢迎在 GitHub Issues 中反馈（建议附上 `耳机控件.exe --discover` 输出与脱敏后的 `app.log`）。

Windows 托盘常驻的原生桌面控件（**纯 Rust + `windows-rs` + Direct2D/DirectWrite + WinRT/WASAPI**），单文件免运行时依赖（Release LTO 约 **430 KB**）：采用参考 Apple AirPods / macOS Sequoia 控制中心的双形态毛玻璃界面，支持降噪 / 通透 / 关闭切换、降噪深度、EQ 音效预设、游戏低延迟、双设备连接、左/盒/右三处圆环电量读取、WASAPI 系统音量与静音、多耳机切换、睡眠定时及开机自启。

> 已移除旧版 SMTC（正在播放）媒体采集与曲目展示，界面 100% 专注于纯粹的耳机电量、音量与声学控制。

## 界面与动画

- **连接自动弹出（iOS 近场开盖卡）**：当耳机从离线状态连上电脑时（可在托盘右键菜单「连接时自动弹窗」开关），自动在托盘上方以弹簧曲线弹出毛玻璃卡片，展示 **3D 拟物立体充电盒开盖 + 绿灯柔光 + 双耳微旋浮起** 动画与三枚进度圆环电量；无操作约 3.6 秒自动平滑收起，移动鼠标或点击卡片可无缝展开为完整控制面板。
- **日常托盘点击（macOS Sequoia 控制中心主面板）**：直接以 `~220ms` 物理弹簧缩放/上浮/淡入呈现，不遮挡操作；包含 3D 耳机微缩头图（点击可重播开盖动画）、iOS 三圆环电量（翠绿正常 / 琥珀 `≤20%` / 珊瑚红 `≤10%` 呼吸脉冲 / 充电闪电标）、macOS 内嵌喇叭粗胶囊音量条，以及苹果蓝圆形勋章式「降噪 / 通透 / 关闭」切换。
- **左右推拉二级页（「音频与连接」）**：点击底部导航行 `音频与连接 >` 左右丝滑推入二级页面，按设备能力动态展示降噪深度/通透模式、EQ 音效预设、iOS 拨动开关（游戏低延迟、双设备连接）及已配对设备切换列表。
- **自适应主题与无障碍**：支持跟随系统深/浅色、托盘菜单手动切换（`跟随系统` / `浅色毛玻璃` / `深色毛玻璃`），响应 Windows 透明效果开关、减弱动画（Reduced Motion）与高对比度主题。
- **完整键盘操作**：`Tab` / `Shift+Tab` 按视觉顺序遍历控件，`←` / `→` 切换分段选项或微调音量（±2%），`↑` / `↓` 调节音量（±5%），`M` 静音，`Space` / `Enter` 激活，`Backspace` 二级页返回，`Esc` 收起面板。

## 能力与多机型适配

程序通过 `CfgMgr32` 原生枚举已配对蓝牙设备，按四级协议自动探测并缓存通道信息至 `dist/devices.json`：

| 层级 | 传输与协议 | 覆盖能力 |
|---|---|---|
| Tier A | **AIVS / RCSP (`FE DC BA ... EF`) over RFCOMM** | 降噪/通透/关闭、降噪深度、EQ 音效、游戏低延迟、双设备、三处电量、编码显示（识别 `8A482A08` / `00001101-...008584D01810` / `0000FD2D` / 标准 SPP） |
| Tier B | **AIVS / RCSP over BLE GATT (`0xAF00`)** | 与 Tier A 同协议（服务 `0xAF00`，特征 `0xAF05/0xAF06` 与 `0xAF07/0xAF08`），适配仅走 BLE 控制通道的新款小米/红米耳机 |
| Tier C | **Google Fast Pair (`DF21FE2C`) Message Stream** | 三处电量读取，适配海外版或仅开放快连流的机型 |
| Tier D | **PnP `DEVPKEY_Bluetooth_Battery` + WASAPI** | 通用蓝牙耳机兜底：系统单路电量、音量/静音/睡眠定时（不支持的私有控制项自动隐藏） |

## 构建与测试

需要 Rust (`x86_64-pc-windows-msvc`) 与 Visual Studio MSVC 工具链 / Windows 10/11 SDK：

```bat
REM 运行单元测试（协议解析与配置兼容）
build.bat test

REM 编译 Release 单文件产物并复制到 dist\耳机控件.exe
build.bat
```

也可以在已加载 MSVC 环境的终端中直接运行 `cargo test` 或 `cargo build --release`。

常用命令行参数：

| 参数 | 作用 |
|---|---|
| `--show` | 启动后直接弹出控制面板 |
| `--shot <out.png>` | 125% DPI 离屏渲染浅色主面板预览图 |
| `--shot-board <out.png>` | 125% DPI 离屏渲染四态（浅/深色主面板、iOS 开盖卡、二级设置页）对比图 |
| `--discover` | 打印原生 PnP 枚举到的已配对蓝牙耳机与协议能力标志 |

## 目录结构

```text
.
├── Cargo.toml                 Cargo 配置（Release LTO + strip + opt-level="z"）
├── build.rs                   编译嵌入 assets/app.rc、图标与 Per-Monitor V2 DPI 清单
├── build.bat                  一键测试 / Release 构建脚本 -> dist\耳机控件.exe
├── assets/
│   ├── app.ico                托盘与可执行文件多尺寸图标
│   ├── app.manifest           Windows 高 DPI 与 Common Controls 清单
│   └── app.rc                 Win32 版本与图标资源脚本
├── dist/
│   ├── 耳机控件.exe            编译产物（单文件免运行时依赖）
│   ├── devices.json           运行时缓存的设备与通道信息
│   ├── anc_state.json         运行时记忆的降噪/音效/主题/自动弹窗状态
│   └── app.log                运行时日志（按 512 KB 轮转）
└── src/
    ├── main.rs                托盘入口、单实例、睡眠定时与 CLI
    ├── common.rs              公共常量、UTF-16 与 MAC 转换
    ├── config.rs              serde_json 配置持久化、日志轮转与开机自启
    ├── audio.rs               WASAPI 系统音量与 #[implement] COM 回调
    ├── protocol/
    │   ├── mod.rs             领域模型与标签映射
    │   ├── aivs.rs            AIVS/RCSP 流式解析、帧构造与单元测试
    │   └── gfps.rs            Google Fast Pair 流式解析与单元测试
    ├── bluetooth/
    │   ├── pnp.rs             CfgMgr32 原生 PnP 蓝牙设备与服务发现
    │   ├── rfcomm.rs          Winsock2 AF_BTH 非阻塞 RFCOMM 通信
    │   ├── ble.rs             WinRT BluetoothDevice 连接监听与 BLE GATT 传输
    │   └── engine.rs          四级蓝牙连接引擎与连接边沿自动弹窗触发
    └── ui/
        ├── d2d.rs             Direct2D / DirectWrite 安全绘图封装
        ├── theme.rs           macOS Sequoia 浅/深色毛玻璃与高对比度令牌
        ├── anim.rs            二阶物理弹簧阻尼插值器与缓动函数
        ├── artwork.rs         3D 拟物耳机/充电盒立绘与 SF Symbols 风格图标库
        └── panel.rs           分层窗口、盒式模糊、三视图滑页与交互/托盘菜单
```

## 常见排障

- **查看日志**：运行时日志位于 `dist/app.log`（超过 512 KB 自动轮转）。
- **更换耳机后无法连接私有控制**：删掉 `dist/devices.json` 后重启，或在托盘右键菜单点击「重新发现蓝牙设备」。
- **连接错误 `10048`**：同一条 RFCOMM 通道已被另一个进程占用，关闭多余实例即可。
- **连接错误 `10060 / 10051`**：耳机未连接当前 Windows 蓝牙或适配器未就绪，程序会自动指数退避重连。
- **电量显示「—」**：耳机在盒内或充电盒合盖时会上报 `0x7F`（未知），并非 0%。
