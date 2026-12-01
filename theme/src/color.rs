// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Colors, and the integer math the contrast guard and the derivations use.
//!
//! Relative luminance needs the sRGB transfer curve, which is a power function; instead
//! of floating point there is a 256-entry table of the linearized channel in 24-bit
//! fixed point (`SRGB_TO_LINEAR`, checked against `f64` in the tests).

/// An sRGB color with opacity.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub struct Color {
    /// Red.
    pub r: u8,
    /// Green.
    pub g: u8,
    /// Blue.
    pub b: u8,
    /// Opacity: 255 is solid.
    pub a: u8,
}

impl core::fmt::Debug for Color {
    /// Prints a `const` expression, which is what the code generator relies on.
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(
            f,
            "Color::rgba({}, {}, {}, {})",
            self.r, self.g, self.b, self.a
        )
    }
}

impl Color {
    /// A solid color.
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    /// A color with opacity.
    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    /// A solid color from `0xRRGGBB`.
    pub const fn from_hex(hex: u32) -> Self {
        Self::rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
    }

    /// `0x00RRGGBB`, ignoring the opacity.
    pub const fn pixel(self) -> u32 {
        ((self.r as u32) << 16) | ((self.g as u32) << 8) | self.b as u32
    }

    /// The same color, solid.
    pub const fn opaque(self) -> Self {
        Self { a: 255, ..self }
    }
}

/// 1.0 in the fixed point of [`SRGB_TO_LINEAR`] and [`luminance`].
pub const ONE: u64 = 1 << 24;

/// The linear-light value of each 8-bit sRGB channel value, times 2^24.
pub const SRGB_TO_LINEAR: [u32; 256] = [
    0, 5092, 10185, 15277, 20369, 25462, 30554, 35646, 40739, 45831, 50923, 56146, 61682, 67524,
    73676, 80144, 86931, 94043, 101483, 109255, 117364, 125813, 134607, 143749, 153244, 163095,
    173306, 183880, 194821, 206133, 217819, 229883, 242327, 255157, 268373, 281981, 295983, 310382,
    325182, 340386, 355996, 372016, 388449, 405298, 422565, 440255, 458369, 476910, 495881, 515286,
    535127, 555406, 576126, 597291, 618902, 640963, 663476, 686443, 709868, 733752, 758099, 782910,
    808189, 833938, 860159, 886854, 914027, 941680, 969814, 998433, 1027538, 1057133, 1087218,
    1117798, 1148873, 1180447, 1212520, 1245097, 1278179, 1311767, 1345865, 1380475, 1415598,
    1451237, 1487394, 1524071, 1561270, 1598994, 1637244, 1676023, 1715332, 1755173, 1795550,
    1836463, 1877915, 1919907, 1962442, 2005522, 2049149, 2093324, 2138049, 2183328, 2229161,
    2275550, 2322497, 2370005, 2418074, 2466708, 2515908, 2565675, 2616012, 2666920, 2718402,
    2770458, 2823092, 2876304, 2930097, 2984472, 3039432, 3094977, 3151110, 3207832, 3265145,
    3323052, 3381553, 3440650, 3500346, 3560641, 3621538, 3683038, 3745144, 3807855, 3871176,
    3935106, 3999648, 4064803, 4130573, 4196960, 4263965, 4331589, 4399836, 4468706, 4538200,
    4608321, 4679069, 4750448, 4822457, 4895099, 4968376, 5042288, 5116838, 5192027, 5267856,
    5344328, 5421443, 5499204, 5577611, 5656667, 5736372, 5816729, 5897738, 5979402, 6061722,
    6144699, 6228335, 6312631, 6397589, 6483210, 6569496, 6656448, 6744068, 6832357, 6921317,
    7010948, 7101253, 7192233, 7283889, 7376223, 7469237, 7562930, 7657306, 7752366, 7848110,
    7944540, 8041658, 8139465, 8237963, 8337152, 8437035, 8537612, 8638885, 8740855, 8843524,
    8946893, 9050964, 9155737, 9261215, 9367397, 9474287, 9581885, 9690192, 9799210, 9908940,
    10019383, 10130542, 10242416, 10355008, 10468318, 10582349, 10697100, 10812575, 10928773,
    11045697, 11163346, 11281724, 11400831, 11520668, 11641236, 11762538, 11884573, 12007344,
    12130852, 12255098, 12380082, 12505807, 12632274, 12759484, 12887438, 13016137, 13145583,
    13275776, 13406719, 13538412, 13670857, 13804054, 13938006, 14072712, 14208175, 14344396,
    14481375, 14619114, 14757615, 14896878, 15036905, 15177696, 15319253, 15461578, 15604671,
    15748533, 15893166, 16038571, 16184750, 16331702, 16479430, 16627934, 16777216,
];

/// The relative luminance (WCAG) of a color, times 2^24 (opacity ignored).
pub fn luminance(color: Color) -> u64 {
    let r = u64::from(SRGB_TO_LINEAR[usize::from(color.r)]);
    let g = u64::from(SRGB_TO_LINEAR[usize::from(color.g)]);
    let b = u64::from(SRGB_TO_LINEAR[usize::from(color.b)]);
    (r * 2126 + g * 7152 + b * 722) / 10_000
}

/// The WCAG contrast ratio of two colors, times 100 (4.5:1 is 450), opacity ignored.
pub fn contrast_x100(a: Color, b: Color) -> u32 {
    let (la, lb) = (luminance(a), luminance(b));
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    let flare = ONE / 20; // 0.05
    ((hi + flare) * 100 / (lo + flare)) as u32
}

/// Draws `color` over the solid `background` by its opacity: what the pixel shows.
pub fn flatten(color: Color, background: Color) -> Color {
    mix(
        background.opaque(),
        color.opaque(),
        u32::from(color.a) * 1000 / 255,
    )
}

/// Mixes `from` toward `to`: `permille` is 0 (all `from`) to 1000 (all `to`), rounded;
/// opacity mixes too.
pub fn mix(from: Color, to: Color, permille: u32) -> Color {
    let t = permille.min(1000);
    let blend = |a: u8, b: u8| ((u32::from(a) * (1000 - t) + u32::from(b) * t + 500) / 1000) as u8;
    Color::rgba(
        blend(from.r, to.r),
        blend(from.g, to.g),
        blend(from.b, to.b),
        blend(from.a, to.a),
    )
}

/// White.
pub const WHITE: Color = Color::rgb(255, 255, 255);

/// Black.
pub const BLACK: Color = Color::rgb(0, 0, 0);
