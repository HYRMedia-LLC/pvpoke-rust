//! Whether a Pokemon can join a team, and the reason when it cannot.

use super::{Entry, LIMIT_MEGA, LIMIT_RESTRICTED, MAX_POOLS, decimal_points, over_budget};

/// Why a Pokemon cannot join a team.
#[derive(Clone, Debug, PartialEq)]
pub enum Reason {
    /// The team has `limit` members.
    TeamFull {
        limit: usize,
    },
    /// `existing` is of the same species group.
    DuplicateSpeciesGroup {
        existing: String,
    },
    /// The team has `limit` megas; `existing` is the first.
    SecondMega {
        limit: i32,
        existing: String,
    },
    /// `existing` shares a type.
    SharedType {
        existing: String,
    },
    FactionMismatch,
    SlotTaken,
    /// `remaining` is the points that the pick can spend after each slot that stays empty keeps the floor.
    PointLimitExceeded {
        cost: f64,
        remaining: f64,
    },
    RestrictedPickLimitReached {
        limit: i32,
    },
    /// The team has at most `limit` Pokemon of the pool `name`.
    LimitReached {
        name: String,
        limit: i32,
    },
    /// The team needs at least `limit` Pokemon of the pool `name`.
    LimitMinimum {
        name: String,
        limit: i32,
    },
}

impl Reason {
    /// The name of the reason ("teamFull", "duplicateSpeciesGroup", ...).
    pub fn kind(&self) -> &'static str {
        match self {
            Reason::TeamFull { .. } => "teamFull",
            Reason::DuplicateSpeciesGroup { .. } => "duplicateSpeciesGroup",
            Reason::SecondMega { .. } => "secondMega",
            Reason::SharedType { .. } => "sharedType",
            Reason::FactionMismatch => "factionMismatch",
            Reason::SlotTaken => "slotTaken",
            Reason::PointLimitExceeded { .. } => "pointLimitExceeded",
            Reason::RestrictedPickLimitReached { .. } => "restrictedPickLimitReached",
            Reason::LimitReached { .. } => "limitReached",
            Reason::LimitMinimum { .. } => "limitMinimum",
        }
    }

    /// The text of the reason for the Pokemon `name`; `existing` is the name of the member that blocks
    /// it.
    pub fn message(&self, name: &str, existing: &str) -> String {
        match self {
            Reason::TeamFull { limit } => format!("a team has at most {limit} Pokémon"),
            Reason::DuplicateSpeciesGroup { .. } => {
                format!("{existing} and {name} are of one species group")
            }
            Reason::SecondMega { limit, .. } => {
                format!("{existing} and {name} are both megas: a team has at most {limit}")
            }
            Reason::SharedType { .. } => format!("{existing} and {name} share a type"),
            Reason::FactionMismatch => format!("{name} is not of the faction of the team"),
            Reason::SlotTaken => format!("{name} has no free slot"),
            Reason::PointLimitExceeded { cost, remaining } => {
                format!("{name} costs too many points: {cost}, and the team can spend {remaining}")
            }
            Reason::RestrictedPickLimitReached { limit } => {
                format!("{name} is restricted: a team has at most {limit} restricted Pokémon")
            }
            Reason::LimitReached { name: pool, limit } => {
                format!("{name}: a team has at most {limit} {pool} Pokémon")
            }
            Reason::LimitMinimum { name: pool, limit } => {
                format!("{name}: a team needs at least {limit} {pool} Pokémon")
            }
        }
    }
}

/// The members of team in the pool of limit i.
fn count(team: &[Entry], i: usize) -> i32 {
    team.iter().filter(|m| m.limits & (1 << i) != 0).count() as i32
}

impl crate::teamrules::Rules {
    /// `None` when p can join the members of team in a selection of `size` members (0: the size of the
    /// rules), else the first rule that it breaks. It looks ahead: the slots of the team that stay empty after p
    /// keep the floor points and the members that the minimum counts need.
    pub fn check(&self, team: &[Entry], p: &Entry, size: usize) -> Option<Reason> {
        let size = if size == 0 { self.team_size() } else { size };
        if team.len() >= size {
            return Some(Reason::TeamFull { limit: size });
        }
        if self.unique_species
            && let Some(m) = team.iter().find(|m| m.group == p.group)
        {
            return Some(Reason::DuplicateSpeciesGroup {
                existing: m.id.clone(),
            });
        }
        if let Some(mega) = self.limits.first()
            && mega.pool.name == LIMIT_MEGA
            && p.limits & 1 != 0
            && let Some(limit) = mega.max
            && limit >= 0
            && count(team, 0) >= limit
        {
            if limit == 0 {
                return Some(Reason::LimitReached {
                    name: LIMIT_MEGA.to_string(),
                    limit: 0,
                });
            }
            let existing = team.iter().find(|m| m.limits & 1 != 0);
            return Some(Reason::SecondMega {
                limit,
                existing: existing.map(|m| m.id.clone()).unwrap_or_default(),
            });
        }
        if self.unique_types
            && let Some(m) = team
                .iter()
                .find(|m| m.types.iter().any(|t| p.types.contains(t)))
        {
            return Some(Reason::SharedType {
                existing: m.id.clone(),
            });
        }
        if !self.factions.is_empty() && team.iter().fold(p.factions, |m, e| m & e.factions) == 0 {
            return Some(Reason::FactionMismatch);
        }
        if !self.slots.is_empty() {
            let all: Vec<&Entry> = team.iter().chain([p]).collect();
            if !slots_fit(&all) {
                return Some(Reason::SlotTaken);
            }
        }
        // The slots that stay empty after p: a selection larger than a team (for example a pool of 12) keeps no
        // points for the slots past the team size.
        let empty = (size.min(self.team_size()) as i64 - team.len() as i64 - 1).max(0) as i32;
        if let Some(pts) = &self.points {
            let spent = f64::from(empty) * pts.floor + team.iter().map(|m| m.cost).sum::<f64>();
            if over_budget(spent + p.cost, pts.budget) {
                return Some(Reason::PointLimitExceeded {
                    cost: p.cost,
                    remaining: decimal_points(pts.budget - spent),
                });
            }
        }
        for (i, l) in self.limits.iter().enumerate() {
            let inside = p.limits & (1 << i) != 0;
            let n = count(team, i) + i32::from(inside);
            if i > 0
                && inside
                && let Some(max) = l.max
                && max >= 0
                && n > max
            {
                if l.pool.name == LIMIT_RESTRICTED {
                    return Some(Reason::RestrictedPickLimitReached { limit: max });
                }
                return Some(Reason::LimitReached {
                    name: l.pool.name.clone(),
                    limit: max,
                });
            }
            if l.min - n > empty {
                return Some(Reason::LimitMinimum {
                    name: l.pool.name.clone(),
                    limit: l.min,
                });
            }
        }
        None
    }
}

/// Whether each member can fill its own slot (a bipartite matching; a team has few members).
fn slots_fit(team: &[&Entry]) -> bool {
    let mut owner = [usize::MAX; MAX_POOLS];
    (0..team.len()).all(|m| augment(team, m, &mut 0, &mut owner))
}

/// One augmenting path from member m. `seen` marks the slots of this search; it stays marked after a failed
/// branch.
fn augment(team: &[&Entry], m: usize, seen: &mut u64, owner: &mut [usize; MAX_POOLS]) -> bool {
    for s in 0..MAX_POOLS {
        let bit = 1u64 << s;
        if team[m].slots & bit == 0 || *seen & bit != 0 {
            continue;
        }
        *seen |= bit;
        if owner[s] == usize::MAX || augment(team, owner[s], seen, owner) {
            owner[s] = m;
            return true;
        }
    }
    false
}
