---
topic: Metering & Mastering
status: Published
date: 2026-11-19
tags:
  - LUFS
  - Mastering
  - Metering
  - Psychoacoustics
reviewed: true
---

# Loudness Standards: From 1939 VU Meters to ITU-R BS.1770 / LUFS

> [!NOTE]
> Digital peak meters tell you whether a converter clips; they tell you almost nothing about how loud a mix actually sounds. Modern loudness metering bridges electrical voltage and human auditory integration through **K-weighting** and **gated LUFS integration**.

For decades, studio engineers mixed into analog **VU (Volume Unit)** meters standardized in **1939** (`ANSI C16.5`) by Bell Labs, CBS, and NBC. A VU needle uses a deliberate `300 ms` rise and decay ballistic time constant—sluggish enough to ignore `5 ms` snare cracks while tracking the perceived weight of vocals and bass guitars. Once digital audio workstations replaced VU needles with sample-accurate `dBFS` bar graphs, the "Loudness War" exploited the gap between instantaneous peaks and perceived power: brickwall limiters shaved every transient flat, pushing RMS energy upward until dynamic range collapsed to `3–4 dB`.

## 1. The Two-Stage K-Weighting Filter

To quantify perceived loudness consistently across speech, classical symphonies, and electronic sub-bass, the **ITU-R BS.1770** specification (adopted in Europe as **EBU R128** and in North America as **ATSC A/85**) routes each channel through a two-stage **K-weighting** curve before computing mean-square energy:

1. **Stage 1 — Acoustic Head-Sphere High Shelf (`+4 dB` above `~1.5 kHz`)**: Models acoustic diffraction and pressure buildup around a human head in a stereo soundfield.
2. **Stage 2 — RLB High-Pass Filter (`~38 Hz`, 2nd-order Butterworth)**: Rolls off sub-audible rumble and heavy `20–30 Hz` room pressure that carries huge electrical energy but contributes comparatively little perceived loudness at conversational listening levels.

For multi-channel audio, surround channels (`Ls`, `Rs`) receive a `+1.5 dB` (`1.41×` power) directional weight because sounds arriving from the sides excite the ear canal more strongly than frontal sources:

$$
\text{LUFS} = -0.691 + 10 \log_{10}\!\left( \sum_{i} G_i \cdot z_i \right)
$$

where $z_i$ is the mean-square K-weighted signal energy of channel $i$ and $G_i$ is its directional channel weight ($1.0$ for `L`, `R`, `C`; $1.41$ for surrounds; LFE excluded).

## 2. Momentary, Short-Term & Dual-Gated Integration

A single track may drift from whispered acoustic guitar (`-28 LUFS`) to an explosive chorus (`-9 LUFS`). BS.1770 defines three complementary time windows plus **Loudness Range (LRA)**:

- **Momentary (`M`, `400 ms` sliding window)**: Tracks fast musical phrases, punchy bass drops, and vocal syllables without single-sample transient jitter.
- **Short-Term (`S`, `3.0 s` sliding window)**: Smooths bar-to-bar dynamics; ideal for checking whether a chorus genuinely lifts above the preceding verse.
- **Integrated (`I`, whole program with dual gating)**: Prevents long silent intros or ambient fades from artificially dragging down the song's official loudness score. A first **absolute gate** discards blocks quieter than `-70 LUFS`, and a second **relative gate** discards blocks more than `10 LU` below the un-gated average.

## 3. True Peak (`dBTP`) & Inter-Sample Overs

Even if every discrete PCM sample sits strictly at or below `-0.1 dBFS`, the continuous analog waveform reconstructed between samples can swing several decibels higher—especially during fast `10–18 kHz` hi-hats or square-ish clipped waveforms. When lossy codecs (`AAC`, `Ogg Vorbis`, `Opus`) re-encode a `0.0 dBFS` hyper-compressed master, codec phase shifts routinely push peaks to `+1.5` or `+2.5 dBTP`, causing audible harshness in consumer earbuds. Measuring **True Peak** requires $4\times$ oversampling (`192 kHz` for a `48 kHz` session) before peak detection.

## 4. Platform Normalization Reference Targets

| Destination / Platform | Integrated Target | True Peak Limit | Normalization Behavior | Mastering Strategy |
| --- | :---: | :---: | --- | --- |
| EBU R128 (Broadcast) | `-23.0 LUFS` | `-1.0 dBTP` | Strict compliance | Preserve full macro-dynamics (`LRA 8–15 LU`) |
| Apple Music (Sound Check) | `-16.0 LUFS` | `-1.0 dBTP` | Album / track turn-down only | Ideal sweet spot for punchy dynamic mixes |
| Spotify (Standard) | `-14.0 LUFS` | `-1.0 dBTP` | Turns down louder; gently limits quieter | Avoid chasing `-6 LUFS` if transients suffer |
| YouTube | `-14.0 LUFS` | `-1.0 dBTP` | Turns down louder; never turns up | Keep `-1.0 dBTP` margin for AAC transcode |
| Club / DJ Electronic Master | `-8.5 to -7.0 LUFS` | `-0.8 dBTP` | Often played un-normalized | Use parallel clipping + saturation ([[Analog Tape Saturation & Transformers]]) |

> [!TIP]
> Loudness normalization does **not** force you to mix at `-14 LUFS`. A well-balanced `-9.5 LUFS` rock or pop master that relies on crisp bus compression and harmonic saturation will simply be turned down by `4.5 dB` on streaming platforms while retaining its dense harmonic glue—whereas an over-limited `-5 LUFS` brickwall master often sounds smaller and flatter once level-matched against dynamic tracks.
