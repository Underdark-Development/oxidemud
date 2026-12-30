use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Tracks a player's standing values with various factions.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct FactionStanding {
    pub standings: HashMap<String, i32>,
}

impl FactionStanding {
    pub fn new() -> Self {
        FactionStanding::default()
    }

    /// Retrieve standing for a given faction ID, defaulting to 0 if not tracked.
    pub fn standing(&self, faction_id: &str) -> i32 {
        self.standings.get(faction_id).copied().unwrap_or(0)
    }

    /// Set standing for a given faction ID.
    pub fn set_standing(&mut self, faction_id: impl Into<String>, value: i32) {
        self.standings.insert(faction_id.into(), value);
    }
}

/// Identifies an NPC/mob as a member of one or more factions (`standing >= 0`),
/// with its primary faction (`faction_id`) cached for shops/corpses and all
/// aligned `(faction_id, aggro_below)` pairs in `memberships`.
#[derive(Debug, Clone)]
pub struct FactionMember {
    pub faction_id: String,
    pub aggro_below: i32,
    pub memberships: Vec<(String, i32)>,
}

impl FactionMember {
    pub fn new(faction_id: impl Into<String>, aggro_below: i32) -> Self {
        let id = faction_id.into();
        FactionMember {
            memberships: vec![(id.clone(), aggro_below)],
            faction_id: id,
            aggro_below,
        }
    }

    pub fn from_memberships(
        primary_id: impl Into<String>,
        primary_aggro_below: i32,
        memberships: Vec<(String, i32)>,
    ) -> Self {
        FactionMember {
            faction_id: primary_id.into(),
            aggro_below: primary_aggro_below,
            memberships,
        }
    }

    /// Returns true if this mob is aligned with `faction_id`.
    pub fn is_member_of(&self, faction_id: &str) -> bool {
        self.memberships.iter().any(|(fid, _)| fid == faction_id)
    }
}
