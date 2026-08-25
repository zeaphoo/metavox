use std::cmp::Ordering;
use std::fmt;

pub const NAMESPACE_SEPARATOR: char = ':';
pub const DEFAULT_NAMESPACE: &str = "minecraft";

#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Identifier {
    namespace: String,
    path: String,
}

impl Identifier {
    pub fn new(namespace: impl Into<String>, path: impl Into<String>) -> Self {
        let namespace = namespace.into();
        let path = path.into();
        debug_assert!(Self::is_valid_namespace(&namespace), "invalid namespace: {namespace}");
        debug_assert!(Self::is_valid_path(&path), "invalid path: {path}");
        Self { namespace, path }
    }

    pub fn try_new(namespace: &str, path: &str) -> Option<Self> {
        if Self::is_valid_namespace(namespace) && Self::is_valid_path(path) {
            Some(Self { namespace: namespace.to_string(), path: path.to_string() })
        } else {
            None
        }
    }

    pub fn parse(s: &str) -> Self {
        Self::try_parse(s).expect("invalid identifier")
    }

    pub fn try_parse(s: &str) -> Option<Self> {
        let (namespace, path) = Self::split(s);
        Self::try_new(namespace, path)
    }

    fn split(s: &str) -> (&str, &str) {
        match s.find(NAMESPACE_SEPARATOR) {
            Some(0) => (DEFAULT_NAMESPACE, &s[1..]),
            Some(i) => (&s[..i], &s[i + 1..]),
            None => (DEFAULT_NAMESPACE, s),
        }
    }

    pub fn with_default_namespace(path: &str) -> Self {
        Self::new(DEFAULT_NAMESPACE, path)
    }

    pub fn with_path(&self, path: impl Into<String>) -> Self {
        Self { namespace: self.namespace.clone(), path: path.into() }
    }

    pub fn namespace(&self) -> &str {
        &self.namespace
    }

    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn is_valid_namespace(s: &str) -> bool {
        !s.is_empty() && s.chars().all(Self::valid_namespace_char)
    }

    pub fn is_valid_path(s: &str) -> bool {
        !s.is_empty() && s.chars().all(Self::valid_path_char)
    }

    fn valid_namespace_char(c: char) -> bool {
        c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-' || c == '.'
    }

    fn valid_path_char(c: char) -> bool {
        c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-' || c == '.' || c == '/'
    }
}

impl Ord for Identifier {
    fn cmp(&self, other: &Self) -> Ordering {
        self.path.cmp(&other.path).then_with(|| self.namespace.cmp(&other.namespace))
    }
}

impl PartialOrd for Identifier {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for Identifier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}{}", self.namespace, NAMESPACE_SEPARATOR, self.path)
    }
}

impl fmt::Debug for Identifier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Identifier({self})")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_with_namespace() {
        let id = Identifier::parse("minecraft:stone");
        assert_eq!(id.namespace(), "minecraft");
        assert_eq!(id.path(), "stone");
    }

    #[test]
    fn parse_bare_path_defaults_namespace() {
        let id = Identifier::parse("stone");
        assert_eq!(id.namespace(), "minecraft");
        assert_eq!(id.path(), "stone");
    }

    #[test]
    fn parse_colon_at_start() {
        let id = Identifier::parse(":stone");
        assert_eq!(id.namespace(), "minecraft");
        assert_eq!(id.path(), "stone");
    }

    #[test]
    fn parse_nested_path() {
        let id = Identifier::parse("minecraft:worldgen/biome/plains");
        assert_eq!(id.namespace(), "minecraft");
        assert_eq!(id.path(), "worldgen/biome/plains");
    }

    #[test]
    fn display_roundtrip() {
        let id = Identifier::new("mymod", "items/sword");
        assert_eq!(id.to_string(), "mymod:items/sword");
        let parsed = Identifier::parse(&id.to_string());
        assert_eq!(parsed, id);
    }

    #[test]
    fn invalid_namespace_rejected() {
        assert!(Identifier::try_new("MyMod", "stone").is_none());
        assert!(Identifier::try_new("my/mod", "stone").is_none());
        assert!(Identifier::try_new("", "stone").is_none());
    }

    #[test]
    fn invalid_path_rejected() {
        assert!(Identifier::try_new("minecraft", "Stone").is_none());
        assert!(Identifier::try_new("minecraft", "").is_none());
    }

    #[test]
    fn ord_path_first_then_namespace() {
        let a = Identifier::new("aaa", "zzz");
        let b = Identifier::new("zzz", "aaa");
        assert!(b < a); // "aaa" path < "zzz" path
    }

    #[test]
    fn with_path_preserves_namespace() {
        let id = Identifier::new("mymod", "old/path");
        let new = id.with_path("new/path");
        assert_eq!(new.namespace(), "mymod");
        assert_eq!(new.path(), "new/path");
    }
}
