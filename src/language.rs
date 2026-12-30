//! Which language someone reads Recordant in (W15.9, D-253): English, or
//! Filipino once a native speaker has read our words. It is a choice of the
//! browser, kept in a cookie, so that the pages before signing in have it
//! too. The pages themselves are written in English; the build looks our own
//! texts up in `resources/filipino/words.json`, and never a company's.

use laravel::Enum;
use laravel::config::Section;
use laravel::cookie::Cookie;
use laravel::prelude::*;
use serde::{Deserialize, Serialize};

/// Whether Filipino is offered at all.
#[derive(Clone, Section)]
pub struct Languages {
    #[env("FILIPINO", default = false)]
    pub filipino: bool,
}

pub fn filipino_is_offered() -> bool {
    laravel::config().section::<Languages>().filipino
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, Enum)]
pub enum Language {
    #[serde(rename = "en")]
    English,
    #[serde(rename = "fil")]
    Filipino,
}

const COOKIE: &str = "language";

impl Language {
    /// As HTML names it.
    pub fn code(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::Filipino => "fil",
        }
    }

    /// What the browser of `request` chose; English until it did.
    pub fn of(request: &Request) -> Self {
        if filipino_is_offered() && request.cookie(COOKIE).as_deref() == Some(Self::Filipino.code())
        {
            Self::Filipino
        } else {
            Self::English
        }
    }

    /// What has the browser remember it.
    pub fn remembered(self) -> Cookie {
        Cookie::new(COOKIE, self.code()).forever()
    }
}
