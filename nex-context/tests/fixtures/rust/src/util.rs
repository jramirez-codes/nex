/// The largest depth.
pub const MAX_DEPTH: usize = 8;

macro_rules! square {
    ($x:expr) => {
        $x * $x
    };
}

/// Always the same number.
pub fn helper() -> usize {
    square!(2)
}

pub type Pair = (usize, usize);
