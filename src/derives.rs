// Derive identity and helper attributes, used to recognize derive helper paths during API path replacement.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Derive {
    pub(crate) name: &'static str,
    pub(crate) krate: Option<&'static str>,
    pub(crate) helpers: &'static [&'static str],
}

impl Derive {
    const fn builtin(name: &'static str) -> Self {
        Self {
            name,
            krate: None,
            helpers: &[],
        }
    }

    const fn external(krate: &'static str, name: &'static str, helpers: &'static [&'static str]) -> Self {
        Self {
            name,
            krate: Some(krate),
            helpers,
        }
    }

    pub(crate) fn matches(&self, name: &str, krate: &str, builtin: bool) -> bool {
        self.name == name
            && match self.krate {
                None => builtin,
                Some(expected) => krate == expected,
            }
    }
}

pub(crate) fn resolve(name: &str, krate: &str, builtin: bool) -> Option<&'static Derive> {
    DERIVES.iter().find(|derive| derive.matches(name, krate, builtin))
}

pub(crate) fn helpers(name: &str, krate: &str, builtin: bool) -> Option<&'static [&'static str]> {
    if builtin {
        Some(&[])
    } else {
        resolve(name, krate, false).map(|derive| derive.helpers)
    }
}

pub(crate) const DERIVES: &[Derive] = &[
    Derive::builtin("Debug"),
    Derive::external("derive_more_impl", "Debug", &["debug"]),
    Derive::external("derive_more_impl", "Display", &["display"]),
    Derive::external("strum_macros", "Display", &["strum"]),
    Derive::external("derive_more_impl", "Error", &["error"]),
    Derive::external("thiserror_impl", "Error", &["error", "from", "source", "backtrace"]),
    Derive::builtin("Clone"),
    Derive::builtin("Copy"),
    Derive::builtin("Default"),
    Derive::external("derive_more_impl", "Constructor", &[]),
    Derive::builtin("PartialEq"),
    Derive::external("derive_more_impl", "PartialEq", &["partial_eq"]),
    Derive::builtin("Eq"),
    Derive::external("derive_more_impl", "Eq", &["eq"]),
    Derive::builtin("PartialOrd"),
    Derive::builtin("Ord"),
    Derive::builtin("Hash"),
    Derive::external("serde_derive", "Serialize", &["serde"]),
    Derive::external("serde_repr", "Serialize_repr", &[]),
    Derive::external("serde_derive", "Deserialize", &["serde"]),
    Derive::external("serde_repr", "Deserialize_repr", &["serde"]),
    Derive::external("is_empty_derive", "IsEmpty", &["is_empty"]),
    Derive::external("derive_more_impl", "IsVariant", &["is_variant"]),
    Derive::external("strum_macros", "EnumIs", &["strum"]),
    Derive::external("strum_macros", "EnumCount", &["strum"]),
    Derive::external("strum_macros", "VariantNames", &["strum"]),
    Derive::external("strum_macros", "VariantArray", &["strum"]),
    Derive::external("strum_macros", "EnumProperty", &["strum"]),
    Derive::external("strum_macros", "EnumMessage", &["strum"]),
    Derive::external("derive_more_impl", "From", &["from"]),
    Derive::external("derive_more_impl", "TryFrom", &["try_from"]),
    Derive::external("derive_more_impl", "FromStr", &["from_str"]),
    Derive::external("strum_macros", "EnumString", &["strum"]),
    Derive::external("strum_macros", "FromRepr", &["strum"]),
    Derive::external("derive_more_impl", "AsRef", &["as_ref"]),
    Derive::external("strum_macros", "AsRefStr", &["strum"]),
    Derive::external("derive_more_impl", "AsMut", &["as_mut"]),
    Derive::external("derive_more_impl", "Deref", &["deref"]),
    Derive::external("derive_more_impl", "DerefMut", &["deref_mut"]),
    Derive::external("derive_more_impl", "Index", &["index"]),
    Derive::external("derive_more_impl", "IndexMut", &["index_mut"]),
    Derive::external("derive_more_impl", "Unwrap", &["unwrap"]),
    Derive::external("derive_more_impl", "TryUnwrap", &["try_unwrap"]),
    Derive::external("strum_macros", "EnumTryAs", &["strum"]),
    Derive::external("derive_more_impl", "IntoIterator", &["into_iterator"]),
    Derive::external("strum_macros", "EnumIter", &["strum"]),
    Derive::external("derive_more_impl", "Add", &["add"]),
    Derive::external("derive_more_impl", "Sub", &["sub"]),
    Derive::external("derive_more_impl", "BitAnd", &["bitand"]),
    Derive::external("derive_more_impl", "BitOr", &["bitor"]),
    Derive::external("derive_more_impl", "BitXor", &["bitxor"]),
    Derive::external("derive_more_impl", "AddAssign", &["add_assign"]),
    Derive::external("derive_more_impl", "SubAssign", &["sub_assign"]),
    Derive::external("derive_more_impl", "BitAndAssign", &["bitand_assign"]),
    Derive::external("derive_more_impl", "BitOrAssign", &["bitor_assign"]),
    Derive::external("derive_more_impl", "BitXorAssign", &["bitxor_assign"]),
    Derive::external("derive_more_impl", "Binary", &["binary"]),
    Derive::external("derive_more_impl", "Octal", &["octal"]),
    Derive::external("derive_more_impl", "LowerHex", &["lower_hex"]),
    Derive::external("derive_more_impl", "UpperHex", &["upper_hex"]),
    Derive::external("derive_more_impl", "LowerExp", &["lower_exp"]),
    Derive::external("derive_more_impl", "UpperExp", &["upper_exp"]),
    Derive::external("derive_more_impl", "Pointer", &["pointer"]),
    Derive::external("derive_more_impl", "Into", &["into"]),
    Derive::external("derive_more_impl", "Mul", &["mul"]),
    Derive::external("derive_more_impl", "Div", &["div"]),
    Derive::external("derive_more_impl", "Rem", &["rem"]),
    Derive::external("derive_more_impl", "Shr", &["shr"]),
    Derive::external("derive_more_impl", "Shl", &["shl"]),
    Derive::external("derive_more_impl", "MulAssign", &["mul_assign"]),
    Derive::external("derive_more_impl", "DivAssign", &["div_assign"]),
    Derive::external("derive_more_impl", "RemAssign", &["rem_assign"]),
    Derive::external("derive_more_impl", "ShrAssign", &["shr_assign"]),
    Derive::external("derive_more_impl", "ShlAssign", &["shl_assign"]),
    Derive::external("derive_more_impl", "Not", &[]),
    Derive::external("derive_more_impl", "Neg", &[]),
    Derive::external("derive_more_impl", "Sum", &[]),
    Derive::external("derive_more_impl", "Product", &[]),
    Derive::external("derive_more_impl", "TryInto", &["try_into"]),
    Derive::external("strum_macros", "EnumVariantNames", &["strum"]),
    Derive::external("strum_macros", "AsStaticStr", &["strum"]),
    Derive::external("strum_macros", "IntoStaticStr", &["strum"]),
    Derive::external("strum_macros", "ToString", &["strum"]),
    Derive::external("strum_macros", "EnumTable", &["strum"]),
    Derive::external("strum_macros", "EnumDiscriminants", &["strum", "strum_discriminants"]),
];

#[cfg(test)]
mod tests {
    use super::{
        helpers,
        resolve,
    };

    #[test]
    fn helpers_follow_the_exact_derive_identity() {
        assert_eq!(helpers("Debug", "core", true), Some(&[][..]));
        assert_eq!(helpers("Debug", "derive_more_impl", false), Some(&["debug"][..]));
        assert_eq!(helpers("Display", "strum_macros", false), Some(&["strum"][..]));
        assert_eq!(helpers("Debug", "strum_macros", false), None);
        assert_eq!(
            helpers("Error", "thiserror_impl", false),
            Some(&["error", "from", "source", "backtrace"][..])
        );

        for (derive, helper) in [("Add", "add"), ("SubAssign", "sub_assign"), ("ShrAssign", "shr_assign")] {
            let registered = resolve(derive, "derive_more_impl", false).unwrap_or_else(|| panic!("missing {derive}"));
            assert_eq!(registered.helpers, &[helper]);
        }
    }
}
