---
topic: Audio DSP
status: Verified
date: 2026-12-01
tags:
  - Rust
  - DSP
  - Biquad
  - Real-Time
reviewed: true
---

# Zero-Allocation Biquad Filter in Rust & Numerical Stability

> [!NOTE]
> Inside a real-time audio callback (`64` samples at `48 kHz` = `1.33 ms` deadline), memory allocation, mutex locks, or system calls can trigger catastrophic buffer underruns. Every filter kernel must live on the stack in deterministic `O(1)` time. See also [[Sampling, Nyquist & Aliasing]] and [[Subtractive, FM & Wavetable Synthesis]].

Whether implementing a mixing console parametric equalizer, a `4th`-order Linkwitz–Riley subwoofer crossover, or the two-stage K-weighting curve in [[Loudness Standards & LUFS]], the workhorse building block of digital audio is the **second-order IIR biquad filter**.

## 1. Bilinear Transform & Direct Form Selection

Starting from an analog prototype transfer function $H(s)$, the **bilinear transform** maps the continuous $s$-plane cleanly onto the discrete $z$-plane unit circle without aliasing:

$$
H(z) = \frac{b_0 + b_1 z^{-1} + b_2 z^{-2}}{1 + a_1 z^{-1} + a_2 z^{-2}}, \qquad \omega_0 = 2\pi \frac{f_c}{f_s}, \qquad \alpha = \frac{\sin \omega_0}{2Q}
$$

Two implementation topologies dominate studio plugins:

- **Direct Form I (`DF-I`)**: Maintains four delay states (`x1, x2, y1, y2`). Because feedforward zeros run before feedback poles, internal accumulators never experience huge gain peaks during rapid cutoff sweeps—making `DF-I` remarkably resilient under fast LFO modulation, though less accurate for fixed-point arithmetic.
- **Transposed Direct Form II (`TDF-II`)**: Requires only two state registers (`z1, z2`), saving half the memory traffic and exhibiting superior floating-point precision near low cutoff frequencies (`20–80 Hz` at `96 kHz`) where poles crowd extremely close to $z = 1$.

## 2. Stack-Allocated `Biquad` Kernel in Rust

Below is a clean, `#[inline]`-friendly `TDF-II` implementation using `f64` state accumulators to prevent coefficient rounding noise at sub-bass frequencies, plus a tiny Python/Rust test-tone generator for verifying cutoff slope:

```rust
/// Transposed Direct Form II second-order IIR biquad filter (`f64` internal state).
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
    /// Designs a 12 dB/oct resonant low-pass filter using Robert Bristow-Johnson's cookbook.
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
        // Flush denormals below 1e-18 to keep x86/ARM pipeline fast on silent tails.
        if self.z1.abs() < 1e-18 { self.z1 = 0.0; }
        if self.z2.abs() < 1e-18 { self.z2 = 0.0; }
        y as f32
    }
}
```

## 3. Real-Time Audio Engine Verification Checklist

- [x] Zero heap allocations (`Vec::push`, `Box`, `format!`) inside `process_sample` or `process_block`
- [x] Double-precision (`f64`) state registers to suppress sub-`40 Hz` limit-cycle quantization noise
- [x] Cutoff clamped safely below `0.45 * sample_rate` to prevent bilinear frequency-warping blowups
- [x] Subnormal / denormal guard (`1e-18`) applied on quiet reverb and filter decay tails
- [ ] Per-sample linear or one-pole coefficient smoothing for zipper-free real-time cutoff automation
- [ ] Automated impulse-response check against `cargo xtask bench` under `64`-sample buffer loads

## 4. Reproducible Just-Intonation Triad Test-Tone Script

When testing filter resonance or verifying speaker crossover polarity without commercial DAW plugins, generate a pure `48 kHz / 16-bit` Just-Intonation `A4` major triad (`440 Hz`, `550 Hz` = $5:4$, `660 Hz` = $3:2$) directly to `.wav`:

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
