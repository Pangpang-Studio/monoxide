macro_rules! g4 {
    ($p:expr $(,)?) => {
        $crate::design::SpiroInst::new(monoxide_spiro::SpiroCpTy::G4, $p)
    };
    ($x:expr, $y:expr $(,)?) => {
        g4!(($x, $y))
    };
}
macro_rules! g2 {
    ($p:expr $(,)?) => {
        $crate::design::SpiroInst::new(monoxide_spiro::SpiroCpTy::G2, $p)
    };
    ($x:expr, $y:expr $(,)?) => {
        g2!(($x, $y))
    };
}
macro_rules! corner {
    ($p:expr $(,)?) => {
        $crate::design::SpiroInst::new(monoxide_spiro::SpiroCpTy::Corner, $p)
    };
    ($x:expr, $y:expr $(,)?) => {
        corner!(($x, $y))
    };
}
macro_rules! curl {
    ($p:expr $(,)?) => {
        $crate::design::SpiroInst::new(monoxide_spiro::SpiroCpTy::Right, $p)
    };
    ($x:expr, $y:expr $(,)?) => {
        curl!(($x, $y))
    };
}
macro_rules! flat {
    ($p:expr $(,)?) => {
        $crate::design::SpiroInst::new(monoxide_spiro::SpiroCpTy::Left, $p)
    };
    ($x:expr, $y:expr $(,)?) => {
        flat!(($x, $y))
    };
}
macro_rules! bline {
    ($p:expr $(,)?) => {
        $crate::design::BezierInst::Line(($p).into())
    };
    ($x:expr, $y:expr $(,)?) => {
        bline!(($x, $y))
    };
}
macro_rules! curve {
    ($p:expr, $q:expr, $r:expr $(,)?) => {
        $crate::design::BezierInst::Curve(($p).into(), ($q).into(), ($r).into())
    };
    ($x:expr, $y:expr, $u:expr, $v:expr, $a:expr, $b:expr $(,)?) => {
        curve!(($x, $y), ($u, $v), ($a, $b))
    };
}
pub(crate) use bline;
pub(crate) use corner;
pub(crate) use curl;
pub(crate) use curve;
pub(crate) use flat;
pub(crate) use g2;
pub(crate) use g4;
