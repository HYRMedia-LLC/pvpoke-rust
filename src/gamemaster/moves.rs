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

    /// The flag logic on shapes the data does not contain.
    #[test]
    fn buff_flags() {
        use BuffTarget::*;
        // (name, id, buffs, target, chance, buffs_self) -> (self debuff, self buff, attack debuff, defense debuff)
        let cases = [
            (
                "self debuff at .5",
                "X",
                [-2, 0],
                User,
                0.5,
                [0, 0],
                [true, false, true, false],
            ),
            (
                "self debuff below .5",
                "X",
                [-2, 0],
                User,
                0.3,
                [0, 0],
                [false; 4],
            ),
            (
                "dragon ascent exempt",
                "DRAGON_ASCENT",
                [0, -1],
                User,
                1.0,
                [0, 0],
                [false; 4],
            ),
            (
                "self buff certain",
                "X",
                [0, 1],
                User,
                1.0,
                [0, 0],
                [false, true, false, false],
            ),
            (
                "self buff chance",
                "X",
                [0, 1],
                User,
                0.5,
                [0, 0],
                [false; 4],
            ),
            (
                "mixed self buff and debuff",
                "X",
                [1, -1],
                User,
                1.0,
                [0, 0],
                [true, true, false, true],
            ),
            (
                "opponent debuff certain",
                "X",
                [0, -1],
                Opponent,
                1.0,
                [0, 0],
                [false, true, false, false],
            ),
            (
                "opponent debuff chance",
                "X",
                [0, -1],
                Opponent,
                0.125,
                [0, 0],
                [false; 4],
            ),
            (
                "both, own side buffed",
                "X",
                [0, 1],
                Both,
                1.0,
                [0, 1],
                [false, true, false, false],
            ),
            (
                "both, own side not buffed",
                "X",
                [0, 1],
                Both,
                1.0,
                [0, -1],
                [false; 4],
            ),
        ];
        for (name, id, buffs, target, chance, buffs_self, want) in cases {
            let t = build_move_template(&data(id, Some((buffs, target, chance, buffs_self))));
            let got = [
                t.self_debuffing,
                t.self_buffing,
                t.self_attack_debuffing,
                t.self_defense_debuffing,
            ];
            assert_eq!(got, want, "{name}");
        }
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
