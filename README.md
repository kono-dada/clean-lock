# Clean Lock（macOS）

Clean Lock 是一个基于 Tauri 的 macOS 清洁模式工具。点击按钮进入锁定后，会屏蔽键盘与触控板输入；同时按住左右 ⌘ 键 3 秒会显示进度并自动解锁。

## 实现原理（核心流程）

### 1) 事件拦截（键盘 + 触控板 + 功能键）
- 在 macOS 上使用 Core Graphics 的 **Event Tap**（`CGEventTapCreate`）在 HID 层拦截系统输入事件。
- 订阅的事件包括：
  - 键盘事件：`KeyDown` / `KeyUp` / `FlagsChanged`
  - 鼠标/触控板事件：移动、点击、拖拽、滚动
  - **SystemDefined**（媒体键/音量/亮度等顶排功能键）
- 回调中对所有输入返回 **null event**（`NULL CGEventRef`），达到“截断事件不再下发”的效果，从而锁住键盘与触控板。

### 2) 解锁检测（左右 ⌘ 长按 3 秒）
- 事件回调里仅对 `FlagsChanged` 做轻量状态更新：
  - 读取 `KEYBOARD_EVENT_KEYCODE` 判断左/右 ⌘ 是否按下
  - 同时按下时记录 `both_since` 起始时间
- 另起一个轻量线程每 50ms 检测持续时间，计算进度（0~1），并在达到 3 秒时触发解锁。

### 3) 事件驱动 UI（前端同步显示）
- Rust 侧通过 `app.emit` 向前端发送：
  - `lock-state`：锁定/解锁状态
  - `lock-progress`：解锁长按进度
- 前端监听事件实时更新按钮、状态指示灯和进度条。

### 4) 运行循环与生命周期
- Event Tap 需要运行在 `CFRunLoop` 中，因此后台线程会创建 runloop source 并持续运行。
- 解锁时停止 runloop，并回收线程资源，避免资源泄漏。

## 权限说明
首次运行需要在系统设置中授予权限，否则无法创建事件监听：
- 系统设置 → 隐私与安全性 → **输入监控**
-（建议同时勾选）系统设置 → 隐私与安全性 → **辅助功能**

## 代码入口
- Rust：`src-tauri/src/lib.rs`
- 前端：`src/main.ts`、`index.html`、`src/styles.css`

## 运行
在项目根目录执行（按你的包管理器选择其一）：
```bash
npm run tauri dev
# 或 pnpm / yarn / bun 对应命令
```

