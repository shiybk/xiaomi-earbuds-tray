# 耳机控件 · 小米 / 红米耳机桌面控件

> [!WARNING]
> - **Vibecoding 产物，不保证稳定性**：本项目主要由 AI 辅助（Vibecoding）构建，仅供个人使用与学习参考，不保证在所有 Windows 环境或硬件配置下的稳定性。
> - **多机型未完全验证适配**：目前仅在 **Redmi Buds 6 青春版**（杰理 RCSP 方案）完成实机验证；其余小米/红米机型（经典蓝牙 SPP/MIUI/小爱、`0xAF00` BLE GATT、Google Fast Pair）均为按协议规范进行的通用适配，**未逐款实机测试**。部分强制双向认证或私有加密机型可能自动降级为仅显示电量或控制系统音量。
> - **欢迎提交 Issue**：接收 Issue！如遇兼容性问题、Bug 或希望补充新机型适配，欢迎在 GitHub Issues 中反馈（建议附上 `耳机控件.exe --discover` 输出与脱敏后的 `app.log`）。

Windows 托盘常驻的原生桌面控件（C++20 + Direct2D + C++/WinRT），无需 Python 或额外运行时即可运行：支持降噪 / 通透 / 关闭切换、降噪深度、EQ 音效预设、游戏低延迟、双设备连接、左/右/盒三处电量读取、WASAPI 系统音量与静音、多耳机切换、睡眠定时及开机自启。

面板采用逐像素抗锯齿的自适应 **浅色 / 深色液态玻璃** 自绘界面，点面板外或按 `Esc` 立即收起。

## 能力与多机型适配

程序通过 `CfgMgr32` 原生枚举已配对蓝牙设备，按四级协议自动探测并缓存通道信息至 `dist/devices.json`：

| 层级 | 传输与协议 | 覆盖能力 |
|---|---|---|
| Tier A | **AIVS / RCSP (`FE DC BA ... EF`) over RFCOMM** | 降噪/通透/关闭、降噪深度、EQ 音效、游戏低延迟、双设备、三处电量、编码显示（识别 `8A482A08` / `00001101-...008584D01810` / `0000FD2D` / 标准 SPP） |
| Tier B | **AIVS / RCSP over BLE GATT (`0xAF00`)** | 与 Tier A 同协议（服务 `0xAF00`，特征 `0xAF05/0xAF06` 与 `0xAF07/0xAF08`），适配仅走 BLE 控制通道的新款小米/红米耳机 |
| Tier C | **Google Fast Pair (`DF21FE2C`) Message Stream** | 三处电量读取，适配海外版或仅开放快连流的机型 |
| Tier D | **PnP `DEVPKEY_Bluetooth_Battery` + WASAPI** | 通用蓝牙耳机兜底：系统单路电量、音量/静音/睡眠定时、正在播放（不支持的私有控制项自动隐藏） |

面板不提供播放/暂停或切歌按钮，媒体播放信息来自系统媒体会话（SMTC）只读展示。

## 界面与交互

- **自适应主题与无障碍**：支持跟随系统深/浅色、托盘菜单手动切换（`跟随系统` / `浅色玻璃` / `深色玻璃`），并响应 Windows 透明效果开关、减弱动画（Reduced Motion）与高对比度主题。
- **完整键盘操作**：`Tab` / `Shift+Tab` 按视觉顺序遍历控件，`←` / `→` 切换分段选项或微调音量（±2%），`↑` / `↓` 调节音量（±5%），`M` 静音，`Space` / `Enter` 激活，`Esc` 收起面板。
- **其它交互**：点击封面重播开盖入场动画；托盘右键菜单支持切换设备、睡眠定时（15 / 30 / 60 分钟自动静音）、主题切换、开机自启、重新发现与协议诊断。

## 构建与运行

需要 Visual Studio MSVC x64 工具链与 Windows 10/11 SDK：

```bat
cd native
build.bat
REM 产物：..\dist\耳机控件.exe（单文件免运行时依赖）
```

常用命令行参数：

| 参数 | 作用 |
|---|---|
| `--show` | 启动后直接弹出控制面板 |
| `--shot <out.png>` | 125% DPI 离屏渲染单张液态玻璃预览图 |
| `--shot-board <out.png>` | 125% DPI 离屏渲染四态（浅/深色、离线、选择器等）对比图 |
| `--discover` | 打印原生 PnP 枚举到的已配对蓝牙耳机与协议能力标志 |

调试环境变量：`HS_LID=0` 关闭开盖动画，`HS_LID=always` 每次弹出都播。

## 目录结构

```text
.
├── README.md                  项目说明
├── dist/
│   ├── 耳机控件.exe            编译产物（单文件可执行程序）
│   ├── devices.json           运行时缓存的设备与通道信息
│   ├── anc_state.json         运行时记忆的降噪/音效/主题状态
│   └── app.log                运行时日志（按 512 KB 轮转）
└── native/
    ├── build.bat              MSVC C++20 编译打包脚本 -> ..\dist\耳机控件.exe
    ├── make_icon.py           生成多尺寸 app.ico
    ├── app.ico / app.rc / app.manifest
    └── src/
        ├── main.cpp           托盘入口、单实例、睡眠定时与 CLI
        ├── common.h / util.cpp 公共配置、日志与开机自启管理
        ├── pnp_discover.*     CfgMgr32 原生 PnP 蓝牙设备与服务发现
        ├── protocol.h / protocol_aivs.cpp AIVS/RCSP 与 GFPS 编解码
        ├── bt_link.*          事件驱动四级蓝牙连接引擎
        ├── audio_wasapi.*     WASAPI 系统音量与静音回调
        ├── smtc_ble.*         WinRT SMTC 媒体信息与 BLE GATT 传输
        ├── ui_theme.h         浅/深色液态玻璃设计令牌、栅格度量与系统偏好读取
        ├── ui_icons.*         Direct2D 矢量图标库与开盖入场动画
        └── ui_glass.*         Direct2D 分层窗口、背景模糊与交互控制
```

## 常见排障

- **查看日志**：运行时日志位于 `dist/app.log`（超过 512 KB 自动轮转）。
- **更换耳机后无法连接私有控制**：删掉 `dist/devices.json` 后重启，或在托盘右键菜单点击「重新发现蓝牙设备」。
- **连接错误 `10048`**：同一条 RFCOMM 通道已被另一个进程占用，关闭多余实例即可。
- **连接错误 `10060 / 10051`**：耳机未连接当前 Windows 蓝牙或适配器未就绪，程序会自动指数退避重连。
- **电量显示「—」**：耳机在盒内或充电盒合盖时会上报 `0x7F`（未知），并非 0%。
