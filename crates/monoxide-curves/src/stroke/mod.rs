//! Expand a centerline into the closed contours of a filled glyph stroke.
//!
//! An authored *span* runs from one knot to the next. Spiro can emit several
//! cubic segments for one span. Width, alignment, and cut headings belong to
//! the authored knots, so we keep their locations in the solved path.
//!
//! Both entry points fit offset edges to this centerline, cut them at the
//! joins and caps, and resolve the resulting contours into ink and counters.

use monoxide_spiro::{SpiroCp, SpiroCpTy};

use crate::error::{Error, Result};

mod cap;
mod offset;
mod outline;
mod sweep;
mod widths;

fn ensure_single_piece(curve: &[SpiroCp]) -> Result<()> {
    use SpiroCpTy::*;

    let is_single_piece = match curve {
        [] | [_] => false, // No curve
        [
            SpiroCp { ty: Open, .. },
            open @ ..,
            SpiroCp { ty: EndOpen, .. },
        ] => !open.iter().any(|cp| matches!(cp.ty, Open | EndOpen)),
        [SpiroCp { ty: Open, .. }, ..] | [SpiroCp { ty: EndOpen, .. }, ..] => false,
        closed => !closed.iter().any(|cp| matches!(cp.ty, Open | EndOpen)),
    };
    if !is_single_piece {
        return Err(Error::SpiroBroken);
    }
    Ok(())
}
