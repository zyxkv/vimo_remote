# Xiaomi Vibe（Rust）

把 **小米蓝牙语音遥控器 2 Pro / RC003** 做成后台输入设备：不占终端、跨 macOS / Linux / Windows 11。

USB-C **只能充电**。按键走蓝牙 HID（VID `0x2717` PID `0x32B8`），语音走 ATVV GATT。

## 运行

```bash
cargo run --release
```

程序会打开一个 Tauri 悬浮窗口，并在后台监听遥控器：

1. **连接状态**
2. **Cursor 快捷键**
3. **三维遥控**：方向键 = X/Y，音量± = Z

Linux 按键注入使用 X11，需要从已登录的图形会话启动；不要把 GUI 当作 root system service 运行。

```bash
# macOS / Linux 后台
nohup ./target/release/xiaomi-vibe >/tmp/xiaomi-vibe.log 2>&1 &
```

Windows 发布版不弹控制台（`windows_subsystem = "windows"`）。

## 配对

遥控器 **同时按住 主页 + 菜单** 直到灯闪。

| 系统 | 去哪连 |
| --- | --- |
| macOS | 系统设置 → 蓝牙 → 小米蓝牙语音遥控器 |
| Windows 11 | 设置 → 蓝牙和其他设备 → 添加设备 |
| Linux | `bluetoothctl scan on` / `pair`，用户加入 `input` 组 |

HID 状态变绿后按键生效。Linux 配对和信任设备需要在系统蓝牙设置或 `bluetoothctl` 中完成。
运行用户还需要读取 RC003 的 `/dev/input/event*`；程序会先在打开的文件描述符上复核 Bluetooth/VID/PID，再用 `EVIOCGRAB` 独占该设备，防止原始 Assistant/Search 键与配置映射同时进入桌面应用。独占只作用于 Bluetooth VID `2717` / PID `32B8`，进程退出、设备编号变化或遥控器断开时自动释放。Linux 上需要保留的按键都应写入 `cursor_map`；方向键和音量键已有默认映射。

## 三维遥控（机器人 / 无人机 / 机械臂 / 3D 打印机）

模式选 **三维遥控 XYZ**。按住方向键/音量键时，向 `127.0.0.1:9870`（可改）发 UDP。

JSON（默认）：

```json
{"schema":"xiaomi-vibe-teleop/v1","device":"rc003","vx":0.0,"vy":1.0,"vz":0.0,"protocol":"json","ts_ms":0}
```

| 遥控器 | 轴 |
| --- | --- |
| 右 / 左 | +X / −X |
| 上 / 下 | +Y / −Y |
| 音量+ / 音量− | +Z / −Z |

G-code 协议会发相对点动：

```
G91
G0 X0.000 Y1.000 Z0.000 F600
```

接收端示例：

```bash
python3 -c "import socket;s=socket.socket(socket.AF_INET,socket.SOCK_DGRAM);s.bind(('0.0.0.0',9870));
while True:
 d,a=s.recvfrom(4096); print(a, d.decode())"
```

把 `vx,vy,vz` 接到 ROS Twist、MAVLink 速度、机械臂笛卡尔增量或打印机 jog 即可。

## Cursor 映射

默认：OK=Enter，主页=Meta+L，菜单=Meta+I，返回=Esc。Linux 上建议先把 Meta 组合改成安全的 Ctrl 组合。

## Linux 离线语音

语音键通过 BlueZ GATT 接收 ATVV IMA-ADPCM 音频，不会出现在 PulseAudio/ALSA 的麦克风列表。程序把音频统一成 16 kHz 单声道 WAV，再调用配置中的 ASR 命令；`{wav}` 会替换为私有临时文件路径。

推荐使用 CUDA 版 `whisper.cpp`：

```bash
git clone --branch v1.9.2 --depth 1 https://github.com/ggml-org/whisper.cpp ~/app/whisper.cpp
cmake -S ~/app/whisper.cpp -B ~/app/whisper.cpp/build \
  -DGGML_CUDA=ON -DCMAKE_CUDA_ARCHITECTURES=87 -DCMAKE_BUILD_TYPE=Release
cmake --build ~/app/whisper.cpp/build --config Release -j8
bash ~/app/whisper.cpp/models/download-ggml-model.sh small
install -Dm755 scripts/xiaomi-vibe-asr ~/.local/bin/xiaomi-vibe-asr
```

然后在 Linux 配置中设置：

```text
/home/USER/.local/bin/xiaomi-vibe-asr {wav}
```

识别在独立线程中运行，临时 WAV 权限为 `0600`，完成或报错后会删除。留空时不会调用 ASR。

## 配置

`~/Library/Application Support/xiaomi-vibe/config.json`（Linux: `~/.config/xiaomi-vibe/`，Windows: `%APPDATA%\xiaomi-vibe\`）

## 依赖

- Rust 1.88+
- 系统蓝牙 + HID 权限（macOS：输入监控）
- Linux：BlueZ、`libudev`、WebKitGTK 4.1、GTK 3、`libxdo`

`xiaomi_vibe/` 下的 Python 原型仍可参考，主程序是本 Rust crate。
