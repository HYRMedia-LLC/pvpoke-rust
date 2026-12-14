//! The consistency score of a moveset.

use std::cmp::Ordering;

use super::{Move, Pokemon};

/// One selected charged move with its raw damage (power * stab) and a DPE per scenario.
#[derive(Clone, Copy)]
struct Charged<'a, 'gm> {
    m: &'a Move<'gm>,
    damage: f64,
    dpe: f64,
}

/// A stable sort of at most three moves.
fn sort_stable(cm: &mut [Charged], cmp: impl Fn(&Charged, &Charged) -> Ordering) {
    cm.sort_by(cmp);
}

/// Descending DPE; NaN below every number.
fn by_dpe(a: &Charged, b: &Charged) -> Ordering {
    b.dpe
        .partial_cmp(&a.dpe)
        .unwrap_or_else(|| a.dpe.is_nan().cmp(&b.dpe.is_nan()))
}

impl Pokemon<'_> {
    /// `CalculateConsistency`: the consistency score of the selected moveset, a percentage with one decimal: how
    /// well the moveset performs whether or not the opponent shields, from fast and charged damage per cycle,
    /// chance-based stat changes, and penalties for moves that need stacking. It needs a selected fast move.
    pub fn calculate_consistency(&self) -> f64 {
        let fast = self.mv(self.fast_move.expect("consistency needs a fast move"));
        let fast_damage = f64::from(fast.power()) * fast.stab;

        let mut cm: Vec<Charged> = self
            .charged_moves
            .iter()
            .flatten()
            .map(|id| {
                let m = self.mv(id);
                Charged {
                    m,
                    damage: f64::from(m.power()) * m.stab,
                    dpe: m.dpe,
                }
            })
            .collect();
        let mut score = 1.0;

        // Only with several charged moves.
        if cm.len() > 1 {
            let mut scenarios = vec![[1.0, 1.0]];
            if cm[0].m.move_type() != cm[1].m.move_type() {
                // In selection order.
                scenarios.push([0.625, 1.0]);
                scenarios.push([1.0, 0.625]);
            }

            for sc in &scenarios {
                // Sort the moves by name (descending) as a starting point.
                sort_stable(&mut cm, |a, b| b.m.name().cmp(a.m.name()));
                let (t0, t1) = (cm[0].m.move_type(), cm[1].m.move_type());
                for (i, c) in cm.iter_mut().enumerate() {
                    let base = c.damage / f64::from(c.m.energy());
                    c.dpe = match i {
                        0 | 1 => base * sc[i],
                        _ if c.m.move_type() == t0 => base * sc[0],
                        _ if c.m.move_type() == t1 => base * sc[1],
                        _ => base,
                    };
                }
                sort_stable(&mut cm, by_dpe);

                // Power-Up Punch may be spammed consistently.
                let last = cm.len() - 1;
                if cm[last].m.id() == "POWER_UP_PUNCH" {
                    cm[last].dpe *= 2.0;
                    sort_stable(&mut cm, by_dpe);
                }

                // Fast move versus charged move damage per cycle.
                let (c0, c1) = (cm[0], cm[1]);
                let cycle_fast_moves =
                    (f64::from(c0.m.energy()) / f64::from(fast.energy_gain())).ceil();
                let mut cycle_fast_damage = fast_damage * cycle_fast_moves;
                let cycle_damage = cycle_fast_damage + c0.damage;
                if fast.move_type() == c0.m.move_type() {
                    cycle_fast_damage *= sc[0];
                } else if fast.move_type() == c1.m.move_type() {
                    cycle_fast_damage *= sc[1];
                }

                let mut factor = 1.0;
                let (e0, e1) = (f64::from(c0.m.energy()), f64::from(c1.m.energy()));
                if e0 > e1
                    || (e0 == e1 && c1.m.id() == "ACID_SPRAY")
                    || (c0.m.self_attack_debuffing && !c1.m.self_debuffing && e1 - e0 <= 10.0)
                    || (c0.m.self_debuffing && e0 > 50.0 && !c1.m.self_debuffing && e1 - e0 <= 10.0)
                {
                    factor = (cycle_fast_damage / cycle_damage)
                        + (c0.damage / cycle_damage) * (c1.dpe / c0.dpe);

                    // A small energy difference: players may play straight more often.
                    if e1 < e0 && !c0.m.self_buffing {
                        factor += ((1.0 - factor) * ((e1 - 30.0) / (e0 - 30.0))) * 0.5;
                    } else if e1 < e0 && c0.m.self_buffing {
                        factor += (1.0 - factor) * ((e1 - 20.0) / (e0 - 20.0));
                    }
                }

                // The factor of chance buff moves, in DPE order.
                let mut buff_chance_factor = 0.0;
                for c in &cm {
                    let m = c.m;
                    match m.buff_apply_chance {
                        Some(chance) if m.has_buffs() && chance < 1.0 && chance > 0.15 => {
                            let stages = f64::from(m.buffs[0].abs() + m.buffs[1].abs());
                            let consistency = 0.5 + (0.5 - chance).abs();
                            let as_damage = c.damage + (stages * 25.0) * (1.0 - consistency);
                            buff_chance_factor += c.damage / as_damage;
                        }
                        _ => buff_chance_factor += 1.0,
                    }
                }
                buff_chance_factor /= cm.len() as f64;

                score *= factor * buff_chance_factor;
            }

            // The geometric mean over the scenarios.
            score = libm::pow(score, 1.0 / scenarios.len() as f64);
        }

        // Penalize specific moves.
        for (id, k) in [
            ("POWER_UP_PUNCH", 0.85),
            ("LUNGE", 0.85),
            ("FEATHER_DANCE", 0.75),
            ("BUBBLE_BEAM", 0.75),
        ] {
            if self.has_move(id) {
                score *= k;
            }
        }

        (score * 1000.0).round() / 10.0
    }
}
