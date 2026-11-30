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
pub(super) fn derive(cx: &LateContext<'_>, item: &hir::Item<'_>) -> Option<(Span, &'static [&'static str])> {
    if !matches!(item.kind, hir::ItemKind::Impl(_)) {
        return None;
    }

    let expansion = item.span.ctxt().outer_expn_data();
    if !matches!(expansion.kind, ExpnKind::Macro(MacroKind::Derive, _)) || expansion.call_site.from_expansion() {
        return None;
    }

    let definition = expansion.macro_def_id?;
    let helpers = if cx.tcx.is_builtin_derived(item.owner_id.to_def_id()) {
        &[]
    } else {
        // External crates can export derives with the same names as builtins.
        external_helpers(
            cx.tcx.crate_name(definition.krate).as_str(),
            cx.tcx.item_name(definition).as_str(),
        )?
    };

    // The generated impl sits in the module of the deriving item.
    Some((expansion.call_site, helpers))
}

// Known derives whose expansion only reads the item, with the helper attributes they accept.
fn external_helpers(krate: &str, name: &str) -> Option<&'static [&'static str]> {
    Some(match (krate, name) {
        ("derive_more_impl", "Add") => &["add"],
        ("derive_more_impl", "AddAssign") => &["add_assign"],
        ("derive_more_impl", "AsMut") => &["as_mut"],
        ("derive_more_impl", "AsRef") => &["as_ref"],
        ("derive_more_impl", "Binary") => &["binary"],
        ("derive_more_impl", "BitAnd") => &["bitand"],
        ("derive_more_impl", "BitAndAssign") => &["bitand_assign"],
        ("derive_more_impl", "BitOr") => &["bitor"],
        ("derive_more_impl", "BitOrAssign") => &["bitor_assign"],
        ("derive_more_impl", "BitXor") => &["bitxor"],
        ("derive_more_impl", "BitXorAssign") => &["bitxor_assign"],
        ("derive_more_impl", "Debug") => &["debug"],
        ("derive_more_impl", "Deref") => &["deref"],
        ("derive_more_impl", "DerefMut") => &["deref_mut"],
        ("derive_more_impl", "Display") => &["display"],
        ("derive_more_impl", "Div") => &["div"],
        ("derive_more_impl", "DivAssign") => &["div_assign"],
        ("derive_more_impl", "Eq") => &["eq"],
        ("derive_more_impl", "Error") => &["error"],
        ("derive_more_impl", "From") => &["from"],
        ("derive_more_impl", "FromStr") => &["from_str"],
        ("derive_more_impl", "Index") => &["index"],
        ("derive_more_impl", "IndexMut") => &["index_mut"],
        ("derive_more_impl", "Into") => &["into"],
        ("derive_more_impl", "IntoIterator") => &["into_iterator"],
        ("derive_more_impl", "IsVariant") => &["is_variant"],
        ("derive_more_impl", "LowerExp") => &["lower_exp"],
        ("derive_more_impl", "LowerHex") => &["lower_hex"],
        ("derive_more_impl", "Mul") => &["mul"],
        ("derive_more_impl", "MulAssign") => &["mul_assign"],
        ("derive_more_impl", "Octal") => &["octal"],
        ("derive_more_impl", "PartialEq") => &["partial_eq"],
        ("derive_more_impl", "Pointer") => &["pointer"],
        ("derive_more_impl", "Rem") => &["rem"],
        ("derive_more_impl", "RemAssign") => &["rem_assign"],
        ("derive_more_impl", "Shl") => &["shl"],
        ("derive_more_impl", "ShlAssign") => &["shl_assign"],
        ("derive_more_impl", "Shr") => &["shr"],
        ("derive_more_impl", "ShrAssign") => &["shr_assign"],
        ("derive_more_impl", "Sub") => &["sub"],
        ("derive_more_impl", "SubAssign") => &["sub_assign"],
        ("derive_more_impl", "TryFrom") => &["try_from"],
        ("derive_more_impl", "TryInto") => &["try_into"],
        ("derive_more_impl", "TryUnwrap") => &["try_unwrap"],
        ("derive_more_impl", "Unwrap") => &["unwrap"],
        ("derive_more_impl", "UpperExp") => &["upper_exp"],
        ("derive_more_impl", "UpperHex") => &["upper_hex"],
        ("derive_more_impl", "Constructor" | "Neg" | "Not" | "Product" | "Sum") => &[],
        ("is_empty_derive", "IsEmpty") => &["is_empty"],
        ("serde_derive", "Deserialize" | "Serialize") => &["serde"],
        ("serde_repr", "Deserialize_repr") => &["serde"],
        ("serde_repr", "Serialize_repr") => &[],
        ("strum_macros", "EnumDiscriminants") => &["strum", "strum_discriminants"],
        (
            "strum_macros",
            "AsRefStr" | "AsStaticStr" | "Display" | "EnumCount" | "EnumIs" | "EnumIter" | "EnumMessage"
            | "EnumProperty" | "EnumString" | "EnumTable" | "EnumTryAs" | "EnumVariantNames" | "FromRepr"
            | "IntoStaticStr" | "ToString" | "VariantArray" | "VariantNames",
        ) => &["strum"],
        ("thiserror_impl", "Error") => &["error", "from", "source", "backtrace"],
        _ => return None,
    })
}
