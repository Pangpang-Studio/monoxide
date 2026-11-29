use crate::{design::*, dir::Alignment};

pub fn tofu(cx: &InputContext) -> Glyph {
    let FontParamSettingsView {
        cap, sbl, sbr, stw, ..
    } = cx.settings().view();

    Glyph::builder()
        .outline(
            SpiroBuilder::closed()
                .insts([
                    corner!(sbl, 0.).aligned(Alignment::Right),
                    corner!(sbr, 0.),
                    corner!(sbr, cap),
                    corner!(sbl, cap),
                ])
                .stroked(stw),
        )
        .build()
}
