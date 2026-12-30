//! HTTP requests become immutable plans before database reads or search.
use super::model::Request;
use crate::error::Error;
use std::collections::HashSet;

pub(super) struct Plan(Request);

impl TryFrom<Request> for Plan {
    type Error = Error;

    fn try_from(request: Request) -> Result<Self, Error> {
        let mut people = HashSet::new();
        let mut taken = HashSet::new();
        let valid = request.players.len() == 5
            && request.strategy.valid()
            && request.bans.iter().all(|a| taken.insert(*a))
            && request.players.iter().all(|p| {
                !p.user_id.is_nil()
                    && people.insert(p.user_id)
                    && p.lock.is_none_or(|a| taken.insert(a))
            });
        if !valid {
            return Err(Error::BadRequest);
        }
        Ok(Self(request))
    }
}

impl Plan {
    pub const fn request(&self) -> &Request {
        &self.0
    }
}
