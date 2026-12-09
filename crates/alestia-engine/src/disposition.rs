//! Common catalog identifiers and data disposition modes.

/// Catalog index number shared across stars and deep-sky objects.
pub type CatalogNumber = u32;

/// Sentinel value indicating an absent or invalid catalog index.
pub const INVALID_INDEX: CatalogNumber = u32::MAX;

/// Highest Hipparcos / Tycho-2 catalog number before internal auto-assigned IDs.
pub const MAX_TYCHO_CATALOG_NUMBER: CatalogNumber = 0xF000_0000;

/// Starting value for auto-assigned `.stc` star catalog numbers (counts downward).
pub const AUTO_STAR_CATALOG_START: CatalogNumber = 0xFFFF_FFFE;

/// Disposition directive controlling how a catalog entry merges with existing data.
///
/// Mirrors Celestia's `DataDisposition` across `.stc`, `.ssc`, and `.dsc` loaders.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum DataDisposition {
    /// Add a new entry (default when omitted).
    #[default]
    Add,
    /// Replace an existing entry, or add one if none exists.
    Replace,
    /// Modify selected fields on an existing entry.
    Modify,
}

impl DataDisposition {
    /// Parse a Celestia disposition keyword (`"Add"`, `"Replace"`, or `"Modify"`).
    #[must_use]
    pub fn parse(keyword: &str) -> Option<Self> {
        match keyword {
            "Add" => Some(Self::Add),
            "Replace" => Some(Self::Replace),
            "Modify" => Some(Self::Modify),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_disposition_keywords() {
        assert_eq!(DataDisposition::parse("Add"), Some(DataDisposition::Add));
        assert_eq!(
            DataDisposition::parse("Replace"),
            Some(DataDisposition::Replace)
        );
        assert_eq!(
            DataDisposition::parse("Modify"),
            Some(DataDisposition::Modify)
        );
        assert_eq!(DataDisposition::parse("Delete"), None);
        assert_eq!(DataDisposition::default(), DataDisposition::Add);
    }
}
