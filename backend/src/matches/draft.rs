//! Convert the flat HTTP shape into a match that can be persisted.
use super::{Kind, MatchInput};
use crate::{error::Error, valorant::Map};
use chrono::{DateTime, Utc};
use std::collections::HashSet;
use uuid::Uuid;

struct Label(String);

impl TryFrom<String> for Label {
    type Error = Error;

    fn try_from(text: String) -> Result<Self, Error> {
        if text.trim().is_empty() || text.chars().count() > 100 {
            return Err(Error::BadRequest);
        }
        Ok(Self(text))
    }
}

enum MatchType {
    Scrim,
    Normal,
    Playoff,
    Other(Label),
}

pub(super) struct Draft {
    pub(super) map: Map,
    pub(super) played_at: DateTime<Utc>,
    kind: MatchType,
    opponent: Option<Label>,
    participants: Vec<Uuid>,
}

impl TryFrom<MatchInput> for Draft {
    type Error = Error;

    fn try_from(input: MatchInput) -> Result<Self, Error> {
        let kind = match (input.kind, input.custom_type) {
            (Kind::Scrim, None) => MatchType::Scrim,
            (Kind::Normal, None) => MatchType::Normal,
            (Kind::Playoff, None) => MatchType::Playoff,
            (Kind::Other, Some(name)) => MatchType::Other(name.try_into()?),
            _ => return Err(Error::BadRequest),
        };
        let mut seen = HashSet::new();
        if input.participants.iter().any(|id| !seen.insert(id)) {
            return Err(Error::BadRequest);
        }
        Ok(Self {
            map: input.map,
            played_at: input.played_at,
            kind,
            opponent: input.opponent.map(Label::try_from).transpose()?,
            participants: input.participants,
        })
    }
}

impl Draft {
    pub(super) const fn kind(&self) -> (Kind, Option<&str>) {
        match &self.kind {
            MatchType::Scrim => (Kind::Scrim, None),
            MatchType::Normal => (Kind::Normal, None),
            MatchType::Playoff => (Kind::Playoff, None),
            MatchType::Other(Label(name)) => (Kind::Other, Some(name.as_str())),
        }
    }

    pub(super) fn opponent(&self) -> Option<&str> {
        self.opponent.as_ref().map(|label| label.0.as_str())
    }

    pub(super) const fn participants(&self) -> &[Uuid] {
        self.participants.as_slice()
    }
}
