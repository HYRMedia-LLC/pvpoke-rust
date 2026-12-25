//! A property gets its input as a list of draws. A failure is repeated with fewer and smaller draws.

/// The numbers that one trial draws. After the last one, each draw is 0.
pub struct Draws {
    choices: Vec<u64>,
    drawn: Vec<u64>,
}

impl Draws {
    /// A number below `n`.
    pub fn below(&mut self, n: usize) -> usize {
        let choice = self.choices.get(self.drawn.len()).copied().unwrap_or(0) % n as u64;
        self.drawn.push(choice);
        choice as usize
    }

    pub fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }

    pub fn flag(&mut self) -> bool {
        self.below(2) == 1
    }
}

/// SplitMix64.
fn next(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Runs the property on `trials` inputs. The first input has only zeros. A failure panics with the seed, the trial
/// and the smallest failing input that the search finds.
pub fn check(seed: u64, trials: u32, property: impl Fn(&mut Draws) -> Result<(), String>) {
    let run = |choices: Vec<u64>| {
        let mut draws = Draws {
            choices,
            drawn: Vec::new(),
        };
        property(&mut draws).err().map(|e| (draws.drawn, e))
    };
    let mut state = seed;
    for trial in 0..trials {
        let choices = if trial == 0 {
            Vec::new()
        } else {
            (0..64).map(|_| next(&mut state)).collect()
        };
        if let Some(mut failure) = run(choices) {
            while let Some(smaller) = shrink(&failure.0).into_iter().find_map(run) {
                failure = smaller;
            }
            let (drawn, error) = failure;
            panic!("seed {seed}, trial {trial}, draws {drawn:?}: {error}");
        }
    }
}

/// Smaller inputs: one draw less, or one draw at 0, at its half or one below.
fn shrink(drawn: &[u64]) -> Vec<Vec<u64>> {
    // Trailing zeros are the default.
    let length = drawn.iter().rposition(|&d| d != 0).map_or(0, |i| i + 1);
    let mut out = Vec::new();
    for i in 0..length {
        let mut less = drawn[..length].to_vec();
        less.remove(i);
        if less.iter().sum::<u64>() < drawn.iter().sum() {
            out.push(less);
        }
        for smaller in [0, drawn[i] / 2, drawn[i].saturating_sub(1)] {
            if smaller < drawn[i] {
                let mut changed = drawn[..length].to_vec();
                changed[i] = smaller;
                out.push(changed);
            }
        }
    }
    out
}

#[test]
#[should_panic(expected = "draws [7, 0, 0]: 7")]
fn a_failure_shrinks_to_the_smallest_input() {
    check(1, 100, |d| {
        let sum: usize = (0..3).map(|_| d.below(100)).sum();
        if sum < 7 {
            Ok(())
        } else {
            Err(format!("{sum}"))
        }
    });
}
