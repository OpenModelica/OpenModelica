//! The padding of `OMC_W` (util/omc_abi.h) for the mirror `src/abi.rs`. Used by
//! the build scripts of this crate and of `openmodelica_codegen_wasm_jit`.

/// How many 8-byte words `OMC_W` gives a member of this type: a pointer, `size_t`
/// or `long` one, an array of them as many as it has elements; `None` for a
/// member that keeps its own layout.
fn words(ty: &syn::Type, aliases: &std::collections::HashMap<String, syn::Type>) -> Option<syn::Expr> {
    match ty {
        syn::Type::Ptr(_) | syn::Type::FnPtr(_) => Some(syn::parse_quote!(1)),
        syn::Type::Array(a) => words(&a.elem, aliases).map(|_| a.len.clone()),
        syn::Type::Path(p) => {
            let name = p.path.segments.last()?.ident.to_string();
            match name.as_str() {
                "Option" | "usize" | "isize" | "size_t" | "c_long" | "c_ulong" => Some(syn::parse_quote!(1)),
                "rtclock_t" => Some(syn::parse_quote!(2)),
                _ => words(aliases.get(&name)?, aliases),
            }
        }
        _ => None,
    }
}

/// `src/abi.rs` with the padding of `OMC_W` (util/omc_abi.h): in front of each
/// pointer, `size_t`, `long` or `rtclock_t` member a marker that aligns it to 8,
/// after it the bytes that make it a whole number of 8-byte words. Both are empty
/// where the member already is.
pub fn padded_abi(src: &str) -> String {
    let mut file = syn::parse_file(src).expect("parse src/abi.rs");
    file.attrs.clear();
    let aliases = file
        .items
        .iter()
        .filter_map(|item| match item {
            syn::Item::Type(t) => Some((t.ident.to_string(), (*t.ty).clone())),
            _ => None,
        })
        .collect();
    for item in &mut file.items {
        let syn::Item::Struct(s) = item else { continue };
        if !s.attrs.iter().any(|a| a.path().is_ident("repr")) {
            continue;
        }
        let syn::Fields::Named(fields) = &mut s.fields else {
            continue;
        };
        let mut padded = syn::punctuated::Punctuated::<syn::Field, syn::Token![,]>::new();
        for (k, field) in core::mem::take(&mut fields.named).into_iter().enumerate() {
            let Some(n) = words(&field.ty, &aliases) else {
                padded.push(field);
                continue;
            };
            let cfgs: Vec<&syn::Attribute> = field.attrs.iter().filter(|a| a.path().is_ident("cfg")).collect();
            let ty = &field.ty;
            let align = quote::format_ident!("_omc_align{k}");
            let pad = quote::format_ident!("_omc_pad{k}");
            let before: syn::FieldsNamed = syn::parse_quote!({ #(#cfgs)* pub #align: [u64; 0] });
            let after: syn::FieldsNamed =
                syn::parse_quote!({ #(#cfgs)* pub #pad: [u8; 8 * (#n) - core::mem::size_of::<#ty>()] });
            padded.extend(before.named);
            padded.push(field);
            padded.extend(after.named);
        }
        fields.named = padded;
    }
    quote::quote!(#file).to_string()
}
