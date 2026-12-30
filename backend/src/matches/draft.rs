//! Convert the flat HTTP shape into a match that can be persisted.
use super::{Kind, MatchInput};
use crate::{error::Error, valorant::Map};
use chrono::{DateTime, Utc};
use std::collections::HashSet;
use uuid::Uuid;

#[derive(Clone, Copy)]
struct Label<'a>(&'a str);

impl<'a> TryFrom<&'a str> for Label<'a> {
    type Error = Error;

    fn try_from(text: &'a str) -> Result<Self, Error> {
        if text.trim().is_empty() || text.chars().count() > 100 {
            return Err(Error::BadRequest);
        }
        Ok(Self(text))
    }
}

enum MatchType<'a> {
    Scrim,
    Normal,
    Playoff,
    Other(Label<'a>),
}

pub(super) struct Draft<'a> {
    pub(super) map: Map,
    pub(super) played_at: DateTime<Utc>,
    kind: MatchType<'a>,
    opponent: Option<Label<'a>>,
    participants: &'a [Uuid],
}

impl<'a> TryFrom<&'a MatchInput> for Draft<'a> {
    type Error = Error;

    fn try_from(input: &'a MatchInput) -> Result<Self, Error> {
        let kind = match (input.kind, input.custom_type.as_deref()) {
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
            opponent: input.opponent.as_deref().map(Label::try_from).transpose()?,
            participants: &input.participants,
        })
    }
}

impl<'a> Draft<'a> {
    pub(super) const fn kind(&self) -> (Kind, Option<&'a str>) {
        match self.kind {
            MatchType::Scrim => (Kind::Scrim, None),
            MatchType::Normal => (Kind::Normal, None),
            MatchType::Playoff => (Kind::Playoff, None),
            MatchType::Other(Label(name)) => (Kind::Other, Some(name)),
        }
    }

    pub(super) fn opponent(&self) -> Option<&'a str> {
        self.opponent.map(|label| label.0)
    }

    pub(super) const fn participants(&self) -> &'a [Uuid] {
        self.participants
    }
}
