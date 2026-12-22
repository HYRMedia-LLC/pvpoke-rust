use super::types::{BuffTarget, DamageMethod, MoveCategory, MoveData, MoveTemplate};

/// The derived template of a gamemaster move: category, abbreviation and the buff classes the battle logic
/// uses.
pub(super) fn build_move_template(m: &MoveData) -> MoveTemplate {
    // Abbreviation: the data value, else the first character of each "_" part of the move id.
    let abbreviation = match m.abbreviation.as_deref() {
        Some(a) if !a.is_empty() => a.to_string(),
        _ => m
            .move_id
            .split('_')
            .filter_map(|part| part.chars().next())
            .collect(),
    };
    // The category follows energyGain (TRANSFORM, with no energy and no gain, is a charged move) unless the
    // data names one.
    let category = m.category.unwrap_or(if m.energy_gain > 0 {
        MoveCategory::Fast
    } else {
        MoveCategory::Charged
    });

    let mut t = MoveTemplate {
        move_id: m.move_id.clone(),
        name: m.name.clone(),
        move_type: m.move_type,
        category,
        damage_method: m.damage_method.unwrap_or(DamageMethod::Default),
        abbreviation,
        archetype: m.archetype.clone(),
        power: m.power,
        energy: m.energy,
        energy_gain: m.energy_gain,
        cooldown: m.cooldown,
        turns: m.turns,
        buffs: [0; 2],
        buffs_self: [0; 2],
        buffs_opponent: [0; 2],
        buff_target: None,
        buff_apply_chance: 0.0,
        self_debuffing: false,
        self_buffing: false,
        self_attack_debuffing: false,
        self_defense_debuffing: false,
        legacy: m.move_id == "RETURN" || m.move_id == "FRUSTRATION",
        is_mega_move: m.is_mega_move,
        tags: m.tags.clone(),
    };

    if let Some(b) = &m.buffs {
        t.buffs = b.buffs;
        t.buff_target = Some(b.target);
        t.buff_apply_chance = b.apply_chance;
        if b.target == BuffTarget::Both {
            t.buffs_self = b.buffs_self;
            t.buffs_opponent = b.buffs_opponent;
        }
        if b.target == BuffTarget::User
            && t.buff_apply_chance >= 0.5
            && t.move_id != "DRAGON_ASCENT"
            && (t.buffs[0] < 0 || t.buffs[1] < 0)
        {
            t.self_debuffing = true;
            t.self_attack_debuffing = t.buffs[0] < 0;
            t.self_defense_debuffing = t.buffs[1] < 0;
        }
        if t.buff_apply_chance == 1.0
            && match b.target {
                BuffTarget::Opponent => true,
                BuffTarget::User => t.buffs[0] > 0 || t.buffs[1] > 0,
                BuffTarget::Both => t.buffs_self[0] > 0 || t.buffs_self[1] > 0,
            }
        {
            t.self_buffing = true;
        }
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::damage::Type;
    use crate::gamemaster::MoveBuffs;

    fn data(id: &str, buffs: Option<([i32; 2], BuffTarget, f64, [i32; 2])>) -> MoveData {
        MoveData {
            move_id: id.to_string(),
            name: String::new(),
            move_type: Type::Normal,
            abbreviation: None,
            archetype: None,
            category: None,
            damage_method: None,
            power: 0,
            energy: 50,
            energy_gain: 0,
            cooldown: 0,
            turns: 0,
            buffs: buffs.map(|(buffs, target, apply_chance, buffs_self)| MoveBuffs {
                buffs,
                buffs_self,
                buffs_opponent: [0, 0],
                target,
                apply_chance,
            }),
            is_mega_move: false,
            unlisted: false,
            tags: Vec::new(),
        }
    }

    /// The self debuffing, self buffing, attack debuffing and defense debuffing flags of a move.
    fn flags(
        id: &str,
        buffs: [i32; 2],
        target: BuffTarget,
        chance: f64,
        buffs_self: [i32; 2],
    ) -> [bool; 4] {
        let t = build_move_template(&data(id, Some((buffs, target, chance, buffs_self))));
        [
            t.self_debuffing,
            t.self_buffing,
            t.self_attack_debuffing,
            t.self_defense_debuffing,
        ]
    }

    const NONE: [bool; 4] = [false; 4];
    const BUFFING: [bool; 4] = [false, true, false, false];

    /// The flag logic of moves that change the user, on shapes the data does not contain.
    #[test]
    fn user_buff_flags() {
        let user = |id, buffs, chance| flags(id, buffs, BuffTarget::User, chance, [0, 0]);
        let attack_debuffing = [true, false, true, false];
        assert_eq!(user("X", [-2, 0], 0.5), attack_debuffing, "debuff at .5");
        assert_eq!(user("X", [-2, 0], 0.3), NONE, "debuff below .5");
        assert_eq!(user("DRAGON_ASCENT", [0, -1], 1.0), NONE, "exempt move");
        assert_eq!(user("X", [0, 1], 1.0), BUFFING, "certain buff");
        assert_eq!(user("X", [0, 1], 0.5), NONE, "buff chance");
        let mixed = [true, true, false, true];
        assert_eq!(user("X", [1, -1], 1.0), mixed, "buff and debuff");
    }

    /// The flag logic of moves that change the opponent or both, on shapes the data does not contain.
    #[test]
    fn opponent_buff_flags() {
        let opponent = |chance| flags("X", [0, -1], BuffTarget::Opponent, chance, [0, 0]);
        assert_eq!(opponent(1.0), BUFFING, "certain debuff");
        assert_eq!(opponent(0.125), NONE, "debuff chance");
        let both = |own| flags("X", [0, 1], BuffTarget::Both, 1.0, own);
        assert_eq!(both([0, 1]), BUFFING, "own side buffed");
        assert_eq!(both([0, -1]), NONE, "own side not buffed");
    }

    #[test]
    fn abbreviation_and_category() {
        assert_eq!(
            build_move_template(&data("A_BC__D", None)).abbreviation,
            "ABD"
        );
        let mut m = data("A_BC", None);
        m.abbreviation = Some("Zz".to_string());
        assert_eq!(build_move_template(&m).abbreviation, "Zz");
        let mut m = data("X", None);
        m.energy_gain = 5;
        assert_eq!(build_move_template(&m).category, MoveCategory::Fast);
        m.category = Some(MoveCategory::Charged);
        assert_eq!(build_move_template(&m).category, MoveCategory::Charged);
    }
}
