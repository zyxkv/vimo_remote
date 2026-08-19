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

中文默认推荐阿里开源的 [SenseVoice-Small](https://huggingface.co/FunAudioLLM/SenseVoiceSmall)，通过
[sherpa-onnx](https://k2-fsa.github.io/sherpa/onnx/sense-voice/pretrained.html) 离线运行。包装器固定普通话
`zh`、开启 ITN（标点和数字格式化），使用 INT8 模型、CPU provider 和 4 个线程；在 Jetson Orin 上这样可避免
INT8 算子在 CUDA provider 上回退。Paraformer-small INT8 是可切换的中文备选。

下面以 `zyxai` 用户和 sherpa-onnx v1.13.6 的 aarch64 CPU 运行包为例：

```bash
mkdir -p /home/zyxai/app/sherpa-onnx
cd /home/zyxai/app/sherpa-onnx

curl -fLO https://github.com/k2-fsa/sherpa-onnx/releases/download/v1.13.6/sherpa-onnx-v1.13.6-linux-aarch64-shared-cpu.tar.bz2
curl -fLO https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17.tar.bz2
curl -fLO https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-paraformer-zh-small-2024-03-09.tar.bz2

sha256sum -c <<'CHECKSUMS'
3a11e89b5a12cd1f8809e385087df7194e8463ab240cf530e5d7cc6d7b27fae7  sherpa-onnx-v1.13.6-linux-aarch64-shared-cpu.tar.bz2
7d1efa2138a65b0b488df37f8b89e3d91a60676e416f515b952358d83dfd347e  sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17.tar.bz2
CHECKSUMS

tar -xjf sherpa-onnx-v1.13.6-linux-aarch64-shared-cpu.tar.bz2
tar -xjf sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17.tar.bz2
tar -xjf sherpa-onnx-paraformer-zh-small-2024-03-09.tar.bz2
ln -sfn sherpa-onnx-v1.13.6-linux-aarch64-shared-cpu current

# 再按 Hugging Face 仓库记录校验实际模型；Paraformer 压缩包是较早的 release asset。
printf '%s  %s\n' \
  c71f0ce00bec95b07744e116345e33d8cbbe08cef896382cf907bf4b51a2cd51 \
  sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17/model.int8.onnx | sha256sum -c -
printf '%s  %s\n' \
  3ef6c19369b912f7caf3cef8e545c5ccd1a33d9d7ec792a46668dc41c4b229ec \
  sherpa-onnx-paraformer-zh-small-2024-03-09/model.int8.onnx | sha256sum -c -

install -Dm755 /home/zyxai/app/vimo_remote/scripts/xiaomi-vibe-asr ~/.local/bin/xiaomi-vibe-asr
```

默认路径是 `/home/zyxai/app/sherpa-onnx`；其他用户可设置 `XIAOMI_VIBE_SHERPA_ROOT`。单独测试时，成功的
stdout 应当只有一行识别文本：

```bash
~/.local/bin/xiaomi-vibe-asr /path/to/16k-mono-s16.wav
XIAOMI_VIBE_ASR_BACKEND=paraformer ~/.local/bin/xiaomi-vibe-asr /path/to/16k-mono-s16.wav
```

原有 Whisper 路径仍作为回退保留。需要 A/B 测试时设置
`XIAOMI_VIBE_ASR_BACKEND=whisper`；它继续读取 `~/app/whisper.cpp/build/bin/whisper-cli` 和
`~/app/whisper.cpp/models/ggml-small.bin`，也可分别用 `XIAOMI_VIBE_WHISPER_CLI`、
`XIAOMI_VIBE_WHISPER_MODEL` 覆盖。

SenseVoice 权重沿用上游的 [FunASR Model Open Source License 1.1](https://github.com/modelscope/FunASR/blob/main/MODEL_LICENSE)；分发模型文件时需保留来源和许可信息。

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
