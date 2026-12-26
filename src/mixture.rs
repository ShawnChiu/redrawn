//! Colours made out of others without a file, for `shader`.
use crate::settings::number;
use toml::Spanned;
use toml::de::DeValue;
use windows::Win32::Graphics::Direct2D::Common::D2D_MATRIX_5X4_F;

/// What becomes of the colours of a window: each row makes the new red, green or blue out of the old red, green and
/// blue, and adds the fourth number. All go from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mixture(pub [[f32; 4]; 3]);

impl Mixture {
    /// Leaves all colours as they are.
    pub const SAME: Self = Self::scaled([1.0, 1.0, 1.0]);
    /// The names there are, for `named`.
    pub const NAMES: [&'static str; 4] = ["warm", "dim", "invert", "gray"];

    pub fn named(name: &str) -> Option<Self> {
        match name {
            "warm" => Some(Self::scaled([1.0, 0.85, 0.65])),
            "dim" => Some(Self::scaled([0.7, 0.7, 0.7])),
            "invert" => Some(Self([
                [-1.0, 0.0, 0.0, 1.0],
                [0.0, -1.0, 0.0, 1.0],
                [0.0, 0.0, -1.0, 1.0],
            ])),
            "gray" => Some(Self::saturation(0.0)),
            _ => None,
        }
    }

    /// From a list in the settings: three numbers, or three rows of three or four. A mistake says what it has to be, to
    /// stand after "shader has to be ".
    pub fn read(value: &Spanned<DeValue>) -> Result<Self, String> {
        let wanted = "three numbers, or three rows of three or four numbers, each from -10 to 10";
        Self::list(value).ok_or_else(|| wanted.into())
    }

    fn list(value: &Spanned<DeValue>) -> Option<Self> {
        let all: Vec<_> = value.get_ref().as_array()?.iter().collect();
        let [red, green, blue] = all[..] else {
            return None;
        };
        match (any(red), any(green), any(blue)) {
            (Some(red), Some(green), Some(blue)) => Some(Self::scaled([red, green, blue])),
            _ => Some(Self([row(red)?, row(green)?, row(blue)?])),
        }
    }

    const fn scaled([red, green, blue]: [f32; 3]) -> Self {
        Self([
            [red, 0.0, 0.0, 0.0],
            [0.0, green, 0.0, 0.0],
            [0.0, 0.0, blue, 0.0],
        ])
    }

    /// Keeps so much of all colour, from 0 for grey to 1 for all of it.
    pub fn saturation(amount: f32) -> Self {
        // These are the weights of the saturation effect of Direct2D.
        let gray = [0.213, 0.715, 0.072].map(|weight| (1.0 - amount) * weight);
        let mut rows = [[gray[0], gray[1], gray[2], 0.0]; 3];
        for (i, row) in rows.iter_mut().enumerate() {
            row[i] += amount;
        }
        Self(rows)
    }

    /// First this one, then `next`.
    pub fn then(self, next: Self) -> Self {
        Self(next.0.map(|row| {
            let mut out: [f32; 4] =
                std::array::from_fn(|j| (0..3).map(|k| row[k] * self.0[k][j]).sum());
            out[3] += row[3];
            out
        }))
    }

    /// The same for Direct2D, for colours that are already times their opacity.
    pub fn matrix(&self) -> D2D_MATRIX_5X4_F {
        let mut matrix = D2D_MATRIX_5X4_F::default();
        // Opacity stays as it is, and is what the fourth number has to be times.
        let rows = self.0.iter().chain([&[0.0, 0.0, 0.0, 1.0]]);
        for (to, row) in rows.enumerate() {
            for (from, value) in row.iter().enumerate() {
                unsafe { matrix.Anonymous.m[4 * from + to] = *value };
            }
        }
        matrix
    }

    /// What becomes of one colour, without a limit to 0 and 1.
    #[cfg(test)]
    pub fn of(&self, color: [f32; 3]) -> [f32; 3] {
        self.0
            .map(|[r, g, b, add]| r * color[0] + g * color[1] + b * color[2] + add)
    }
}

/// A row of three or four numbers, where the fourth is 0 if it is left out.
fn row(value: &Spanned<DeValue>) -> Option<[f32; 4]> {
    let all: Vec<_> = value.get_ref().as_array()?.iter().collect();
    if !(3..=4).contains(&all.len()) {
        return None;
    }
    let mut row = [0.0; 4];
    for (to, value) in row.iter_mut().zip(all) {
        *to = any(value)?;
    }
    Some(row)
}

fn any(value: &Spanned<DeValue>) -> Option<f32> {
    number(value, -10.0, 10.0).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use toml::de::DeTable;

    const COLORS: [[f32; 3]; 5] = [
        [0.0, 0.0, 0.0],
        [1.0, 1.0, 1.0],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.2, 0.4, 0.8],
    ];

    fn read(text: &str) -> Result<Mixture, String> {
        let file = format!("v = {text}");
        let table = DeTable::parse(&file).unwrap();
        Mixture::read(table.get_ref().get("v").unwrap())
    }

    fn close(a: [f32; 3], b: [f32; 3]) {
        let near = a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-3);
        assert!(near, "{a:?} is not {b:?}");
    }

    #[test]
    fn each_name_does_to_colours_what_it_says() {
        for color in COLORS {
            let [r, g, b] = color;
            let gray = 0.213 * r + 0.715 * g + 0.072 * b;
            let wanted = [
                [r, 0.85 * g, 0.65 * b],
                [0.7 * r, 0.7 * g, 0.7 * b],
                [1.0 - r, 1.0 - g, 1.0 - b],
                [gray; 3],
            ];
            for (name, wanted) in Mixture::NAMES.into_iter().zip(wanted) {
                close(Mixture::named(name).unwrap().of(color), wanted);
            }
        }
        assert_eq!(Mixture::named("cold"), None);
        assert_eq!(Mixture::named(""), None);
    }

    #[test]
    fn saturation_goes_from_grey_to_all_colour() {
        for color in COLORS {
            let [r, g, b] = color;
            let gray = 0.213 * r + 0.715 * g + 0.072 * b;
            let half = color.map(|c| 0.5 * c + 0.5 * gray);
            close(Mixture::saturation(0.5).of(color), half);
        }
        assert_eq!(Mixture::saturation(1.0), Mixture::SAME);
    }

    #[test]
    fn the_same_before_or_after_changes_no_number() {
        for name in Mixture::NAMES {
            let one = Mixture::named(name).unwrap();
            assert_eq!(one.then(Mixture::SAME), one);
            assert_eq!(Mixture::SAME.then(one), one);
        }
        assert_eq!(Mixture::SAME.then(Mixture::SAME), Mixture::SAME);
    }

    #[test]
    fn the_example_makes_light_dark_and_keeps_hues() {
        let dark = read(
            "[[0.574, -1.430, -0.144, 1], [-0.426, -0.430, -0.144, 1], [-0.426, -1.430, 0.856, 1]]",
        )
        .unwrap();
        close(dark.of([1.0; 3]), [0.0; 3]);
        close(dark.of([0.0; 3]), [1.0; 3]);
        let [r, g, b] = dark.of([1.0, 0.0, 0.0]);
        assert!(r > g && r > b);
    }

    #[test]
    fn then_is_the_one_after_the_other() {
        let mut seed = 1u32;
        let mut random = move || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 16) as f32 / 65536.0 * 2.0 - 1.0
        };
        for _ in 0..100 {
            let mut mixture =
                || Mixture(std::array::from_fn(|_| std::array::from_fn(|_| random())));
            let (first, second) = (mixture(), mixture());
            let color = std::array::from_fn(|_| random());
            close(first.then(second).of(color), second.of(first.of(color)));
        }
    }

    #[test]
    fn a_matrix_is_for_colours_times_their_opacity() {
        let invert = Mixture::named("invert").unwrap();
        for mixture in [invert, invert.then(Mixture::saturation(0.3))] {
            let matrix = unsafe { mixture.matrix().Anonymous.m };
            for (color, opacity) in COLORS.into_iter().zip([1.0, 0.5, 0.0, 0.3, 0.9]) {
                let [r, g, b] = color.map(|v| v * opacity);
                let from = [r, g, b, opacity, 1.0];
                let to = |i| (0..5).map(|j| from[j] * matrix[4 * j + i]).sum::<f32>();
                close(
                    [to(0), to(1), to(2)],
                    mixture.of(color).map(|v| v * opacity),
                );
                assert_eq!(to(3), opacity);
            }
        }
    }

    #[test]
    fn every_form_of_a_list_is_read() {
        let scaled = Mixture::scaled([1.0, 0.5, -10.0]);
        assert_eq!(read("[1, 0.5, -10]"), Ok(scaled));
        let rows = Mixture([
            [1.0, 2.0, 3.0, 0.0],
            [4.0, 5.0, 6.0, 7.0],
            [8.0, 9.0, 10.0, 0.0],
        ]);
        assert_eq!(
            read("[[1, 2, 3], [4.0, 5.0, 6.0, 7.0], [8, 0x9, +10.0]]"),
            Ok(rows)
        );
    }

    #[test]
    fn every_mistake_says_what_would_be_right() {
        let mistakes = [
            "1",
            r#""warm""#,
            "[]",
            "[1, 1]",
            "[1, 1, 1, 1]",
            "[[1, 0, 0], [0, 1, 0]]",
            "[[1, 0, 0], [0, 1], [0, 0, 1]]",
            "[[1, 0, 0], [0, 1, 0, 0, 0], [0, 0, 1]]",
            "[1, [0, 1, 0], 1]",
            "[[1, 0, 0], 1, [0, 0, 1]]",
            r#"[1, "1", 1]"#,
            r#"[[1, 0, 0], [0, "1", 0], [0, 0, 1]]"#,
            r#"[[1, 0, 0], [0, 1, 0, "0"], [0, 0, 1]]"#,
            "[1, 10.5, 1]",
            "[1, -11, 1]",
            "[1, nan, 1]",
            "[1, inf, 1]",
            "[1, 99999999999999999999, 1]",
            "[[1, 0, 0], [0, 1, 0], [0, 0, 1, 11]]",
        ];
        let wanted = "three numbers, or three rows of three or four numbers, each from -10 to 10";
        for text in mistakes {
            assert_eq!(read(text), Err(wanted.to_string()), "{text}");
        }
    }
}
