---
topic: 音频 DSP
status: 已验证
date: 2026-12-01
tags:
  - Rust
  - DSP
  - 双二阶滤波器
  - 实时音频
reviewed: true
---

# 用 Rust 实现零分配双二阶（Biquad）滤波器与数值稳定性

> [!NOTE]
> 在实时音频回调线程中（例如 `48 kHz` 下 `64` 样本缓冲，硬截止时间仅 `1.33 ms`），任何堆内存分配、互斥锁等待或系统调用都可能导致灾难性爆音断流。所有滤波核都必须在栈上以确定性 `O(1)` 耗时运行。延伸阅读：[[采样定理、量化噪声与混叠]] 与 [[减法、FM 与波表合成机制]]。

无论是搭建调音台参数均衡器、设计 `4` 阶 Linkwitz–Riley 低音炮分频器，还是实现 [[响度标准与 LUFS 演进]] 中的两级 K 加权曲线，数字音频里最核心的基础积木都是**二阶 IIR 双二阶滤波器**（Biquad Filter）。

## 一、双线性变换与直接型结构选型

从连续域模拟原型传递函数 $H(s)$ 出发，**双线性变换**通过频率预畸变把连续 $s$ 平面无混叠地映射到离散 $z$ 平面单位圆上：

$$
H(z) = \frac{b_0 + b_1 z^{-1} + b_2 z^{-2}}{1 + a_1 z^{-1} + a_2 z^{-2}}, \qquad \omega_0 = 2\pi \frac{f_c}{f_s}, \qquad \alpha = \frac{\sin \omega_0}{2Q}
$$

在工程实现中，两种经典拓扑各有明确分工：

- **Direct Form I**（`DF-I`）：保留四组延迟状态（`x1, x2, y1, y2`）。由于前馈零点先于反馈极点计算，剧烈调制截止频率时内部累加器不会出现剧烈增益尖峰，极适合快包络或 LFO 扫频的合成器滤波。
- **Transposed Direct Form II**（`TDF-II`）：只需两组状态寄存器（`z1, z2`），省去一半状态搬运，且在极低截止频率（`20–80 Hz @ 96 kHz`）下极点紧贴 $z = 1$ 时具备更优的浮点精度表现。

## 二、栈分配 `Biquad` Rust 核心实现

下方代码采用 `f64` 内部状态寄存器消除超低频舍入噪声，并加入次正规数（Denormal）清零保护以防止静音尾音拖慢 CPU 流水线：

```rust
/// 转置直接 II 型二阶 IIR 双二阶滤波器（内部采用 `f64` 状态寄存器）。
#[derive(Debug, Clone, Copy)]
pub struct Biquad {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    z1: f64,
    z2: f64,
}

impl Biquad {
    /// 按 Robert Bristow-Johnson Cookbook 公式构造 12 dB/oct 谐振低通滤波器。
    pub fn low_pass(sample_rate: f64, cutoff_hz: f64, q: f64) -> Self {
        let clamped_hz = cutoff_hz.clamp(10.0, sample_rate * 0.45);
        let w0 = std::f64::consts::TAU * clamped_hz / sample_rate;
        let cos_w0 = w0.cos();
        let alpha = w0.sin() / (2.0 * q.max(0.1));

        let a0_inv = 1.0 / (1.0 + alpha);
        let b1 = (1.0 - cos_w0) * a0_inv;
        let b0 = b1 * 0.5;
        let a1 = (-2.0 * cos_w0) * a0_inv;
        let a2 = (1.0 - alpha) * a0_inv;

        Self { b0, b1, b2: b0, a1, a2, z1: 0.0, z2: 0.0 }
    }

    #[inline(always)]
    pub fn process_sample(&mut self, input: f32) -> f32 {
        let x = f64::from(input);
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        // 清零低于 1e-18 的次正规数，避免静音衰减拖尾触发 CPU 性能断崖。
        if self.z1.abs() < 1e-18 { self.z1 = 0.0; }
        if self.z2.abs() < 1e-18 { self.z2 = 0.0; }
        y as f32
    }
}
```

## 三、实时音频引擎验收清单

- [x] `process_sample` 与 `process_block` 内零堆分配（无 `Vec::push`、`Box`、`format!`）
- [x] 状态累加器全部使用 `f64`，消除 `40 Hz` 以下极限环量化噪声
- [x] 截止频率严格钳位在 `0.45 * sample_rate` 下方，避免双线性畸变发散
- [x] 静音尾音加入 `1e-18` 次正规数（Denormal）清零保护
- [ ] 为实时自动化扫频补充单极点或逐样本系数平滑插值（消除拉链噪声）
- [ ] 在 `64` 样本缓冲区下跑通 `cargo xtask bench` 脉冲响应回归

## 四、可复现纯律三和弦 WAV 测试音脚本

不依赖任何宿主软件即可生成一段 `48 kHz / 16-bit` 纯律 `A4` 大三和弦（`440 Hz`、`550 Hz` = $5:4$、`660 Hz` = $3:2$）测试文件用于校验滤波器滚降斜率：

```python
import math, struct, wave

sr, dur, amp = 48000, 2.0, 0.25
freqs = (440.0, 550.0, 660.0)
with wave.open("just_triad_a4.wav", "wb") as w:
    w.setnchannels(1); w.setsampwidth(2); w.setframerate(sr)
    frames = bytearray()
    for n in range(int(sr * dur)):
        env = min(1.0, n / 480.0, (sr * dur - n) / 960.0)
        s = sum(math.sin(2.0 * math.pi * f * n / sr) for f in freqs) / len(freqs)
        frames += struct.pack("<h", int(max(-1.0, min(1.0, s * amp * env)) * 32767))
    w.writeframes(frames)
```
