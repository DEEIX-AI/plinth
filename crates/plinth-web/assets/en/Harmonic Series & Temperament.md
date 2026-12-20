# Harmonic Series & Temperament

Every plucked violin string, blown brass tube, and struck piano wire vibrates not only along its full length $L$, but simultaneously in integer subdivisions $L/2, L/3, L/4, \dots$. This natural **harmonic overtone series** is the physical substrate out of which Western harmony, timbre perception, and tuning systems were built—and the reason no keyboard instrument can ever be simultaneously in tune in every key.

> "All harmony is a controlled negotiation between simple integer ratios and the closed geometry of the octave."

![Standing wave harmonic modes on a vibrating string alongside a tuning fork](../shared/harmonic-series-plate.webp)

## 1. Standing Waves and the Natural Overtone Series

For an ideal flexible string of length $L$, tension $T$, and linear mass density $\mu$, fixed at both ends, the boundary conditions require displacement nodes at $x = 0$ and $x = L$. The resonant mode frequencies follow:

$$
f_n = \frac{n}{2L} \sqrt{\frac{T}{\mu}} = n f_1, \qquad n \in \{1, 2, 3, 4, \dots\}
$$

Starting on `C2` ($65.41\text{ Hz}$), the first eight partials trace out the acoustic blueprint of major tonality:

1. **$n=1$ (`C2`, $1:1$)**: Fundamental pitch.
2. **$n=2$ (`C3`, $2:1$)**: Pure octave ($1200\text{ cents}$).
3. **$n=3$ (`G3`, $3:2$ above $n=2$)**: Pure perfect fifth ($701.96\text{ cents}$).
4. **$n=4$ (`C4`, $4:3$ above $n=3$)**: Pure perfect fourth ($498.04\text{ cents}$).
5. **$n=5$ (`E4`, $5:4$ above $n=4$)**: Just major third ($386.31\text{ cents}$)—noticeably sweeter and $13.69\text{ cents}$ narrower than modern equal temperament.
6. **$n=6$ (`G4`, $6:5$ above $n=5$)**: Just minor third ($315.64\text{ cents}$).
7. **$n=7$ (`B♭4⁻`, $7:4$)**: The "harmonic seventh" ($968.83\text{ cents}$), famous in barbershop quartets and blues intonation, $31\text{ cents}$ flatter than equal temperament.

![Harmonic amplitude spectra of sine, sawtooth, square, and acoustic piano A4](../shared/overtone-spectrum.svg)

Notice in the measured **Piano A4 ($440\text{ Hz}$)** spectrum above how the 7th harmonic drops sharply in energy: piano makers deliberately position the felt hammer strike point near $1/7$ of the string's speaking length so the dissonant $7\text{th}$ partial lies right on a hammer node and receives almost no excitation.

## 2. The Comma Problem: Why Pure Ratios Never Close

In the 6th century BCE, Pythagorean tuning built every scale note by stacking pure $3:2$ fifths and folding down by octaves ($2:1$). Unfortunately, powers of $3$ and powers of $2$ never meet:

$$
\left(\frac{3}{2}\right)^{12} = \frac{531{,}441}{4{,}096} \approx 129.746 \;\ne\; 2^7 = 128
$$

Twelve pure fifths overshoot seven octaves by the **Pythagorean comma**:

$$
\Delta_{\text{Pyth}} = 1200 \log_2\!\left(\frac{3^{12}}{2^{19}}\right) \approx 23.46\text{ cents}
$$

Meanwhile, stacking four pure fifths (`C → G → D → A → E`) produces a major third of ratio $81:64$ ($407.82\text{ cents}$), overshooting the smooth acoustic $5:4$ third ($386.31\text{ cents}$) by the **syntonic comma** ($81/80 \approx 21.51\text{ cents}$). Every historical temperament before modern equal temperament was an explicit compromise over where to hide those missing ~22–24 cents:

| Interval | Just Ratio | Just (cents) | Pythagorean (cents) | 12-TET (cents) | 12-TET Error vs Just |
| --- | :---: | :---: | :---: | :---: | :---: |
| Unison | $1:1$ | 0.00 | 0.00 | 0.00 | 0.00 |
| Minor Third | $6:5$ | 315.64 | 294.13 | 300.00 | $-15.64$ |
| Major Third | $5:4$ | 386.31 | 407.82 | 400.00 | $+13.69$ |
| Perfect Fourth | $4:3$ | 498.04 | 498.04 | 500.00 | $+1.96$ |
| Perfect Fifth | $3:2$ | 701.96 | 701.96 | 700.00 | $-1.96$ |
| Major Seventh | $15:8$ | 1088.27 | 1109.78 | 1100.00 | $+11.73$ |
| Octave | $2:1$ | 1200.00 | 1200.00 | 1200.00 | 0.00 |

- **Quarter-comma meantone (Renaissance/Baroque)**: Flattens each fifth by $1/4$ syntonic comma ($5.38\text{ cents}$) so common keys (`C`, `F`, `G`, `D`) enjoy pure $5:4$ major thirds—at the price of one unplayable **wolf fifth** (`G♯–E♭` at $737.6\text{ cents}$).
- **Well temperament (Werckmeister / Kirnberger)**: Distributes the comma unequally across the circle of fifths so all 24 keys are playable while preserving distinct harmonic "key colors" (a crucial backdrop to Bach's *Well-Tempered Clavier*).
- **12-Tone Equal Temperament (12-TET)**: Splits the octave into twelve geometrically identical semitones of factor $2^{1/12} \approx 1.059463$. Every fifth loses $1.96\text{ cents}$ and every major third sits $13.69\text{ cents}$ sharp, yielding complete enharmonic symmetry.

## 3. Stiffness, Inharmonicity & the Railsback Curve

Real steel piano strings are not infinitely flexible threads; thick bass and high treble wires behave partially like rigid beams. Bending stiffness adds a restoring force proportional to $n^4$, stretching upper partials progressively sharp:

$$
f_n = n f_1 \sqrt{1 + B n^2}
$$

where the inharmonicity coefficient $B \propto \frac{d^4}{L^4}$ rises steeply in the short, thick treble strings and heavy wound bass strings. If a piano tuner tuned `C6` to an exact $2:1$ fundamental above `C5`, the $2\text{nd}$ partial of `C5` (slightly sharper than $2 f_1$) would beat noticeably against `C6`.

To align overtones rather than bare fundamentals, concert tuners intentionally **stretch octaves**: flatting the low bass by up to $-30\text{ cents}$ and sharpening the top treble by $+30\text{ cents}$, tracing the famous **Railsback curve**:

```mermaid
xychart-beta
  title "Typical Concert Grand Railsback Stretch Curve (Cents vs 12-TET)"
  x-axis ["A0", "A1", "A2", "A3", "A4", "A5", "A6", "A7", "C8"]
  y-axis "Deviation (cents)" -35 --> 40
  line "Stretch Offset" [-28, -14, -6, -2, 0, 3, 9, 21, 34]
```

Understanding this curve immediately clarifies why raw digital sine synthesizers sound "dead" when stacked against an acoustic grand, and why high-end sampled pianos must be tuned to the exact harmonic reality of their physical soundboards. For how these overtones interact inside chord voicings, see [[为什么大七和弦听起来松弛]] and [[Sampling, Nyquist & Aliasing]].
