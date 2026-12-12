use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Appearance {
    pub material: Material,
    pub interface: FontChoice,
    pub original: FontChoice,
    pub translation: FontChoice,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Material {
    #[default]
    Acrylic,
    Solid,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FontChoice {
    pub family: Option<String>,
    pub size: Option<u16>,
}

impl FontChoice {
    pub const MIN_SIZE: u16 = 10;
    pub const MAX_SIZE: u16 = 36;

    pub(super) fn valid_family(&self) -> bool {
        self.family.as_ref().is_none_or(|family| {
            !family.is_empty()
                && family == family.trim()
                && family.chars().count() <= 160
                && !family.chars().any(char::is_control)
        })
    }

    pub(super) fn valid_size(&self) -> bool {
        self.size
            .is_none_or(|size| (Self::MIN_SIZE..=Self::MAX_SIZE).contains(&size))
    }
}

impl Appearance {
    pub(super) fn valid(&self) -> bool {
        [&self.interface, &self.original, &self.translation]
            .iter()
            .all(|choice| choice.valid_family() && choice.valid_size())
    }
}
