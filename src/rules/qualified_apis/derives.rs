use rustc_hir as hir;
use rustc_lint::LateContext;
use rustc_span::{
    Span,
    hygiene::{
        ExpnKind,
        MacroKind,
    },
};

// Derive expansions surface as impls whose expansion data names the derive and
// its call site, which is the derive path inside the original attribute. Derives
// on macro-generated items have a generated call site and are skipped.
pub(super) fn derive(
    cx: &LateContext<'_>,
    item: &hir::Item<'_>,
) -> Option<(Span, hir::HirId, &'static [&'static str])> {
    if !matches!(item.kind, hir::ItemKind::Impl(_)) {
        return None;
    }

    let expansion = item.span.ctxt().outer_expn_data();
    if !matches!(expansion.kind, ExpnKind::Macro(MacroKind::Derive, _)) || expansion.call_site.from_expansion() {
        return None;
    }

    let definition = expansion.macro_def_id?;
    let helpers = helpers(
        cx.tcx.item_name(definition).as_str(),
        cx.tcx.crate_name(definition.krate).as_str(),
        cx.tcx.is_builtin_derived(item.owner_id.to_def_id()),
    )?;

    // The generated impl sits in the module of the deriving item.
    Some((expansion.call_site, item.hir_id(), helpers))
}

// Known derives whose expansion only reads the item, with the helper attributes they accept.
struct Derive {
    krate: &'static str,
    name: &'static str,
    helpers: &'static [&'static str],
}

const fn external(krate: &'static str, name: &'static str, helpers: &'static [&'static str]) -> Derive {
    Derive { krate, name, helpers }
}

// Builtin derives are identified by the compiler rather than by name, since
// other crates export derives with the same names.
fn helpers(name: &str, krate: &str, builtin: bool) -> Option<&'static [&'static str]> {
    if builtin {
        return Some(&[]);
    }

    DERIVES
        .iter()
        .find(|derive| derive.name == name && derive.krate == krate)
        .map(|derive| derive.helpers)
}

const DERIVES: &[Derive] = &[
    external("derive_more_impl", "Debug", &["debug"]),
    external("derive_more_impl", "Display", &["display"]),
    external("strum_macros", "Display", &["strum"]),
    external("derive_more_impl", "Error", &["error"]),
    external("thiserror_impl", "Error", &["error", "from", "source", "backtrace"]),
    external("derive_more_impl", "Constructor", &[]),
    external("derive_more_impl", "PartialEq", &["partial_eq"]),
    external("derive_more_impl", "Eq", &["eq"]),
    external("serde_derive", "Serialize", &["serde"]),
    external("serde_repr", "Serialize_repr", &[]),
    external("serde_derive", "Deserialize", &["serde"]),
    external("serde_repr", "Deserialize_repr", &["serde"]),
    external("is_empty_derive", "IsEmpty", &["is_empty"]),
    external("derive_more_impl", "IsVariant", &["is_variant"]),
    external("strum_macros", "EnumIs", &["strum"]),
    external("strum_macros", "EnumCount", &["strum"]),
    external("strum_macros", "VariantNames", &["strum"]),
    external("strum_macros", "VariantArray", &["strum"]),
    external("strum_macros", "EnumProperty", &["strum"]),
    external("strum_macros", "EnumMessage", &["strum"]),
    external("derive_more_impl", "From", &["from"]),
    external("derive_more_impl", "TryFrom", &["try_from"]),
    external("derive_more_impl", "FromStr", &["from_str"]),
    external("strum_macros", "EnumString", &["strum"]),
    external("strum_macros", "FromRepr", &["strum"]),
    external("derive_more_impl", "AsRef", &["as_ref"]),
    external("strum_macros", "AsRefStr", &["strum"]),
    external("derive_more_impl", "AsMut", &["as_mut"]),
    external("derive_more_impl", "Deref", &["deref"]),
    external("derive_more_impl", "DerefMut", &["deref_mut"]),
    external("derive_more_impl", "Index", &["index"]),
    external("derive_more_impl", "IndexMut", &["index_mut"]),
    external("derive_more_impl", "Unwrap", &["unwrap"]),
    external("derive_more_impl", "TryUnwrap", &["try_unwrap"]),
    external("strum_macros", "EnumTryAs", &["strum"]),
    external("derive_more_impl", "IntoIterator", &["into_iterator"]),
    external("strum_macros", "EnumIter", &["strum"]),
    external("derive_more_impl", "Add", &["add"]),
    external("derive_more_impl", "Sub", &["sub"]),
    external("derive_more_impl", "BitAnd", &["bitand"]),
    external("derive_more_impl", "BitOr", &["bitor"]),
    external("derive_more_impl", "BitXor", &["bitxor"]),
    external("derive_more_impl", "AddAssign", &["add_assign"]),
    external("derive_more_impl", "SubAssign", &["sub_assign"]),
    external("derive_more_impl", "BitAndAssign", &["bitand_assign"]),
    external("derive_more_impl", "BitOrAssign", &["bitor_assign"]),
    external("derive_more_impl", "BitXorAssign", &["bitxor_assign"]),
    external("derive_more_impl", "Binary", &["binary"]),
    external("derive_more_impl", "Octal", &["octal"]),
    external("derive_more_impl", "LowerHex", &["lower_hex"]),
    external("derive_more_impl", "UpperHex", &["upper_hex"]),
    external("derive_more_impl", "LowerExp", &["lower_exp"]),
    external("derive_more_impl", "UpperExp", &["upper_exp"]),
    external("derive_more_impl", "Pointer", &["pointer"]),
    external("derive_more_impl", "Into", &["into"]),
    external("derive_more_impl", "Mul", &["mul"]),
    external("derive_more_impl", "Div", &["div"]),
    external("derive_more_impl", "Rem", &["rem"]),
    external("derive_more_impl", "Shr", &["shr"]),
    external("derive_more_impl", "Shl", &["shl"]),
    external("derive_more_impl", "MulAssign", &["mul_assign"]),
    external("derive_more_impl", "DivAssign", &["div_assign"]),
    external("derive_more_impl", "RemAssign", &["rem_assign"]),
    external("derive_more_impl", "ShrAssign", &["shr_assign"]),
    external("derive_more_impl", "ShlAssign", &["shl_assign"]),
    external("derive_more_impl", "Not", &[]),
    external("derive_more_impl", "Neg", &[]),
    external("derive_more_impl", "Sum", &[]),
    external("derive_more_impl", "Product", &[]),
    external("derive_more_impl", "TryInto", &["try_into"]),
    external("strum_macros", "EnumVariantNames", &["strum"]),
    external("strum_macros", "AsStaticStr", &["strum"]),
    external("strum_macros", "IntoStaticStr", &["strum"]),
    external("strum_macros", "ToString", &["strum"]),
    external("strum_macros", "EnumTable", &["strum"]),
    external("strum_macros", "EnumDiscriminants", &["strum", "strum_discriminants"]),
];
