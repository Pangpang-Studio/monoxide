//! Outlining curves.
//!
//! Spiro curves are stroked by converting them to cubic beziers and offsetting
//! those with [`kurbo`]'s offset algorithms (see [`stroke_spiro_to_cubic`]),
//! while keeping the per-knot stroke attributes of [`SpiroCurve`](crate::SpiroCurve).

use monoxide_spiro::{SpiroCp, SpiroCpTy};

use crate::error::{Error, Result};

pub mod join;
pub mod offset;
mod outline;
mod widths;

pub use outline::stroke_spiro_to_cubic;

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
