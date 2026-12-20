---
topic: Sound Design & Synthesis
status: Published
date: 2026-11-25
tags:
  - Synthesis
  - Moog
  - FM
  - DX7
  - Wavetable
reviewed: true
---

# Subtractive, FM & Wavetable Synthesis: Spectral Sculpting Paradigms

> [!NOTE]
> Every hardware synthesizer architecture solves the same problem from an opposite angle: **how to generate rich harmonic sidebands without exhausting analog transistors or early 1980s silicon**. See also [[Harmonic Series & Temperament]] and [[Zero-Allocation Biquad Filter in Rust]].

Electronic timbre design falls into three enduring lineages—**subtractive filtering** (Bob Moog, 1964), **frequency modulation** (John Chowning & Yamaha DX7, 1983), and **scanning wavetables** (Wolfgang Palm's PPG Wave, 1981). Knowing what each topology produces in the frequency domain immediately cuts guesswork out of synth sound design.

## 1. Subtractive Synthesis & the Moog 24 dB/Oct Ladder Filter

Subtractive synthesis starts with harmonically saturated geometric waveforms—sawtooths containing all integer harmonics ($1/n$) and pulse waves containing controllable even/odd ratios—and carves away unwanted brightness using a voltage-controlled low-pass filter (VCF) shaped by `ADSR` envelopes.

Patented by **Robert Moog** in **1965** (debuting in the **Moog Modular 900** and **Minimoog Model D** of **1970**), the four-stage transistor ladder places matched `NPN` transistor pairs in series as voltage-variable resistors against four capacitors:

- **24 dB/octave (`4-pole`) slope**: Rapidly attenuates upper harmonics above cutoff $f_c$, lending bass patches extraordinary weight and vocal presence.
- **Self-oscillation & bass drop**: Feeding inverted output back to the input (`Resonance` / `Emphasis`) narrows a sharp peak at $f_c$ until the filter sings as a pure sine wave—while inherent phase shift causes fundamental bass frequencies to drop slightly in amplitude as resonance rises (a quirk later preserved deliberately in acid basslines like the Roland TB-303).

## 2. Digital FM Synthesis: Chowning & the 1983 Yamaha DX7

In **1967–1973**, Stanford composer **John Chowning** discovered that modulating one audio-rate sine oscillator (the **Carrier**, frequency $f_c$) by a second sine oscillator (the **Modulator**, frequency $f_m$) at high modulation index $\beta$ spawns an intricate cascade of upper and lower sidebands:

$$
y(t) = A \sin\!\big(2\pi f_c t + \beta \sin(2\pi f_m t)\big) = A \sum_{n=-\infty}^{\infty} J_n(\beta) \sin\!\big(2\pi (f_c + n f_m) t\big)
$$

where $J_n(\beta)$ are **Bessel functions of the first kind**. When the frequency ratio $f_m / f_c$ is a simple integer (`1:1`, `2:1`, `3:1`), every sideband lands cleanly on harmonic multiples, creating brass swells, woody marimbas, and glassy Rhodes tines; when $f_m / f_c$ is irrational (such as `1 : 1.414`), sidebands become inharmonic, yielding metallic bells, gongs, and bowed cymbals.

Licensed by Yamaha and released in **1983**, the **DX7** stacked six sine operators across 32 routing **Algorithms**, defining 1980s pop ballads overnight because clean digital phase modulation reproduced snappy metallic attacks impossible with analog oscillators.

## 3. Band-Limited Wavetable Scanning

Instead of locking an oscillator to static sawtooth or triangle shapes, **PPG Wave (1981)** and modern hybrid wavetable engines store an ordered sequence of `64–256` single-cycle waveforms (each `2048` samples long) and sweep a `Position` modulator smoothly across frames.

To prevent upper harmonics in complex tables from folding below Nyquist when played in high octaves ([[Sampling, Nyquist & Aliasing]]), modern engines pre-compute **FFT-trimmed mipmaps**—storing separate band-limited tables for each octave or half-octave so `C6` drops harmonics above `20 kHz` before interpolation ever occurs.

## 4. Synthesis Paradigms at a Glance

| Architecture | Landmark Instrument | Spectral Generation | Defining Musical Strengths | Aliasing / Artifact Watchout |
| --- | --- | --- | --- | --- |
| **Analog Subtractive** | Minimoog Model D (1970) | Rich oscillator → `24 dB/oct` VCF | Thick bass, brassy pads, tactile sweeps | Drive saturation in digital emulations needs `4×` oversampling |
| **Phase-Modulated FM** | Yamaha DX7 (1983) | Bessel sidebands via operator ratios | Velocity-expressive bells, percussive pluck, EP tines | High modulation index $\beta > 5$ easily exceeds Nyquist |
| **Wavetable** | PPG Wave 2.2 (1982) | Crossfading single-cycle FFT frames | Evolving cinematic textures, vocal formants, modern bass | Requires per-octave mipmaps to avoid high-note aliasing |
| **Physical Modeling** | Yamaha VL1 (1994) | Waveguides, delay lines & modal filters | Expressive breath/bow articulation | Sensitive to sample-rate fractional delay interpolation |
