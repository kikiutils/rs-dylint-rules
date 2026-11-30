use rustc_hir as hir;
use rustc_lint::LateContext;
use rustc_span::{
    Span,
    hygiene::{
        ExpnKind,
        MacroKind,
    },
};

// The generated impl's expansion points back to the derive path inside the source attribute.
pub(super) fn call_site_and_helpers(
    cx: &LateContext<'_>,
    item: &hir::Item<'_>,
) -> Option<(Span, &'static [&'static str])> {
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

    Some((expansion.call_site, helpers))
}

// Known derives whose expansion only reads the item, with the helper attributes they accept.
fn external_helpers(krate: &str, name: &str) -> Option<&'static [&'static str]> {
    Some(match (krate, name) {
        ("derive_more_impl", _) => match name {
            "Add" => &["add"],
            "AddAssign" => &["add_assign"],
            "AsMut" => &["as_mut"],
            "AsRef" => &["as_ref"],
            "Binary" => &["binary"],
            "BitAnd" => &["bitand"],
            "BitAndAssign" => &["bitand_assign"],
            "BitOr" => &["bitor"],
            "BitOrAssign" => &["bitor_assign"],
            "BitXor" => &["bitxor"],
            "BitXorAssign" => &["bitxor_assign"],
            "Debug" => &["debug"],
            "Deref" => &["deref"],
            "DerefMut" => &["deref_mut"],
            "Display" => &["display"],
            "Div" => &["div"],
            "DivAssign" => &["div_assign"],
            "Eq" => &["eq"],
            "Error" => &["error"],
            "From" => &["from"],
            "FromStr" => &["from_str"],
            "Index" => &["index"],
            "IndexMut" => &["index_mut"],
            "Into" => &["into"],
            "IntoIterator" => &["into_iterator"],
            "IsVariant" => &["is_variant"],
            "LowerExp" => &["lower_exp"],
            "LowerHex" => &["lower_hex"],
            "Mul" => &["mul"],
            "MulAssign" => &["mul_assign"],
            "Octal" => &["octal"],
            "PartialEq" => &["partial_eq"],
            "Pointer" => &["pointer"],
            "Rem" => &["rem"],
            "RemAssign" => &["rem_assign"],
            "Shl" => &["shl"],
            "ShlAssign" => &["shl_assign"],
            "Shr" => &["shr"],
            "ShrAssign" => &["shr_assign"],
            "Sub" => &["sub"],
            "SubAssign" => &["sub_assign"],
            "TryFrom" => &["try_from"],
            "TryInto" => &["try_into"],
            "TryUnwrap" => &["try_unwrap"],
            "Unwrap" => &["unwrap"],
            "UpperExp" => &["upper_exp"],
            "UpperHex" => &["upper_hex"],
            "Constructor" | "Neg" | "Not" | "Product" | "Sum" => &[],
            _ => return None,
        },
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
