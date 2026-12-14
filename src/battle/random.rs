//! The seeded random source of the real-time battles and the Training AI, and the weighted pick
//! of the AI.
//!
//! PvPoke draws its random values from mulberry32: the AI battle of a seed is the same battle on every side. A
//! battle without a source draws 0, which gives the result of any value on the default path of a simulated
//! battle (its chance buffs are deterministic).

/// mulberry32, a 32-bit seeded generator. It counts its draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mulberry32 {
    state: u32,
    draws: u32,
}

impl Mulberry32 {
    pub fn new(seed: u32) -> Mulberry32 {
        Mulberry32 {
            state: seed,
            draws: 0,
        }
    }

    /// The next value in [0, 1). All arithmetic is u32 with wraparound.
    pub fn next_f64(&mut self) -> f64 {
        self.draws = self.draws.wrapping_add(1);
        self.state = self.state.wrapping_add(0x6D2B_79F5);
        let mut t = self.state;
        t = (t ^ (t >> 15)).wrapping_mul(t | 1);
        t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
        f64::from(t ^ (t >> 14)) / 4_294_967_296.0
    }

    /// The number of values drawn since the seed.
    pub fn draws(&self) -> u32 {
        self.draws
    }
}

/// A named, weighted option of a random pick: a strategy, a team index (the switch pick), a move index (the
/// move guess of the shield decision) or yes and no (the shield decision).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Weighted<T> {
    pub name: T,
    pub weight: f64,
}

/// `ChooseOption`: the option of the drawn value r in [0, 1). Each option gets ceil(weight) slots (none for a
/// weight of 0 or less) and floor(r * slots) names the slot; with no slots the first option is chosen. The
/// first option with the chosen name is returned (a later option with the same name counts for the first). The
/// caller draws r once per pick, also when no option has a slot. `options` must not be empty.
pub fn choose_option<T: Copy + PartialEq>(r: f64, options: &[Weighted<T>]) -> Weighted<T> {
    let total: i64 = options.iter().map(|o| slots(o.weight)).sum();
    let first_named = |name: T| {
        *options
            .iter()
            .find(|o| o.name == name)
            .expect("the name is an option")
    };
    if total == 0 {
        return first_named(options[0].name);
    }
    let mut index = (r * total as f64).floor() as i64;
    for o in options {
        let c = slots(o.weight);
        if index < c {
            return first_named(o.name);
        }
        index -= c;
    }
    panic!("choose_option: a draw of 1 or more")
}

/// The slots of a weight: ceil(weight), 0 for a weight of 0 or less.
fn slots(weight: f64) -> i64 {
    if weight > 0.0 {
        weight.ceil() as i64
    } else {
        0
    }
}
