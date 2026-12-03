//! Colour arithmetic for the schemes: `0xRRGGBB` values, OKLab / OKLCH (lightness, chroma,
//! hue — perceptually even, so a lightness step looks alike in every hue) and the WCAG 2
//! contrast ratio. Pure functions, no state.

/// A colour as `0xRRGGBB`.
pub type Rgb = u32;

/// OKLCH: lightness 0–1, chroma (0 = grey, ~0.37 at most in sRGB), hue in degrees.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lch {
    pub l: f32,
    pub c: f32,
    pub h: f32,
}

fn channels(c: Rgb) -> [f32; 3] {
    [(c >> 16) & 0xff, (c >> 8) & 0xff, c & 0xff].map(|v| v as f32 / 255.)
}

fn to_linear(v: f32) -> f32 {
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}

fn from_linear(v: f32) -> f32 {
    if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1. / 2.4) - 0.055 }
}

/// OKLab of `c` (L, a, b).
pub fn oklab(c: Rgb) -> [f32; 3] {
    let [r, g, b] = channels(c).map(to_linear);
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

/// Linear sRGB of an OKLab colour (may be outside 0–1).
fn lab_to_linear([l, a, b]: [f32; 3]) -> [f32; 3] {
    let l_ = (l + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let m_ = (l - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let s_ = (l - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    [
        4.076_741_7 * l_ - 3.307_711_6 * m_ + 0.230_969_94 * s_,
        -1.268_438 * l_ + 2.609_757_4 * m_ - 0.341_319_38 * s_,
        -0.004_196_086_3 * l_ - 0.703_418_6 * m_ + 1.707_614_7 * s_,
    ]
}

fn in_gamut(lin: [f32; 3]) -> bool {
    lin.iter().all(|v| (-0.0001..=1.0001).contains(v))
}

fn pack(lin: [f32; 3]) -> Rgb {
    let [r, g, b] = lin.map(|v| (from_linear(v.clamp(0., 1.)) * 255.).round() as u32);
    (r << 16) | (g << 8) | b
}

/// The colour of an OKLab value (clamped into sRGB).
pub fn from_oklab(lab: [f32; 3]) -> Rgb {
    pack(lab_to_linear(lab))
}

/// OKLCH of `c`.
pub fn lch(c: Rgb) -> Lch {
    let [l, a, b] = oklab(c);
    Lch {
        l,
        c: a.hypot(b),
        h: b.atan2(a).to_degrees().rem_euclid(360.),
    }
}

/// The colour of an OKLCH value; outside sRGB the chroma is reduced (lightness and hue
/// kept), so a lightness move never shifts the hue.
pub fn from_lch(v: Lch) -> Rgb {
    let l = v.l.clamp(0., 1.);
    let lab = |c: f32| {
        let h = v.h.to_radians();
        [l, c * h.cos(), c * h.sin()]
    };
    let full = lab_to_linear(lab(v.c.max(0.)));
    if in_gamut(full) {
        return pack(full);
    }
    let (mut lo, mut hi) = (0., v.c.max(0.));
    for _ in 0..24 {
        let mid = (lo + hi) / 2.;
        if in_gamut(lab_to_linear(lab(mid))) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    pack(lab_to_linear(lab(lo)))
}

/// `c` with OKLCH lightness `l` (hue and chroma kept as far as sRGB allows).
pub fn with_l(c: Rgb, l: f32) -> Rgb {
    from_lch(Lch { l, ..lch(c) })
}

/// `c` with its OKLCH lightness moved by `dl`.
pub fn shift(c: Rgb, dl: f32) -> Rgb {
    let v = lch(c);
    from_lch(Lch { l: v.l + dl, ..v })
}

/// `a` → `b` by `t` (0 = `a`, 1 = `b`) in OKLab.
pub fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let (x, y) = (oklab(a), oklab(b));
    from_oklab([0, 1, 2].map(|i| x[i] + (y[i] - x[i]) * t))
}

/// Euclidean distance in OKLab (~0.02 is a just visible step).
pub fn distance(a: Rgb, b: Rgb) -> f32 {
    let (x, y) = (oklab(a), oklab(b));
    ((x[0] - y[0]).powi(2) + (x[1] - y[1]).powi(2) + (x[2] - y[2]).powi(2)).sqrt()
}

/// WCAG 2 relative luminance.
pub fn luminance(c: Rgb) -> f32 {
    let [r, g, b] = channels(c).map(|v| {
        if v <= 0.039_28 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    });
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// WCAG 2 contrast ratio of two colours (1 – 21).
pub fn contrast(a: Rgb, b: Rgb) -> f32 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// Margin above a contrast minimum the fixes aim for, so later one-unit nudges (and
/// rounding) keep the pair above it.
const MARGIN: f32 = 0.08;

/// `fg` moved in lightness, as little as needed, until it reaches `min` : 1 on `bg` — away
/// from `bg` (lighter on a dark ground, darker on a light one; the other way when that end
/// can't get there). Unchanged when it already does.
pub fn readable_on(fg: Rgb, bg: Rgb, min: f32) -> Rgb {
    if contrast(fg, bg) >= min {
        return fg;
    }
    let goal = min + MARGIN;
    let v = lch(fg);
    let lighter_first = v.l >= lch(bg).l;
    let reach = |up: bool| -> Option<Rgb> {
        let end = if up { 1. } else { 0. };
        let at_end = contrast(with_l(fg, end), bg);
        if at_end < min {
            return None;
        }
        // The smallest move that reaches the goal (or `min` when the goal is out of reach).
        let want = if at_end >= goal { goal } else { min };
        let (mut near, mut far) = (v.l, end);
        for _ in 0..24 {
            let mid = (near + far) / 2.;
            if contrast(with_l(fg, mid), bg) >= want {
                far = mid;
            } else {
                near = mid;
            }
        }
        Some(with_l(fg, far))
    };
    reach(lighter_first)
        .or_else(|| reach(!lighter_first))
        .unwrap_or_else(|| {
            // Neither end gets there: the better end.
            let (w, b) = (with_l(fg, 1.), with_l(fg, 0.));
            if contrast(w, bg) >= contrast(b, bg) { w } else { b }
        })
}

/// A ground `bg` moved in lightness, as little as needed, until `fg` reaches `min` : 1 on
/// it (the ground gives way to the text).
pub fn ground_for(bg: Rgb, fg: Rgb, min: f32) -> Rgb {
    readable_on(bg, fg, min)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gitti_test::test]
    fn oklch_round_trips() {
        for c in [0x000000, 0xffffff, 0x2f3741, 0x7aaee8, 0xe5737f, 0xf3f6f9, 0x197000, 0xff00ff] {
            assert_eq!(from_lch(lch(c)), c, "{c:06x}");
        }
        assert!((lch(0xffffff).l - 1.).abs() < 0.001);
        assert!(lch(0x808080).c < 0.001);
    }

    #[gitti_test::test]
    fn contrast_ratio() {
        assert!((contrast(0x000000, 0xffffff) - 21.).abs() < 0.01);
        assert!((contrast(0x777777, 0x777777) - 1.).abs() < 0.001);
        // gitti's light text on its list: 11.98.
        assert!((contrast(0x29323c, 0xf3f6f9) - 11.98).abs() < 0.02);
    }

    #[gitti_test::test]
    fn readable_moves_only_as_far_as_needed() {
        // Already readable: unchanged.
        assert_eq!(readable_on(0xd4d9e1, 0x2f3741, 4.5), 0xd4d9e1);
        // A dim green on a dark ground gets lighter, hue kept.
        let g = readable_on(0x2a5030, 0x202020, 4.5);
        assert!(contrast(g, 0x202020) >= 4.5);
        assert!(contrast(g, 0x202020) < 4.5 + MARGIN + 0.1);
        assert!((lch(g).h - lch(0x2a5030).h).abs() < 3.);
        // On a light ground it gets darker.
        let r = readable_on(0xf08080, 0xfafafa, 4.5);
        assert!(lch(r).l < lch(0xf08080).l && contrast(r, 0xfafafa) >= 4.5);
        // A mid grey ground: the far end works.
        assert!(contrast(readable_on(0x808080, 0x777777, 4.5), 0x777777) >= 4.5);
    }
}
