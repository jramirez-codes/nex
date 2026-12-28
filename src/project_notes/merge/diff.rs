//! The runs that differ between two lists (a text's lines, or a line's words).

use std::collections::{HashMap, HashSet};
use std::hash::Hash;
use std::ops::Range;

/// The most differences looked for one by one between two places the lists agree: past it the
/// whole run counts as changed. Bounds the time and memory a rewritten note takes.
const MAX_STEPS: usize = 1000;
/// The most work all such runs of two lists take together (a run's is its differences squared).
const MAX_WORK: usize = 4 * MAX_STEPS * MAX_STEPS;

/// The longest two lists together can be to be compared without first looking for the items
/// there is one of.
const SHORT: usize = 64;

/// `a` of the first list became `b` of the second. One of them can be empty; never both.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hunk {
    pub a: Range<usize>,
    pub b: Range<usize>,
}

/// What differs between `a` and `b`, in order; at least one equal item is between two hunks.
pub fn hunks<T: Eq + Hash>(a: &[T], b: &[T]) -> Vec<Hunk> {
    // Numbers for the items: quicker to compare. In a short list (a line's words) the first
    // equal one is found quicker by looking than by hashing.
    let mut numbered = Vec::with_capacity(a.len() + b.len());
    let short = a.len() + b.len() <= SHORT;
    if short {
        let item = |i: usize| if i < a.len() { &a[i] } else { &b[i - a.len()] };
        numbered.extend((0..a.len() + b.len()).map(|i| (0..i).find(|&k| item(k) == item(i)).unwrap_or(i) as u32));
    } else {
        let mut numbers: HashMap<&T, u32> = HashMap::new();
        for item in a.iter().chain(b) {
            let next = numbers.len() as u32;
            numbered.push(*numbers.entry(item).or_insert(next));
        }
    }
    let (na, nb) = numbered.split_at(a.len());

    let mut same = Same::default();
    let mut work = MAX_WORK;
    let p = common(na.iter(), nb.iter());
    let s = common(na[p..].iter().rev(), nb[p..].iter().rev());
    same.add(0, 0, p);
    // The items there is one of on both sides split the rest into short runs.
    let (ends_a, ends_b) = (na.len() - s, nb.len() - s);
    let (mut x, mut y) = (p, p);
    let anchors = if short { Vec::new() } else { anchors(na, p..ends_a, nb, p..ends_b) };
    for (i, j) in anchors {
        between(na, x..i, nb, y..j, &mut same, &mut work);
        same.add(i, j, 1);
        (x, y) = (i + 1, j + 1);
    }
    between(na, x..ends_a, nb, y..ends_b, &mut same, &mut work);
    same.add(ends_a, ends_b, s);
    same.hunks(na.len(), nb.len())
}

/// Where `part` is in `whole` as one run; an empty one is anywhere.
pub fn position<T: PartialEq>(whole: &[T], part: &[T]) -> Option<usize> {
    if part.is_empty() {
        return Some(0);
    }
    whole.windows(part.len()).position(|w| w == part)
}

/// How many items the two begin with in common.
pub fn common<'a, T: PartialEq + 'a>(a: impl Iterator<Item = &'a T>, b: impl Iterator<Item = &'a T>) -> usize {
    a.zip(b).take_while(|(a, b)| a == b).count()
}

/// The runs both lists have, in order.
#[derive(Default)]
struct Same(Vec<(usize, usize, usize)>);

impl Same {
    fn add(&mut self, a: usize, b: usize, len: usize) {
        if len == 0 {
            return;
        }
        match self.0.last_mut() {
            Some((x, y, n)) if *x + *n == a && *y + *n == b => *n += len,
            _ => self.0.push((a, b, len)),
        }
    }

    fn hunks(self, a_len: usize, b_len: usize) -> Vec<Hunk> {
        let (mut x, mut y) = (0, 0);
        let mut out = Vec::new();
        for (a, b, n) in self.0.into_iter().chain([(a_len, b_len, 0)]) {
            if x < a || y < b {
                out.push(Hunk { a: x..a, b: y..b });
            }
            (x, y) = (a + n, b + n);
        }
        out
    }
}

/// The items found once in each run and in the same order there: the longest such chain.
fn anchors(a: &[u32], in_a: Range<usize>, b: &[u32], in_b: Range<usize>) -> Vec<(usize, usize)> {
    let once = |list: &[u32], range: Range<usize>| {
        let mut at: HashMap<u32, Option<usize>> = HashMap::new();
        for i in range {
            at.entry(list[i]).and_modify(|e| *e = None).or_insert(Some(i));
        }
        at
    };
    let (only_a, only_b) = (once(a, in_a.clone()), once(b, in_b));
    let find = |only: &HashMap<u32, Option<usize>>, item: u32| only.get(&item).copied().flatten();
    let pairs: Vec<(usize, usize)> = in_a.filter_map(|i| Some((find(&only_a, a[i])?, find(&only_b, a[i])?))).collect();
    // The longest run of pairs whose second number goes up, by patience sorting.
    let mut tops: Vec<usize> = Vec::new();
    let mut before: Vec<Option<usize>> = Vec::with_capacity(pairs.len());
    for (k, pair) in pairs.iter().enumerate() {
        let pile = tops.partition_point(|&t| pairs[t].1 < pair.1);
        before.push(pile.checked_sub(1).map(|p| tops[p]));
        if pile == tops.len() {
            tops.push(k);
        } else {
            tops[pile] = k;
        }
    }
    let mut chain: Vec<(usize, usize)> = std::iter::successors(tops.last().copied(), |&k| before[k]).map(|k| pairs[k]).collect();
    chain.reverse();
    chain
}

/// Add what the runs `in_a` and `in_b` share, or only their ends when they differ in more than
/// [`MAX_STEPS`].
fn between(a: &[u32], in_a: Range<usize>, b: &[u32], in_b: Range<usize>, same: &mut Same, work: &mut usize) {
    let p = common(a[in_a.clone()].iter(), b[in_b.clone()].iter());
    same.add(in_a.start, in_b.start, p);
    let (a0, b0) = (in_a.start + p, in_b.start + p);
    let s = common(a[a0..in_a.end].iter().rev(), b[b0..in_b.end].iter().rev());
    let (left, right) = (&a[a0..in_a.end - s], &b[b0..in_b.end - s]);
    // Runs with nothing in common are the usual case, and the longest to compare.
    let there: HashSet<u32> = if left.len() * right.len() > SHORT { left.iter().copied().collect() } else { HashSet::new() };
    let any = if there.is_empty() { !left.is_empty() && !right.is_empty() } else { right.iter().any(|item| there.contains(item)) };
    if any {
        for (x, y, n) in shortest(left, right, work) {
            same.add(a0 + x, b0 + y, n);
        }
    }
    same.add(in_a.end - s, in_b.end - s, s);
}

/// The runs `a` and `b` share by the fewest items taken out and put in (Myers' algorithm), or
/// none when that takes more than what is left of `work`.
fn shortest(a: &[u32], b: &[u32], work: &mut usize) -> Vec<(usize, usize, usize)> {
    let (n, m) = (a.len() as isize, b.len() as isize);
    let max = (a.len() + b.len()).min(MAX_STEPS).min(work.isqrt()) as isize;
    // The furthest place in `a` reached on each diagonal `k` (the place in `a` less the one in
    // `b`), and what that was before each step, as far as the step reads it.
    let mut far = vec![0isize; 2 * max as usize + 3];
    let at = |k: isize, reach: isize| (k + reach + 1) as usize;
    let goes_down = |far: &[isize], d: isize, reach: isize, k: isize| k == -d || (k != d && far[at(k - 1, reach)] < far[at(k + 1, reach)]);
    let mut trace: Vec<Vec<isize>> = Vec::new();
    let mut steps = None;
    'steps: for d in 0..=max {
        trace.push(far[at(-d - 1, max)..=at(d + 1, max)].to_vec());
        for k in (-d..=d).step_by(2) {
            let mut x = if goes_down(&far, d, max, k) { far[at(k + 1, max)] } else { far[at(k - 1, max)] + 1 };
            while x < n && x - k < m && a[x as usize] == b[(x - k) as usize] {
                x += 1;
            }
            far[at(k, max)] = x;
            if x >= n && x - k >= m {
                steps = Some(d);
                break 'steps;
            }
        }
    }
    let done = steps.unwrap_or(max) as usize;
    *work = work.saturating_sub(done * done);
    let Some(steps) = steps else { return Vec::new() };
    let mut runs = Vec::new();
    let (mut x, mut y) = (n, m);
    for d in (1..=steps).rev() {
        let far = &trace[d as usize];
        let k = x - y;
        let down = goes_down(far, d, d, k);
        let from_k = if down { k + 1 } else { k - 1 };
        let from_x = far[at(from_k, d)];
        let start = if down { from_x } else { from_x + 1 };
        runs.push((start as usize, (start - k) as usize, (x - start) as usize));
        (x, y) = (from_x, from_x - from_k);
    }
    runs.push((0, 0, x as usize));
    runs.reverse();
    runs
}
