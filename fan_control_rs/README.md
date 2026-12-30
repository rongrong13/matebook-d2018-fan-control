# Rust Workspace

这是 MateBook D 2018 风扇控制项目的当前主线实现。项目总览、兼容范围、安全提醒与双语说明见仓库根目录的 [README](../README.md)。

## Build

```powershell
cargo test --workspace
cargo build --release -p matebook-fan -p fan-show
```

## Crates

| Crate | Responsibility |
| --- | --- |
| `fan-core` | Settings, PCHIP interpolation, safety policy, power presets |
| `fan-hw` | WinRing0 port I/O and ITE IT8987 EC access |
| `fan-power` | Optional H2OUVE-backed power-limit panel |
| `fan-engine` | Sampling, control loop, shared state, and logs |
| `fan-platform` | Paths, single instance, events, autostart, theme, fonts |
| `fan-ui` | egui/eframe interface and tray behavior |
| `fan-show` | Non-elevated launcher that asks the background process to show its window |
| `app` | Administrator manifest and main executable |

The hardware layer only permits writes to fan target registers `0x0534` and `0x0535`. No driver binary, firmware dump, or H2OUVE binary is included.
