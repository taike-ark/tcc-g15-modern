# 04 · 视觉系统「Thermal Field」

> 与 C#/WPF 版刻意不同的视觉语言。信息架构（五页、模式、曲线、历史、诊断）保持一致，
> 但不再使用玻璃拟态、模糊快照和 WPF 控件模板；全部由 Direct2D 自绘。

## 1. 设计意图

- **仪器感**：大号等宽数字 + 分段刻度环，读数是主角，卡片只是承载。
- **单色强调**：全局只有一个强调色，随热模式变化（自定义 = 紫蓝，均衡 = 薄荷绿，G = 余烬橙）。
- **发丝线**：1 px 描边、无阴影、无模糊；层次靠底色与留白，而不是投影。
- **克制动效**：无持续动画；静止时零帧。悬停只做颜色变化，不做弹簧/位移。
- **双主题**：深色为石墨场，浅色为暖白纸；同一套 token 双向对应。

## 2. 颜色 token

深色 / 浅色（`crates/tccg15-ui/src/theme.rs`）：

| Token | Dark | Light | 用途 |
|---|---|---|---|
| `field_top` | `#0E1116` | `#F8FAFC` | 窗口渐变顶部 |
| `field_bottom` | `#070912` | `#E7ECF1` | 窗口渐变底部 |
| `rail` | `#0B0E12` | `#FBFCFD` | 左侧导航栏 |
| `card` | `#10141A` | `#FFFFFF` | 卡片底色 |
| `card_alt` | `#14181E` | `#F8FAFC` | 内嵌块/工具栏 |
| `stroke` | `#1E242D` | `#D9E0E8` | 1 px 描边 |
| `divider` | `#191E26` | `#E5EAF0` | 网格/分隔线 |
| `text` | `#EAF0F6` | `#12171D` | 主文字 |
| `text_secondary` | `#8C99A9` | `#5D6875` | 说明文字 |
| `text_tertiary` | `#5B6775` | `#8B96A3` | 坐标轴/次要信息 |
| `custom` | `#A48BFF` | `#5A47D6` | 自定义模式强调色 |
| `balanced` | `#64D8C6` | `#0E8C80` | 均衡模式强调色 |
| `gmode` | `#FF8A4C` | `#D9511A` | G 模式强调色 |
| `ok` | `#5FD68A` | `#1A8C43` | 正常温度 |
| `warn` | `#F2C14E` | `#BF8700` | 偏高/预警 |
| `danger` | `#FF5C5C` | `#CF222E` | 过热/触发 |
| `track` | `#252C36` | `#E1E6EB` | 滑杆/进度轨道 |
| `accent_soft` | 强调色 14% | 强调色 12% | 选中底/导航胶囊 |

温度语义：CPU `≥85` 偏高、`≥95` 过热；GPU `≥72` 偏高、`≥85` 过热；无数据显示 `--`。

## 3. 字体

| 角色 | 字体 | 字号 | 字重 |
|---|---|---|---|
| 页面标题 | Segoe UI Variable Display | 26 | 600 |
| 卡片标题 | Segoe UI Variable Display | 15 | 600 |
| 正文 | Segoe UI Variable Text | 13 | 400 |
| 说明/坐标轴 | Segoe UI Variable Text | 10–11.5 | 400 |
| 大数值 | Cascadia Mono | 56 | 600 |
| 指标数值 | Cascadia Mono | 13–14 | 600 |

等宽数字使用 `Cascadia Mono`（系统缺少时 DirectWrite 自动回退），保证数字宽度稳定、
不随温度变化跳动。

## 4. 布局

```
┌──────┬──────────────────────────────────────────────┐
│ 78   │ 标题栏 44:品牌 + 健康胶囊 + 窗口按钮            │
│ 导航 ├──────────────────────────────────────────────┤
│ 竖栏 │ 内容:标题/副标题 + 模式分段                     │
│      │                                              │
│      │ 页面主体(PAD 26)                              │
│      │                                              │
│      ├──────────────────────────────────────────────┤
│      │ 状态栏 28:健康 · 频率 · 采样数 | 模式 · 失效保护 │
└──────┴──────────────────────────────────────────────┘
```

- 最小窗口 960 × 640；默认 1120 × 720；无边框 + Win11 圆角。
- 左侧 78 px 图标栏：品牌菱形、五个导航图标、底部健康点。
- 内容区左右 26 px；卡片间距 14；卡片圆角 14。
- 页面主体高度 = 窗口 − 标题栏 − 状态栏 − 页头，滚动只发生在设置/诊断页。

## 5. 页面

### 概览

- 双 hero 卡：CPU/GPU 大温度、状态胶囊、RPM/占空比、分段刻度环。
- 刻度环：48 根刻度，240°（150°→390°），外圈底弧 + 内圈 6 px 数值弧 + 中心点。
- 底部三卡：5 分钟趋势（CPU 面积 + GPU 线）、风扇条、失效保护（阈值滑尺 + 当前温度点）。
- 设备不可用/采样停摆时顶部出现黄色横幅。

### 风扇曲线

- 左卡：CPU/GPU 切换、启用开关、曲线编辑器（35–100 ℃ × 0–100%）、预设、重置/应用。
- 编辑器：5 ℃ / 5% 吸附、点击加点、拖动节点、右键删点（≥2 点）、当前温度虚线。
- 右卡：当前温度、曲线目标占空比、节点表、校验错误。

### 温度历史

- 5m / 30m / 2h 胶囊 + CSV 导出。
- 图例、20–100 ℃ 网格、CPU 面积/线、GPU 线、模式切换虚线、悬停十字线 + 提示。
- 底部：两通道 min/avg/max。

### 设置

- 双列卡片：热控、失效保护、外观、采样与存储、系统集成。
- 滑杆拖动实时生效、松手落盘；开关/主题/自启即时生效。
- 热键录制：点击「修改」→ 按新组合键；Esc 取消。

### 诊断

- 设备/通道表、风扇拓扑表、架构说明、复制报告/刷新。
- 通道错误或最后错误以 danger/warn 色显示。

### 托盘弹层

- 300 × 396 自绘弹层：温度双卡、模式分段、四个导航入口、自启开关、退出。
- 点击别处 / Esc 关闭；始终 topmost；不使用原生 `TrackPopupMenu`。

## 6. 动效

- 没有持续动画、没有 60 fps 循环；1 Hz 快照刷新与输入事件驱动重绘。
- 悬停：底色变化（`hover` 5–6% 白/黑），不位移。
- 无弹簧、无缩放、无模糊。`motionEnabled` 设置保留给未来可选的过渡。

## 7. 截图

| 页面 | 深色 | 浅色 |
|---|---|---|
| 概览 | [shot-overview-dark.png](shot-overview-dark.png) | [shot-overview-light.png](shot-overview-light.png) |
| 风扇曲线 | [shot-curve-dark.png](shot-curve-dark.png) | [shot-curve-light.png](shot-curve-light.png) |
| 温度历史 | [shot-history-dark.png](shot-history-dark.png) | [shot-history-light.png](shot-history-light.png) |
| 设置 | [shot-settings-dark.png](shot-settings-dark.png) | [shot-settings-light.png](shot-settings-light.png) |
| 诊断 | [shot-diagnostics-dark.png](shot-diagnostics-dark.png) | [shot-diagnostics-light.png](shot-diagnostics-light.png) |
| 托盘弹层 | [shot-tray-dark.png](shot-tray-dark.png) | [shot-tray-light.png](shot-tray-light.png) |

重新生成：`tccg15.exe --shot-all docs --simulate`（离屏 D2D，不依赖桌面会话）。
