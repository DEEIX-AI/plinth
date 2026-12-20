---
topic: Signal Analysis
status: Reviewed
date: 2026-11-22
tags:
  - FFT
  - STFT
  - Spectrogram
  - Windowing
reviewed: true
---

# STFT & Window Functions: Time–Frequency Uncertainty in Audio

> [!NOTE]
> A Fourier transform across an entire three-minute track collapses time completely: it tells you *which* frequencies occurred, never *when* a snare hit or vibrato swell happened. Musical spectrograms require the **Short-Time Fourier Transform (STFT)**—and with it, an unavoidable trade-off between pitch resolution and transient sharpness.

When inspecting an acoustic recording—whether hunting for a `60 Hz` mains hum, checking if a piano string exhibits stretch inharmonicity ([[Harmonic Series & Temperament]]), or auditing aliasing fold-back ([[Sampling, Nyquist & Aliasing]])—the spectrogram is only as honest as the window size $N$ and window shape $w[n]$ chosen before computing the FFT.

## 1. Discrete STFT and the Gabor Uncertainty Limit

The discrete Short-Time Fourier Transform slides a finite analysis window $w[n]$ of length $N$ along the signal $x[n]$ in hop increments $H$:

$$
X[m, k] = \sum_{n=0}^{N-1} x[n + mH] \, w[n] \, e^{-j 2\pi k n / N}
$$

Each frequency bin $k$ has center frequency $f_k = k \cdot \frac{f_s}{N}$, giving a constant linear bin spacing $\Delta f = f_s / N$. Meanwhile, temporal localization spans roughly the window duration $\Delta t \approx N / f_s$. Because time and frequency are Fourier duals, the **Heisenberg–Gabor uncertainty principle** forbids making both arbitrarily sharp at once:

$$
\Delta t \cdot \Delta f \;\ge\; \frac{1}{4\pi}
$$

At a sample rate of $f_s = 48{,}000\text{ Hz}$:

- **Short window ($N = 512$)**: Duration is $10.7\text{ ms}$ (tight enough to isolate drum transients and pick attacks), but bin spacing widens to $93.75\text{ Hz}$—completely unable to separate `E2` ($82.4\text{ Hz}$) from `F2` ($87.3\text{ Hz}$) or `G2` ($98.0\text{ Hz}$).
- **Long window ($N = 8192$)**: Bin spacing sharpens to $5.86\text{ Hz}$ (easily resolving low bass intervals), yet each frame smears across $170.7\text{ ms}$—longer than a sixteenth note at `120 BPM` (`125 ms`).

This linear-grid constraint explains why professional mastering analyzers and pitch trackers use **multi-resolution STFTs** or **Constant-Q Transforms (CQT)** whose window length scales inversely with frequency ($\Delta f / f = \text{const}$), matching how the human cochlea hears musical octaves.

## 2. Spectral Leakage & Window Shapes

Slicing an arbitrary audio snippet without tapering its ends introduces step discontinuities at frame boundaries. In the frequency domain, multiplying $x[n]$ by a rectangular boxcar window convolves the true spectrum with a $\operatorname{sinc}$ kernel whose sidelobes decay slowly (`-13 dB` first sidelobe), flooding quiet nearby bins with artificial "skirts."

Tapering the frame smoothly to zero at both edges suppresses sidelobes at the expense of widening the main frequency lobe:

| Window Function | Main Lobe Width (bins) | Highest Sidelobe | Sidelobe Roll-Off | Recommended Audio Use Case |
| --- | :---: | :---: | :---: | --- |
| Rectangular (Boxcar) | $2$ | $-13\text{ dB}$ | $-6\text{ dB/oct}$ | Synchronous test tones matching exact FFT bins only |
| Hann (Raised Cosine) | $4$ | $-31.5\text{ dB}$ | $-18\text{ dB/oct}$ | General-purpose spectrograms, phase vocoders, overlap-add |
| Hamming | $4$ | $-42.7\text{ dB}$ | $-6\text{ dB/oct}$ | Narrowband speech formants (non-zero endpoints limit COLA) |
| Blackman–Harris (4-term) | $8$ | $-92.0\text{ dB}$ | $-6\text{ dB/oct}$ | THD+N converter testing & ultra-clean harmonic floors |
| Kaiser ($\beta = 8.6$) | Tunable ($\approx 5.5$) | $-60\text{ dB}$ | Tunable | Polyphase resampling filters & custom FIR brickwall design |

> [!TIP]
> Notice the **Hann** window's $-18\text{ dB/oct}$ asymptotic roll-off compared with Hamming's $-6\text{ dB/oct}$. Even though Hamming has a lower first sidelobe (`-42.7 dB` vs `-31.5 dB`), Hann decays far more cleanly across distant bins and satisfies the **COLA (Constant Overlap-Add)** condition cleanly at `50%` or `75%` overlap.

## 3. Overlap, Zero-Padding & Phase Reconstruction

1. **75% Overlap ($H = N / 4$)**: Essential whenever spectral processing modifies bin magnitudes or phases (spectral denoisers, time-stretching). With a Hann window, summing shifted frames at `75%` overlap yields a perfectly flat constant gain without amplitude modulation.
2. **Zero-Padding ($2\times$ or $4\times$)**: Appending zeros after applying the window $w[n]$ interpolates additional frequency bins between true DFT samples. It **never improves actual two-tone resolution** (which remains locked to window duration), yet produces smooth peak shapes for parabolic pitch interpolation.
3. **Analytic Phase Vocoder Tracking**: Estimating instantaneous frequency from frame-to-frame phase differences $\Delta \phi_k$ recovers sub-bin pitch accuracy far sharper than $f_s / N$—crucial for tracking guitar bends, vocal vibrato, and stretched piano partials.
