<div align="center">

# 🌡️ MateBook D 2018 · Fan Control

**Experimental EC fan control for HUAWEI MateBook D 2018 (MRC-WX0 / i5-8250U / MX150)**

[![Device](https://img.shields.io/badge/device-MateBook%20D%202018-0052D9?style=for-the-badge)](#-兼容性)
[![Platform](https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-0078D4?style=for-the-badge)](https://www.microsoft.com/windows/)
[![Rust](https://img.shields.io/badge/rust-stable-orange?style=for-the-badge&logo=rust)](https://www.rust-lang.org/)
[![License](https://img.shields.io/badge/license-MITNC--1.1-orange?style=for-the-badge)](LICENSE)

[简体中文](#-简体中文) · [English](#-english) · [Architecture](docs/ARCHITECTURE.md) · [Security](SECURITY.md) · [Research Notice](NOTICE.md)

</div>

> [!CAUTION]
> **这不是华为官方软件。** 本项目通过底层端口 I/O 访问 EC，只适用于已明确验证的机型。错误的 EC 地址、寄存器写入、驱动或平台配置可能导致风扇失控、过热、崩溃或硬件损坏。使用前请先做好散热维护，并确认机器可以承受相应风险。

> [!IMPORTANT]
> 本项目**仅验证于 HUAWEI MateBook D 2018（MRC-WX0，i5-8250U + MX150，InsydeH2O BIOS 1.37，ITE IT8987 EC）**。其他 MateBook D 代数、不同 EC、不同 BIOS 或不同主板配置均不受支持，严禁直接套用寄存器地址。

## 🚀 简体中文

### 项目定位

这是一个面向老机器维护与学习的技术项目。它针对 MateBook D 2018 的风扇控制路径做了逆向和实测，并将可用方案实现为 Rust 原生 Windows 应用：

- 通过 `WinRing0_1_2_0` 端口 I/O 访问 ITE IT8987 EC；
- 按温度曲线计算目标转速，并写入 EC 的风扇目标寄存器；
- 提供内置档位、自定义曲线、固定转速、温度保护、托盘运行和开机后台启动；
- 保留可选的功耗墙面板，但其底层依赖外部 `H2OUVE` 工具，本项目不附带该工具。

如果你的目标是研究或调整 CPU 功耗墙，请同时查看姊妹项目：`matebook-d2018-power-unlock`。

### 兼容性

| 项目 | 已测试值 |
| --- | --- |
| 机型 | HUAWEI MateBook D 2018 / MRC-WX0 |
| CPU / GPU | Intel Core i5-8250U / NVIDIA MX150 |
| BIOS | InsydeH2O 1.37 |
| EC | ITE IT8987，MB PnP `0x2E/0x2F` |
| 操作系统 | Windows 10/11 x64 |
| 安全转速范围 | 2800–5600 RPM；产品 UI 默认限制到 3000–5500 RPM |

> [!WARNING]
> 该项目不提供通用 EC 编辑器。源码中的寄存器地址只对上述平台经过验证。

### 主要功能

- 🎛️ **多档位风扇控制**：省电、办公、影音、游戏、高性能及自定义档位。
- 📈 **平滑曲线**：6 节点单调三次插值，避免温度节点之间生硬跳变。
- 🧊 **高温保护**：80°C 以上跟随更高的固件目标，88°C 至少 4800 RPM，93°C 至少 5500 RPM。
- ⚡ **快速守护**：持续检测固件覆盖，并用“先低字节、后高字节”的顺序原子恢复目标 RPM。
- 🖥️ **现代界面**：egui/eframe 四页布局，支持深色、浅色和跟随系统。
- 📌 **托盘与自启**：关闭窗口后继续后台运行，可注册登录计划任务。
- 🧯 **安全边界**：仅写 `0x0534/0x0535` 两个风扇目标寄存器；其余 EC 地址只读。

### 工作原理

```mermaid
flowchart LR
    UI[egui 界面] --> Engine[100 ms 控制引擎]
    Engine --> Policy[温度保护与 PCHIP 曲线]
    Policy --> HW[fan-hw]
    HW --> Driver[WinRing0_1_2_0]
    Driver --> EC[ITE IT8987 EC]
    EC -->|温度 / RPM / 固件目标| HW
```

EC 固件会按自己的策略周期性写入 `0x0534/0x0535`。本软件不会修改 EC 固件，而是在用户选择档位或固定转速后持续覆盖这两个寄存器。点击“交还固件自动”或退出后台进程后，固件会重新接管。

更完整的寄存器、安全策略和代码结构说明见 [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)。

### 环境要求

- Windows 10/11 x64
- Rust stable，目标 `x86_64-pc-windows-msvc`
- Visual Studio 2022 Build Tools（C++ 桌面开发工作负载与 Windows SDK）
- 管理员权限
- 兼容且已获合法使用授权的 `WinRing0_1_2_0` 驱动服务

> [!NOTE]
> 仓库**不附带** `WinRing0x64.sys` 或其他内核驱动。WinRing0 是第三方系统组件，需要你自行确认来源、签名、许可和 Windows 安全策略兼容性。部分 Windows 版本会阻止旧版 WinRing0 驱动。

### 构建与测试

```powershell
cd fan_control_rs
cargo test --workspace
cargo build --release -p matebook-fan -p fan-show
```

主要产物：

- `target\release\MateBookFan.exe`：管理员主程序；
- `target\release\MateBookFanShow.exe`：普通权限的窗口启动器。

### 运行

1. 确认测试机就是受支持的 MateBook D 2018 平台。
2. 在管理员环境中安装并启动兼容的 `WinRing0_1_2_0` 驱动服务。
3. 以管理员身份运行 `MateBookFan.exe`。
4. 先使用保守档位并持续观察 CPU/主板/GPU/PCH 温度与风扇实际 RPM。
5. 需要后台运行时使用 `MateBookFan.exe --background`，或运行主程序的自启安装命令。

仓库不提供未经验证的驱动安装器，也不会自动下载第三方驱动或固件工具。

### 隐私与发布边界

公开仓库不包含以下内容：

- 本机 ACPI、NVRAM、BIOS 镜像或风扇实验原始采样；
- Windows 产品密钥、设备序列号或机器唯一标识；
- 个人姓名、邮箱、Windows 用户名、任务计划用户 ID 或本机绝对路径；
- WinRing0 驱动二进制、下载缓存、历史运行日志或回滚任务 XML。

请勿在 Issue、PR 或讨论中上传完整 NVRAM/BIOS 转储、日志中的机器标识或未经脱敏的截图。

### 学习研究用途与免责声明

本项目仅供个人学习、硬件与软件研究、互操作性研究、教学讨论，以及对本人所有或已获明确授权的兼容设备进行可逆测试。**中国法下不存在普遍适用的“下载后 24 小时内删除即可免责”规则**；本项目不依赖这种说法，也不授权传播第三方专有软件、固件、驱动、密钥或设备唯一标识。

完整的使用条件与责任边界见 [NOTICE.md](NOTICE.md)。

### 散热与使用提醒

- 解锁或提高转速之前，先清理风扇积灰并检查散热器、硅脂和进出风口。
- 不要长期使用超出机器散热能力的配置；高温下应降低负载或提高散热能力。
- 首次测试建议使用保守档位，观察至少 15–30 分钟，并监测异常噪音、掉速、降频、死机或温度异常。
- 笔记本电脑应使用原装或可靠的电源适配器，不要堵塞底部进风口。
- 若出现风扇失控、温度异常、蓝屏或 EC 行为异常，立即停止软件并重启机器。

### 参与贡献

欢迎提交脱敏后的兼容性报告、文档改进和经过验证的代码变更。提交前请阅读 [CONTRIBUTING.md](CONTRIBUTING.md)；安全问题请按 [SECURITY.md](SECURITY.md) 私下报告。

### 许可证

本项目采用 **MIT + No Capture License 1.1（MITNC-1.1）**，详见 [LICENSE](LICENSE)。

MITNC-1.1 是 **source-available** 许可证，并非 OSI 认证的开源许可证；它包含针对特定 AI 训练、抓取和关联服务的排除条款。使用、分发或再许可前请完整阅读协议。

### 免责声明

本项目按“现状”提供，不附带任何明示或默示担保。因使用本项目导致的硬件损坏、数据丢失、系统故障、保修失效或其他损失，由使用者自行承担。

---

## 🇬🇧 English

### Overview

An experimental Rust implementation of EC-based fan control for the **HUAWEI MateBook D 2018 (MRC-WX0, i5-8250U + MX150, InsydeH2O BIOS 1.37, ITE IT8987 EC)**.

It reads temperatures and fan telemetry through the `WinRing0_1_2_0` port-I/O interface, applies a monotonic temperature curve and safety policy, then writes the fan target RPM only to EC registers `0x0534` and `0x0535`.

> [!CAUTION]
> This is not official Huawei software. It is valid only for the verified hardware listed above. Writing unknown EC registers may cause fan failure, overheating, crashes, or hardware damage.

### Highlights

- Built-in and custom fan profiles
- Six-point monotonic cubic interpolation
- Fast firmware-overwrite guard
- High-temperature protection at 80°C / 88°C / 93°C
- Tray mode and login background startup
- Dark, light, and system-following themes
- Optional power-limit panel backed by an external `H2OUVE` installation

### Build

```powershell
cd fan_control_rs
cargo test --workspace
cargo build --release -p matebook-fan -p fan-show
```

### Requirements and Safety

- Windows 10/11 x64, Rust stable, VS 2022 Build Tools, and administrator rights
- A lawfully obtained, compatible `WinRing0_1_2_0` driver service
- No driver binary, firmware dump, NVRAM backup, H2OUVE binary, or machine-specific data is redistributed
- Clean the cooling system before testing and monitor temperatures, RPM, noise, and stability
- Never test blindly on a different laptop model or EC

### Privacy

The public repository excludes local firmware dumps, serial numbers, product keys, personal identifiers, absolute local paths, logs, rollback task XML, and third-party driver binaries. Do not upload unsanitized hardware dumps to issues or pull requests.

### Research-use notice

This project is intended only for personal study, hardware and software research, interoperability study, education, and reversible testing on devices you own or are expressly authorized to maintain. There is no generally applicable “delete within 24 hours” exemption in PRC law, and this project does not rely on one. See [NOTICE.md](NOTICE.md) for the full notice and responsibility boundaries.

### License

Licensed under **MIT + No Capture License 1.1 (MITNC-1.1)**. See [LICENSE](LICENSE). MITNC-1.1 is source-available, not an OSI-approved open-source license.

### Disclaimer

THE SOFTWARE IS PROVIDED “AS IS”, WITHOUT WARRANTY OF ANY KIND. USE AT YOUR OWN RISK.

<div align="center">

**⚠️ 先确认机型 · 先做好散热 · 先备份 · 再测试**

Made for learning, preservation, and careful experimentation on aging hardware.

</div>
