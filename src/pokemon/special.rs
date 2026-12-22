//! The species, form and tag checks of the hot loops, as bits.

use crate::gamemaster::PokemonData;

/// Which of the special Pokemon and forms this one is. `refresh_special` reads it again after a change of the
/// form or the name.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Special(u8);

impl Special {
    const MEGA: u8 = 1 << 0;
    const AEGISLASH_SHIELD: u8 = 1 << 1;
    const CRAMORANT: u8 = 1 << 2;
    const CRAMORANT_ACTIVE: u8 = 1 << 3;
    const CRAMORANT_GULP: u8 = 1 << 4;
    const MINIOR_METEOR: u8 = 1 << 5;
    const MELMETAL: u8 = 1 << 6;
    const CRESSELIA: u8 = 1 << 7;

    /// The checks of a species with its active form and its name.
    pub(super) fn read(
        data: &PokemonData,
        species_id: &str,
        active_form_id: &str,
        species_name: &str,
    ) -> Special {
        let checks = [
            (data.has_tag("mega"), Self::MEGA),
            (active_form_id == "aegislash_shield", Self::AEGISLASH_SHIELD),
            (species_id == "cramorant", Self::CRAMORANT),
            (active_form_id == "cramorant", Self::CRAMORANT_ACTIVE),
            (
                matches!(active_form_id, "cramorant_gulping" | "cramorant_gorging"),
                Self::CRAMORANT_GULP,
            ),
            (active_form_id == "minior_meteor", Self::MINIOR_METEOR),
            (species_name == "Melmetal", Self::MELMETAL),
            (species_name == "Cresselia", Self::CRESSELIA),
        ];
        let set = checks.iter().filter(|(is, _)| *is);
        Special(set.fold(0, |bits, (_, bit)| bits | bit))
    }

    #[inline(always)]
    pub(crate) fn is_mega(self) -> bool {
        self.0 & Self::MEGA != 0
    }

    #[inline(always)]
    pub(crate) fn is_aegislash_shield(self) -> bool {
        self.0 & Self::AEGISLASH_SHIELD != 0
    }

    #[inline(always)]
    pub(crate) fn is_cramorant(self) -> bool {
        self.0 & Self::CRAMORANT != 0
    }

    #[inline(always)]
    pub(crate) fn is_cramorant_active(self) -> bool {
        self.0 & Self::CRAMORANT_ACTIVE != 0
    }

    #[inline(always)]
    pub(crate) fn is_cramorant_gulp(self) -> bool {
        self.0 & Self::CRAMORANT_GULP != 0
    }

    #[inline(always)]
    pub(crate) fn is_minior_meteor(self) -> bool {
        self.0 & Self::MINIOR_METEOR != 0
    }

    #[inline(always)]
    pub(crate) fn is_melmetal(self) -> bool {
        self.0 & Self::MELMETAL != 0
    }

    #[inline(always)]
    pub(crate) fn is_cresselia(self) -> bool {
        self.0 & Self::CRESSELIA != 0
    }
}
