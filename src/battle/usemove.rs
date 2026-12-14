//! Move damage, shields, stat changes and form changes.

use super::timeline::{BuffKind, move_values};
use super::{
    AEGISLASH_SHIELD_GAIN, ActionKind, Battle, CHARGED_MINIGAME_TIME, CRAMORANT, CRAMORANT_GORGING,
    CRAMORANT_GULPING, ChargedMove, ENERGY_CAP, Error, EventKind, GULP_GULPING_HP_RATIO, Gulp,
    INSTANT_DISPLAY_TIME, INSTANT_MOVE_TIME, Observer, SHIELD_DISPLAY_OFFSET, TURN_MS, Value,
    alternative_form, fast_of,
};
use crate::gamemaster::{FormChange, FormChangeEffect, Trigger};
use crate::pokemon::{BuffTarget, FaintSource, MoveId, MoveTags, Pokemon};

const BUFF_CHANCE_SIMULATED: f64 = -1.0;

/// Whether the form change names the move: "ANY" or its id.
fn names_move(fc: &FormChange, id: &str) -> bool {
    matches!(fc.move_id.as_deref(), Some(m) if m == "ANY" || m == id)
}

impl Battle {
    /// Fast-move specialized path for simulated battles with no event observer: avoids charged-move, shield,
    /// disguise, Cramorant Gulp Missile, and display-time branches.
    #[inline]
    pub(super) fn use_fast_move_silent<O: Observer>(
        &mut self,
        pk: &mut [Pokemon],
        a: usize,
        d: usize,
        m: MoveId,
        obs: &mut O,
    ) -> Result<(), Error> {
        let mut damage = self.damage(pk, a, d, m);
        let p = &mut pk[a];
        p.mv_mut(m).damage = damage;
        let aegis_shield = p.is_aegislash_shield();
        let energy_gain = if aegis_shield {
            AEGISLASH_SHIELD_GAIN
        } else {
            p.mv(m).energy_gain()
        };
        p.energy = (p.energy + energy_gain).min(ENERGY_CAP);
        if aegis_shield && p.mv(m).energy_gain() > 0 {
            damage = 1;
        }
        pk[d].hp = (pk[d].hp - damage).max(0);
        if pk[a].mv(m).has_buffs() {
            let _ = self.apply_move_buffs(pk, a, d, m);
        }
        if pk[d].form_change.is_some() {
            self.hp_form_change(pk, d, false, obs)?;
        }
        if pk[d].hp <= 0 {
            pk[d].faint_source = Some(FaintSource::Fast);
        }
        Ok(())
    }

    /// `useMove` of list Pokemon a against list Pokemon d with move m (charge 1), in this order: the
    /// pre-attack form change (Aegislash shield to blade on a charged move); the damage, written to the move
    /// before any shield effect; for a charged move the energy cost, the time rule, the shield decision and the
    /// shield, the Mimikyu disguise; for a fast move the energy gain (6 in Aegislash Shield Form), capped at 100;
    /// Aegislash Shield Form fast damage is 1; the HP loss (not below 0); the stat changes (with the
    /// deterministic chance meter); the attacker's post-attack form change, the Gulp Missile insertion, the
    /// defender's charged_move_damage form change, the "hp" form change, and the faint source. With an observer
    /// of events, the tap events, the shield events and the move event at its display time.
    pub(super) fn use_move<O: Observer>(
        &mut self,
        pk: &mut [Pokemon],
        a: usize,
        d: usize,
        m: MoveId,
        obs: &mut O,
    ) -> Result<(), Error> {
        let (mut defender_used_shield, mut changed_form) = (false, false);
        let (charged, instant, id) = {
            let mv = pk[a].mv(m);
            (mv.charged, mv.tags.has(MoveTags::INSTANT), mv.id())
        };

        // The pre-attack form change.
        if let Some(fc) = pk[a].form_change
            && fc.trigger == Trigger::ActivateCharged
            && pk[a].active_form_id != alternative_form(fc)
            && charged
            && names_move(fc, id)
        {
            let arena = self.arena(pk, a);
            pk[a].change_form(alternative_form(fc), &arena)?;
            changed_form = true;
        }

        let mut damage = self.damage(pk, a, d, m);
        pk[a].mv_mut(m).damage = damage;
        let mut display_time = self.time;

        if charged {
            pk[a].energy -= pk[a].mv(m).energy();
            let charged_move_time = if instant {
                INSTANT_MOVE_TIME
            } else {
                CHARGED_MINIGAME_TIME
            };
            if self.use_priority && self.round_charged_move_used > 0 && !self.round_shield_used {
                self.time += charged_move_time;
            }
            if O::EVENTS {
                self.display_time += charged_move_time;
                if !instant {
                    let kind = EventKind::Swipe(pk[a].mv(m).move_type());
                    for i in 0..8 {
                        let (actor, time) = (pk[a].index, self.time + 1000 * i);
                        self.push_event(
                            pk,
                            obs,
                            kind,
                            "Swipe",
                            actor,
                            time,
                            vec![Value::Int(i)],
                            true,
                        );
                    }
                }
            }

            if pk[d].shields > 0 && !instant && self.decide_shield(pk, a, d, m, damage)? {
                damage = self.apply_shield(pk, d, damage, &mut display_time, obs)?;
                defender_used_shield = true;
            }

            // Mimikyu's disguise works like a shield.
            if let Some(fc) = pk[d].form_change
                && fc.trigger == Trigger::ChargedMoveDamage
                && fc.effect == Some(FormChangeEffect::Protect)
                && !defender_used_shield
                && !instant
            {
                damage = self.apply_disguise(pk, d, damage, &mut display_time, obs);
            }
        } else {
            let p = &mut pk[a];
            let mut energy_gain = p.mv(fast_of(p)).energy_gain();
            if p.is_aegislash_shield() {
                energy_gain = AEGISLASH_SHIELD_GAIN;
            }
            p.energy = (p.energy + energy_gain).min(ENERGY_CAP);
        }

        if pk[a].is_aegislash_shield() && pk[a].mv(m).energy_gain() > 0 {
            damage = 1;
        }
        pk[d].hp = (pk[d].hp - damage).max(0);

        // The display time, so events do not overlap.
        if charged {
            display_time += SHIELD_DISPLAY_OFFSET;
            if self.use_priority && self.round_charged_move_used > 0 && !self.round_shield_used {
                display_time += if instant {
                    INSTANT_DISPLAY_TIME
                } else {
                    CHARGED_MINIGAME_TIME
                };
            }
        } else if self.round_shield_used {
            display_time -= CHARGED_MINIGAME_TIME;
        }
        if pk[a].mv(m).energy_gain() > 0 && self.round_charged_move_used != 0 {
            display_time += CHARGED_MINIGAME_TIME;
        }

        let buff = self.apply_move_buffs(pk, a, d, m);
        let mut values = if O::EVENTS {
            move_values(pk, a, d, m, damage, buff)
        } else {
            Vec::new()
        };

        // The attacker's post-attack form change.
        if let Some(fc) = pk[a].form_change
            && fc.trigger == Trigger::ChargedMove
            && charged
            && (names_move(fc, id) || fc.move_ids.iter().any(|x| x == id))
        {
            let mut new_form = alternative_form(fc);
            if new_form == "variable" && pk[a].species_id == CRAMORANT {
                let hp = f64::from(pk[a].hp) / f64::from(pk[a].stats.hp);
                new_form = if hp > GULP_GULPING_HP_RATIO {
                    CRAMORANT_GULPING
                } else {
                    CRAMORANT_GORGING
                };
            }
            if pk[a].active_form_id != new_form {
                let arena = self.arena(pk, a);
                pk[a].change_form(new_form, &arena)?;
                changed_form = true;
            }
        }
        if O::EVENTS && changed_form {
            values.push(Value::Text("Form Change".to_string()));
        }

        // Cramorant's Gulp Missile: the next action of this turn (no priority bonus, no new sort).
        if pk[d].is_cramorant_gulp() && charged && !defender_used_shield && !instant {
            let gulp = if pk[d].active_form_id == CRAMORANT_GORGING {
                Gulp::Pikachu
            } else {
                Gulp::Arrokuda
            };
            let kind = ActionKind::Charged(ChargedMove::Gulp(gulp));
            let ai = self.new_action(kind, pk[d].index, pk[d].priority);
            let at = self.action_index.min(self.turn_actions.len());
            self.turn_actions.insert(at, ai);
        }

        // The defender's form change after the damage of a charged move.
        if let Some(fc) = pk[d].form_change
            && fc.trigger == Trigger::ChargedMoveDamage
            && pk[d].active_form_id != alternative_form(fc)
            && charged
            && !defender_used_shield
            && !instant
        {
            let arena = self.arena(pk, d);
            pk[d].change_form(alternative_form(fc), &arena)?;
        }

        self.hp_form_change(pk, d, charged, obs)?;

        if O::EVENTS {
            let mv = pk[a].mv(m);
            let t = mv.move_type();
            let kind = if charged {
                EventKind::Charged(t, buff)
            } else {
                EventKind::Fast(t, buff)
            };
            let (name, editable) = (mv.name(), !mv.tags.has(MoveTags::UNEDITABLE));
            self.push_event(
                pk,
                obs,
                kind,
                name,
                pk[a].index,
                display_time,
                values,
                editable,
            );
        }

        if pk[d].hp <= 0 {
            pk[d].faint_source = Some(if charged {
                FaintSource::Charged
            } else {
                FaintSource::Fast
            });
        }
        Ok(())
    }

    fn apply_move_buffs(
        &mut self,
        pk: &mut [Pokemon],
        a: usize,
        d: usize,
        m: MoveId,
    ) -> Option<BuffKind> {
        if !pk[a].mv(m).has_buffs() {
            return None;
        }
        let mut buff_roll = self.random() + BUFF_CHANCE_SIMULATED;
        let mv = pk[a].mv_mut(m);
        let certain = mv.certain_buffs();
        if certain {
            buff_roll += 1.0; // Force guaranteed buffs.
        }
        if let Some(chance) = mv.buff_apply_chance
            && chance < 1.0
            && mv.uses_buff_meter
        {
            let start_apply_count = mv.buff_apply_meter.floor();
            mv.buff_apply_meter += chance;
            if start_apply_count < mv.buff_apply_meter.floor() {
                buff_roll += 2.0;
            }
        }
        let apply = certain || mv.buff_apply_chance.is_some_and(|c| buff_roll > 1.0 - c);
        let (target, buffs, own, theirs) =
            (mv.buff_target, mv.buffs, mv.buffs_self, mv.buffs_opponent);
        if !apply {
            return None;
        }
        match target {
            Some(BuffTarget::Opponent) => pk[d].apply_stat_buffs(buffs),
            Some(BuffTarget::Both) => pk[d].apply_stat_buffs(theirs),
            _ => {}
        }
        match target {
            Some(BuffTarget::User) => pk[a].apply_stat_buffs(buffs),
            Some(BuffTarget::Both) => pk[a].apply_stat_buffs(own),
            _ => {}
        }
        Some(if buffs[0] > 0 || buffs[1] > 0 {
            BuffKind::Buff
        } else {
            BuffKind::Debuff
        })
    }

    /// `hpFormChange`: list Pokemon d with HP above 0 and below the form change's share of its maximum HP
    /// changes to the alternative form (Minior: Meteor Form to Core Form below 50%). The animation time goes on
    /// the clock, and both Pokemon wait one turn at the end of the turn. The form change event shows the old and
    /// the new form name.
    fn hp_form_change<O: Observer>(
        &mut self,
        pk: &mut [Pokemon],
        d: usize,
        charged: bool,
        obs: &mut O,
    ) -> Result<(), Error> {
        let Some(fc) = pk[d].form_change else {
            return Ok(());
        };
        let amount = fc.amount.unwrap_or(0.0);
        if fc.trigger != Trigger::Hp || amount == 0.0 {
            return Ok(());
        }
        let p = &pk[d];
        if !(f64::from(p.hp) / f64::from(p.stats.hp) < amount && p.hp > 0) {
            return Ok(());
        }
        let old_name = if O::EVENTS {
            p.species_name.to_string()
        } else {
            String::new()
        };
        let arena = self.arena(pk, d);
        pk[d].change_form(alternative_form(fc), &arena)?;
        if O::EVENTS {
            let after = if charged {
                CHARGED_MINIGAME_TIME
            } else {
                TURN_MS
            };
            let text = format!("{old_name} &rarr; {}", pk[d].species_name);
            let (actor, time) = (pk[d].index, self.time + after);
            let kind = EventKind::FormChange;
            self.push_event(
                pk,
                obs,
                kind,
                "Form Change",
                actor,
                time,
                vec![Value::Text(text)],
                true,
            );
        }
        self.round_form_animation = true;
        self.time += fc.animation_time;
        Ok(())
    }
}
