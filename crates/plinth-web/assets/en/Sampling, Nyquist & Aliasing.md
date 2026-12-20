---
topic: Digital Audio
status: Reviewed
date: 2026-11-28
tags:
  - Sampling
  - DSP
  - Nyquist
  - PCM
reviewed: true
---

# Sampling, Nyquist & Aliasing

> [!NOTE]
> Converting continuous air pressure into discrete PCM requires sampling in time ($f_s > 2B$) and quantizing in amplitude ($N$-bit depth + TPDF dither). See also [[Harmonic Series & Temperament]] and [[Zero-Allocation Biquad Filter in Rust]].

A continuous signal $x(t)$ with bandwidth $B$ is completely determined by samples $x[n] = x(n / f_s)$ whenever $f_s > 2B$; energy above $f_s / 2$ folds back as aliasing $f_{\text{alias}} = |f - k f_s|$, while uniform $N$-bit quantization bounds dynamic range via $\mathrm{SQNR}_{\text{dB}} \approx 6.02 N + 1.76\text{ dB}$:

$$
f_s > 2 B, \qquad f_{\text{alias}} = \left| f - k f_s \right|, \qquad \mathrm{SQNR}_{\text{dB}} \approx 6.02 N + 1.76\text{ dB}
$$

```mermaid
flowchart LR
  M["Condenser Mic"] -->|"Low-Z Balanced"| P["Class-A Preamp"]
  P -->|"Analog LPF"| ADC["ΔΣ ADC"]
  ADC -->|"Decimation"| DSP["64-bit DSP"]
  DSP -->|"Noise Shaping"| DAC["Oversampled DAC"]
  DAC --> MON["Monitors"]
```

| Format | Sample Rate | Bit Depth | Theoretical SQNR | Stereo Bitrate | Typical Role |
| --- | :---: | :---: | :---: | :---: | --- |
| Red Book CD | 44.1 kHz | 16-bit | 98.1 dB | 1,411 kbps | Consumer distribution |
| Broadcast / Film | 48.0 kHz | 24-bit | 146.2 dB | 2,304 kbps | Video sync & studio tracking |
| High-Rate Tracking | 96.0 kHz | 24-bit | 146.2 dB | 4,608 kbps | Nonlinear DSP & pitch headroom |
| Internal Mix Bus | 48–96 kHz | 64-bit float | > 300 dB | — | Summing & [[Zero-Allocation Biquad Filter in Rust]] |

## 1. Strict Nyquist Bounds & Aliasing Fold-Back

Notice the strict inequality ($>$ rather than $\ge$). At exactly $f = f_s / 2$, a sine wave $\sin(2\pi f t + \phi)$ sampled at phase $\phi = 0$ produces all zeros. In real hardware, an analog **anti-aliasing low-pass filter** needs a finite transition band between the upper audible edge ($20\text{ kHz}$) and the Nyquist frequency ($22.05\text{ kHz}$ at $44.1\text{ kHz}$).

When energy above $f_s / 2$ reaches the sampler without attenuation, it reflects around integer multiples $k f_s$ into the audible baseband as anharmonic mirror tones. If an overdriven guitar amp or naive soft-clipper generates a $26\text{ kHz}$ harmonic inside a $44.1\text{ kHz}$ session without oversampling, that harmonic folds down to $|26{,}000 - 44{,}100| = 18{,}100\text{ Hz}$, and a $35\text{ kHz}$ partial folds straight into $9{,}100\text{ Hz}$ right in vocal presence.

## 2. Why Red Book CD Chose 44,100 Hz

The seemingly awkward number `44,100` was not picked for acoustic mysticism; it solved an engineering constraint in **1979–1982**. Before affordable hard drives existed, Sony and Philips stored early PCM prototypes on **U-matic helical-scan video tape** via PCM adaptors (such as the Sony PCM-1600). Audio words had to fit cleanly inside existing television horizontal scan lines:

- **NTSC (525 lines, 60 Hz field rate)**: With 35 vertical-blanking lines removed, 490 active lines remained per frame ($245$ per field). Packing 3 stereo sample pairs per line yielded $245 \times 60 \times 3 = 44{,}100\text{ Hz}$.
- **PAL (625 lines, 50 Hz field rate)**: Removing blanking left 588 active lines per frame ($294$ per field). Packing 3 sample pairs per line yielded $294 \times 50 \times 3 = 44{,}100\text{ Hz}$ as well.

Mathematically, $44{,}100 = 2^2 \times 3^2 \times 5^2 \times 7^2$, making it uniquely compatible with both 50 Hz and 60 Hz television standards while leaving a $2.05\text{ kHz}$ transition guard band above $20\text{ kHz}$.

## 3. Quantization Noise, SQNR & TPDF Dither

An $N$-bit uniform linear PCM quantizer divides full scale $[-1, +1]$ into $2^N$ levels of step size $\Delta = 2^{1-N}$. Assuming the quantization error is uniformly distributed across $[-\Delta/2, +\Delta/2]$ (valid for busy, complex signals or properly dithered material), the error variance is $\sigma_q^2 = \Delta^2 / 12$, giving the theoretical **Signal-to-Quantization-Noise Ratio** ceiling ($6.02N + 1.76\text{ dB}$).

> [!TIP]
> Always apply **TPDF (Triangular Probability Density Function) dither** when truncating 32-bit/64-bit float mixes down to 16-bit PCM. Without dither, low-level reverb tails turn into correlated harmonic distortion instead of smooth, low-level analog-like hiss.

## 4. Anatomy of a 44-Byte RIFF/WAVE PCM Header

Every uncompressed `.wav` file begins with a deterministic 44-byte binary header before raw interleaved sample frames start at byte offset `44`:

```mermaid
packet-beta
  title Standard 44-Byte RIFF/WAVE PCM Header (352 bits)
  0-31: "ChunkID ('RIFF')"
  32-63: "ChunkSize (File - 8)"
  64-95: "Format ('WAVE')"
  96-127: "Subchunk1ID ('fmt ')"
  128-159: "Subchunk1Size (16)"
  160-175: "AudioFormat (1=PCM)"
  176-191: "NumChannels (2)"
  192-223: "SampleRate (48000)"
  224-255: "ByteRate"
  256-271: "BlockAlign"
  272-287: "BitsPerSample (24)"
  288-319: "Subchunk2ID ('data')"
  320-351: "Subchunk2Size (Payload)"
```

## 6. Practical Studio Guidelines

1. **Track at `48 kHz / 24-bit` by default**: Plenty of headroom above the $-130\text{ dBu}$ analog thermal noise floor of even the quietest preamp, with clean integer frame alignment for video.
2. **Use oversampling inside nonlinear plugins**: Saturators, wavefolders, and soft clippers create harmonics at $3f, 5f, 7f$; $4\times$ or $8\times$ internal oversampling keeps those partials from reflecting off Nyquist.
3. **Leave $-1.0\text{ dBTP}$ ceiling on masters**: Inter-sample peaks between discrete samples can clip cheap DAC reconstruction stages even when sample values never exceed `0.0 dBFS`—see [[Loudness Standards & LUFS]].
