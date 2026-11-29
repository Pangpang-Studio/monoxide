use crate::Point;

#[derive(Default, Debug, Clone)]
pub struct Ctx<S = f64> {
    pub strands: Vec<Strand<S>>,
    pub last_pos: Point<S>,
}

#[derive(Debug, Clone, Copy)]
pub enum Strand<S = f64> {
    Line {
        start: Point<S>,
        end: Point<S>,
    },
    Cubic {
        start: Point<S>,
        c1: Point<S>,
        c2: Point<S>,
        end: Point<S>,
    },
}

impl<S: Copy> super::Ctx<S> for Ctx<S> {
    fn move_to(&mut self, to: Point<S>) {
        self.last_pos = to;
    }

    fn line_to(&mut self, to: Point<S>) {
        self.strands.push(Strand::Line {
            start: self.last_pos,
            end: to,
        });
        self.last_pos = to;
    }

    fn cubic_to(&mut self, c1: Point<S>, c2: Point<S>, to: Point<S>) {
        self.strands.push(Strand::Cubic {
            start: self.last_pos,
            c1,
            c2,
            end: to,
        });
        self.last_pos = to;
    }
}
