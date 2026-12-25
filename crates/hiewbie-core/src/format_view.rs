//! Format views that extensions contribute (ADR 0015).
//!
//! A plugin that declares `contributes=format-view@2` shows its own screens on
//! F8 for a file that no built-in format claims, or for any file when the user
//! names it with `analysis.set-format-view`. This module holds the choice of
//! the view; [`crate::extension_screen`] has the screens. Nothing here runs
//! guest code.

use std::fmt;
use std::str::FromStr;

use crate::extensions::Signature;
use crate::instructions::ContributedName;

/// The most ranges of one proposal of a format view or a pixels view.
pub const MAX_PATCHES: usize = 16;
/// The most bytes of one range of such a proposal.
pub const MAX_PATCH_BYTES: usize = 256;

/// A format view of a loaded plugin, named by the plugin id.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ContributedFormatView {
    /// The plugin id.
    pub plugin: ContributedName,
    /// The plugin's name, for messages.
    pub title: String,
    /// The plugin's `format=` signatures, for the automatic choice.
    pub signatures: Vec<Signature>,
}

/// Which extension's view F8 opens.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum ViewChoice {
    /// The view of a loaded plugin whose `format=` signature matches a file
    /// that no built-in format claims, unless the user set raw addressing or
    /// a raw base: the same rule as for address maps. It stays while the
    /// plugin's automatically chosen map stays through edits of those bytes.
    #[default]
    Auto,
    /// No extension's view; F8 shows the editor's own page.
    Off,
    /// The view of this plugin, for any file.
    Selected(ContributedName),
}

impl fmt::Display for ViewChoice {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Auto => formatter.write_str("auto"),
            Self::Off => formatter.write_str("none"),
            Self::Selected(plugin) => formatter.write_str(plugin.as_str()),
        }
    }
}

/// `auto`, `none` or a plugin id.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ParseViewChoiceError;

impl fmt::Display for ParseViewChoiceError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("expected auto, none, or the id of an extension")
    }
}

impl FromStr for ViewChoice {
    type Err = ParseViewChoiceError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "auto" => Ok(Self::Auto),
            "none" => Ok(Self::Off),
            _ => ContributedName::plugin_id(value)
                .map(Self::Selected)
                .ok_or(ParseViewChoiceError),
        }
    }
}

/// The format views of the loaded extensions and the user's choice.
#[derive(Clone, Debug, Default)]
pub(crate) struct FormatViews {
    pub views: Vec<ContributedFormatView>,
    pub choice: ViewChoice,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_view_choice_reads_auto_none_or_a_plugin_id() {
        assert_eq!("auto".parse(), Ok(ViewChoice::Auto));
        assert_eq!("none".parse(), Ok(ViewChoice::Off));
        let chosen: ViewChoice = "header-fields".parse().unwrap();
        assert_eq!(chosen.to_string(), "header-fields");
        assert!("Header".parse::<ViewChoice>().is_err());
        assert!("a.b".parse::<ViewChoice>().is_err());
        assert!("".parse::<ViewChoice>().is_err());
    }
}
