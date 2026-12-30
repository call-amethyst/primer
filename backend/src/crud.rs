use serde::Deserialize;

use crate::error::Error;

#[derive(Deserialize)]
struct PageParams {
    #[serde(default = "default_limit")]
    limit: i64,
    #[serde(default)]
    offset: i64,
}

const fn default_limit() -> i64 {
    50
}

/// A bounded, nonempty page. Invalid query strings are rejected by Axum.
#[derive(Deserialize, Debug)]
#[serde(try_from = "PageParams")]
pub struct Page {
    limit: i64,
    offset: i64,
}

impl TryFrom<PageParams> for Page {
    type Error = Error;

    fn try_from(params: PageParams) -> Result<Self, Error> {
        Self::new(params.limit, params.offset)
    }
}

impl Page {
    pub fn new(limit: i64, offset: i64) -> Result<Self, Error> {
        if !(1..=100).contains(&limit) || offset < 0 {
            return Err(Error::BadRequest);
        }
        Ok(Self { limit, offset })
    }

    pub const fn limit(&self) -> i64 {
        self.limit
    }

    pub const fn offset(&self) -> i64 {
        self.offset
    }
}

#[cfg(test)]
mod tests {
    use super::Page;
    use axum::extract::Query;

    #[test]
    fn page_bounds_are_checked_during_extraction() {
        let parse = |uri: &str| Query::<Page>::try_from_uri(&uri.parse().expect("URI"));
        let Query(page) = parse("/matches").expect("defaults");
        assert_eq!((page.limit(), page.offset()), (50, 0));
        assert!(parse("/matches?limit=1").is_ok());
        assert!(parse("/matches?limit=100&offset=1").is_ok());
        for query in ["limit=0", "limit=101", "offset=-1", "limit=-1"] {
            assert!(parse(&format!("/matches?{query}")).is_err());
        }
    }
}
