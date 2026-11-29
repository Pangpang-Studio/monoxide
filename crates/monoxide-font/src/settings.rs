use monoxide_script::EvalSettings;

/// Defines the basic em parameters for the font.
///
/// The em square in this project is defined as follows:
///
/// ```txt
///              y
///    ascender _|________|
///  cap_height _|        |
///    x_height _| ||  || |
///             _| ||==|| |
///           0 _|_||__||_|____ x
///   descender _|________| width
/// ```
///
/// In other words, a regular glyph must be designed to follow the below
/// coordinate restrictions:
///
/// * 0 <= x <= width
/// * descender <= y <= ascender := 1 + descender
///
/// See: <http://designwithfontforge.com/en-US/The_EM_Square.html>
#[derive(Clone, Copy, Debug)]
pub struct FontParamSettings<T = f64> {
    pub width: T,
    pub x_height: T,
    pub descender: T,
    pub cap_height: T,

    /// Primary stroke width.
    pub stroke_width: T,

    /// Overshoot factor for arcs.
    /// For vertical overshoot, this is the ratio between the overshoot and the
    /// x-height; for horizontal overshoot, this is the ratio between the
    /// overshoot and the width between the left and right side bearings.
    /// See: <http://designwithfontforge.com/en-US/Creating_o_and_n.html>
    pub overshoot: T,

    /// Primary side bearing, a.k.a. the horizontal margin of glyphs.
    pub side_bearing: T,

    /// Size of the dot in glyphs like 'i' and 'j'.
    pub dot_size: T,
}

/// Snapshot of the original and derived font parameters used by glyph builders.
#[derive(Clone, Copy, Debug)]
pub struct FontParamSettingsView<T = f64> {
    pub wth: T,
    pub xh: T,
    pub cap: T,
    pub dsc: T,
    pub stw: T,
    pub ovf: T,
    pub sbl: T,
    pub dot: T,
    pub ovs: T,
    pub ovh: T,
    pub mid: T,
    pub mih: T,
    pub asc: T,
    pub sbr: T,
    pub dtr: T,
}

impl<T> FontParamSettings<T> {
    pub(crate) fn from_values(
        [
            width,
            x_height,
            descender,
            cap_height,
            stroke_width,
            overshoot,
            side_bearing,
            dot_size,
        ]: [T; 8],
    ) -> Self {
        Self {
            width,
            x_height,
            descender,
            cap_height,
            stroke_width,
            overshoot,
            side_bearing,
            dot_size,
        }
    }

    pub(crate) fn values(self) -> [T; 8] {
        let Self {
            width,
            x_height,
            descender,
            cap_height,
            stroke_width,
            overshoot,
            side_bearing,
            dot_size,
        } = self;
        [
            width,
            x_height,
            descender,
            cap_height,
            stroke_width,
            overshoot,
            side_bearing,
            dot_size,
        ]
    }
}
macro_rules! settings_accessors { ($scalar:ty, $($qual:tt)*) => {
impl FontParamSettings<$scalar> {
    #[must_use]
    pub $($qual)* fn view(&self) -> FontParamSettingsView<$scalar> {
        FontParamSettingsView {
            wth: self.wth(),
            xh: self.xh(),
            cap: self.cap(),
            dsc: self.dsc(),
            stw: self.stw(),
            ovf: self.ovf(),
            sbl: self.sbl(),
            dot: self.dot(),
            ovs: self.ovs(),
            ovh: self.ovh(),
            mid: self.mid(),
            mih: self.mih(),
            asc: self.asc(),
            sbr: self.sbr(),
            dtr: self.dtr(),
        }
    }

    /// The full width of a half-width character.
    pub $($qual)* fn wth(&self) -> $scalar {
        self.width
    }

    /// The x-height.
    pub $($qual)* fn xh(&self) -> $scalar {
        self.x_height
    }

    /// The cap height.
    pub $($qual)* fn cap(&self) -> $scalar {
        self.cap_height
    }

    /// The descender.
    ///
    /// NOTE: This is usually a negative value.
    pub $($qual)* fn dsc(&self) -> $scalar {
        self.descender
    }

    /// The primary stroke width.
    pub $($qual)* fn stw(&self) -> $scalar {
        self.stroke_width
    }

    /// The overshoot factor for arcs.
    pub $($qual)* fn ovf(&self) -> $scalar {
        self.overshoot
    }

    /// The left side bearing.
    pub $($qual)* fn sbl(&self) -> $scalar {
        self.side_bearing
    }

    /// The dot size in glyphs like 'i' and 'j'.
    pub $($qual)* fn dot(&self) -> $scalar {
        self.dot_size
    }

    /// The vertical overshoot.
    pub $($qual)* fn ovs(&self) -> $scalar {
        self.overshoot * self.xh()
    }

    /// The horizontal overshoot.
    pub $($qual)* fn ovh(&self) -> $scalar {
        self.overshoot * (self.sbr() - self.sbl())
    }

    /// The horizontal midline of a half-width character.
    pub $($qual)* fn mid(&self) -> $scalar {
        self.wth() / 2.
    }

    /// The vertical midline of the letter `x`.
    pub $($qual)* fn mih(&self) -> $scalar {
        self.xh() / 2.
    }

    /// The ascender.
    pub $($qual)* fn asc(&self) -> $scalar {
        1. + self.dsc()
    }

    /// The right side bearing.
    pub $($qual)* fn sbr(&self) -> $scalar {
        self.wth() - self.sbl()
    }

    /// The dot radius in glyphs like 'i' and 'j'.
    pub $($qual)* fn dtr(&self) -> $scalar {
        self.dot() / 2.
    }
}

};}
settings_accessors!(f64, const);
settings_accessors!(crate::design::Scalar,);
impl EvalSettings for FontParamSettings {
    fn mono_width(&self) -> f64 {
        self.width
    }

    fn cap_height(&self) -> f64 {
        self.cap_height
    }

    fn descender(&self) -> f64 {
        self.descender
    }

    fn x_height(&self) -> f64 {
        self.x_height
    }
}
