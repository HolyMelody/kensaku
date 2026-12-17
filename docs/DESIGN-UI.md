# 设计令牌与交互约定

本文件约束 Kensaku 前端（`src/`）的视觉与交互基线，供后续维护对照。令牌定义集中在 `src/App.css`；组件只引用令牌，不在 `.tsx` 里写裸色值。

## 1. 色彩

| 角色 | 令牌 | 浅色 | 深色 | 用途 |
| --- | --- | --- | --- | --- |
| 背景 | `--bg` | `#fbfbfd` | `#0b0b0c` | 窗口主背景 |
| 抬高背景 | `--bg-elevated` | `#ffffff` | `#1c1c1e` | 浮层、控件底面 |
| 主文本 | `--fg` | `#1d1d1f` | `#f5f5f7` | 正文、文件名 |
| 次级文本 | `--fg-muted` | `#6e6e73` | `#98989d` | 说明文字、辅助标签 |
| 弱文本 | `--fg-subtle` | `#6c6c71` | `#838388` | 路径、大小、时间等元信息 |
| 强调（石墨） | `--accent` / `--ink` | `#1d1d1f` | `#f5f5f7` | 主按钮、选中态；唯一色相是系统蓝，只用于焦点环 |
| 链接蓝 | `--blue` | `#0071e3` | `#0a84ff` | 焦点环 |
| 成功 | `--success` | `#1f7a36` | `#30d158` | 健康态、通过 |
| 警告 | `--warning` | `#b25000` | `#ff9f0a` | 待整理、提示 |
| 危险 | `--danger` | `#d70015` | `#ff453a` | 错误、删除 |
| 边线 | `--border` | `rgba(0,0,0,.08)` | `rgba(255,255,255,.08)` | 分隔线、描边 |

对比度要求：正文 ≥ 4.5:1，大字 ≥ 3:1（WCAG AA）。`--fg-subtle` 与 `--success` 的取值已按主背景与卡片背景两种情形核算达标。新增文本色时用 `design/apple-design-skill/scripts/contrast.mjs` 复核。

### 命中高亮

- 文件名命中部分保持 `--fg`，用字重区分（`HighlightedName`，`src/components/EmptyState.tsx`）。
- 片段命中不依赖硬编码背景色；如需底色，一律走 `--accent-soft` 类语义令牌。
- 浅色与深色共用同一套令牌，禁止在组件里为某个主题写死颜色。

## 2. 字号与字阶

| 层级 | 字号 / 行高 | 字重 | 用途 |
| --- | --- | --- | --- |
| 元信息 | 11px / 16px | 400 | 路径、大小、时间、徽标 |
| 正文 | 13px / 18px | 400–500 | 列表行、卡片名称 |
| 引导 | 15px / 22px | 500 | 空状态、段落引导 |
| 标题 | 20px / 24px | 600 | 卡片标题 |
| 查询 | 19px（搜索框） | 500 | 主输入 |
| 大标题 | 34px / 64px | — | 首页 hero（少用） |

字体：Inter（UI）、JetBrains Mono（元信息与路径）、Instrument Serif italic（仅引导与空状态，克制使用）。

## 3. 圆角

| 令牌 | 值 | 用途 |
| --- | --- | --- |
| `--r-small` | 4px | kbd、色板、焦点环 |
| `--r-control` | 6px | 可点击/可输入控件 |
| `--r-panel` | 10px | 瓦片、卡片、贴附面板 |
| `--r-sheet` | 12px | 居中对话框与浮层 |

圆角走 Tailwind 工具类 `rounded-small / rounded-control / rounded-panel / rounded-sheet`；禁止在组件里写 `rounded-[Npx]` 字面量。

## 4. 间距与栅格

- 基准 4px：`4 · 8 · 12 · 16 · 24 · 32 · 48 · 64`。
- 搜索栏固定在顶部；结果区在其下滚动。列表行高 52px（`FileRow`）。
- 卡片在网格内自适应列数；工具栏左为分类，右为视图与保存。

## 5. 动效

| 令牌 | 值 |
| --- | --- |
| `--ease` | `cubic-bezier(0.22, 1, 0.36, 1)` |
| `--dur-quick` | 160ms |
| `--dur-base` | 280ms |
| `--dur-slow` | 520ms |

约定：

- 进场用 `overlay-in / fade-in / card-in / rise-in / section-enter` 等既有类；不要新写散落的过渡。
- `prefers-reduced-motion: reduce` 下，`App.css` 全局把动画与过渡时长压到 0.01ms；新增 `animation` / `transition` 必须落在该覆盖范围内可被关掉。
- 加载态（`Loader2 / LoaderCircle / RefreshCw` 的 `animate-spin`）遵循同一降级：减少动态偏好时旋转停止。
- 悬浮上移、缩放等装饰性动效不得影响可点击区域与键盘焦点。

## 6. 键盘快捷键

| 按键 | 行为 | 出处 |
| --- | --- | --- |
| `Alt+Space` | 显示 / 隐藏窗口（启动器模式） | `App.tsx` 键盘处理 |
| `/` | 聚焦搜索框 | 同上 |
| `Ctrl+K` / `⌘K` | 聚焦搜索框 | 同上 |
| `↑` `↓` | 在结果间移动 | 同上 |
| `←` `→` | 进入结果后在行内移动 | 同上 |
| `Space` / `⌘Y` | 预览选中项（Quick Look） | 同上 |
| `Enter` | 打开选中文件；`Shift+Enter` 在文件夹中显示 | 同上 |
| `⌘C` | 复制选中路径（未选中文本时） | 同上 |
| `⌘A` | 全选结果 | 同上 |
| `⌘I` | 查看选中文件详情 | 同上 |
| `⌘⇧L` | 切换网格 / 列表视图 | 同上 |
| `⌘,` | 打开设置 | 同上 |
| `?` | 打开帮助 | 同上 |
| `Esc` | 有内容先清空；否则关闭弹层；启动器模式下隐藏窗口 | 同上 |
| `Tab` | 进入结果列表线性行走 | 同上 |

实现约束：

- 弹层（帮助、详情、预览、重复文件、设置、引导）自行接管键盘，`Esc` 必须可关闭。
- 焦点离开下拉后回到触发按钮；列表项用方向键循环选择，`Enter` 确认。
- 图标按钮必须带 `aria-label`；下拉/弹层带 `role` 与 `aria-label`。

## 7. 空状态与反馈

- 无结果：先给一句人话，再给可点的下一步（放宽条件、换类别）；不只写「无结果」。
- 搜索失败：显示错误摘要 + 重试按钮；错误文案来自 `errors.searchFailed`。
- 索引健康：设置页统计区按 `health`（`ok / vacuum / rebuild`）呈现建议；`ok` 仅显示就绪提示，非 `ok` 展示后端 `health_advice` 一句话。
- 进行中：索引进度由 `IndexingBanner` 承担（`role="status"` + `aria-live`）；输入不被进度条阻塞。

## 8. 可访问性基线

- 所有可聚焦控件在键盘聚焦时有可见焦点环（全局 `:focus-visible`，蓝色描边）。
- 纯图标按钮：`title` 之外必须有 `aria-label`。
- 列表/下拉：容器 `role="listbox"`，项 `role="option"` + `aria-selected`；单选组 `role="radiogroup"` / `role="radio"`。
- 对话框：根节点 `role="dialog"` + `aria-modal="true"` + `aria-label`。
- 状态播报用 `role="status"` / `aria-live="polite"`；装饰性图标 `aria-hidden`。

## 9. 平台约定（桌面端）

- 遵循桌面窗口惯例：键盘优先、指针可达、弹层不抢焦点；不照搬移动端触控规格。
- 窗口模式为普通应用窗口；启动器模式下 `Esc` / 点击外部隐藏，关闭后常驻托盘。
- 后端 Rust 侧的窗口与托盘行为不在本文件范围内；前端能确认的参数与问题记录在 `kensaku-notes/ui-review.md`。
