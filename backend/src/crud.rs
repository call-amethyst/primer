use serde::Deserialize;

#[derive(Deserialize)]
pub struct Page {
    #[serde(default = "default_limit")]
    pub limit: i64,
    #[serde(default)]
    pub offset: i64,
}

const fn default_limit() -> i64 {
    50
}

impl Page {
    pub(crate) fn validate(&self) -> Result<(), crate::error::Error> {
        if (1..=100).contains(&self.limit) && self.offset >= 0 {
            Ok(())
        } else {
            Err(crate::error::Error::BadRequest)
        }
    }
}
