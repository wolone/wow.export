//! Shared bounded case-insensitive search with literal fallback.
pub(super) enum Matcher {
    Literal(String),
    Regex(regex::Regex),
}
impl Matcher {
    pub(super) fn new(query: &str, regex: bool) -> Self {
        if regex
            && let Ok(pattern) = regex::RegexBuilder::new(query)
                .case_insensitive(true)
                .size_limit(1024 * 1024)
                .dfa_size_limit(1024 * 1024)
                .build()
        {
            return Self::Regex(pattern);
        }
        Self::Literal(query.to_lowercase())
    }
    pub(super) fn matches(&self, value: &str) -> bool {
        match self {
            Self::Literal(needle) => value.to_lowercase().contains(needle),
            Self::Regex(pattern) => pattern.is_match(value),
        }
    }
    pub(super) fn matches_id(&self, id: u32) -> bool {
        match self {
            Self::Literal(needle) => needle.parse::<u32>() == Ok(id),
            Self::Regex(pattern) => pattern.is_match(&id.to_string()),
        }
    }
    pub(super) fn empty(&self) -> bool {
        matches!(self,Self::Literal(needle) if needle.is_empty())
    }
    pub(super) fn is_regex(&self) -> bool {
        matches!(self, Self::Regex(_))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resource_search_matches_numeric_ids_and_paths_safely() {
        let literal = Matcher::new("42", false);
        assert!(literal.matches_id(42));
        assert!(!literal.matches_id(142));
        let pattern = Matcher::new(r"^World/.+\.wmo$", true);
        assert!(pattern.matches("world/Map.wmo"));
        assert!(!pattern.matches("world/Map.m2"));
        let invalid = Matcher::new("[", true);
        assert!(!invalid.is_regex());
        assert!(invalid.matches("file[1]"));
    }
}
