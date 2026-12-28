//! Compare a logical witness against emitted control declarations. Parse both
//! with syn, without compiling, evaluating includes or executing the provider.
use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, Read};

use syn::parse::{Parse, ParseStream};
use syn::{Expr, Ident, LitBool, LitStr, Token, Type, parenthesized};

const LIMIT: u64 = 16 * 1024 * 1024;

#[derive(PartialEq)]
struct Member {
    property: Ident,
    tag: Vec<String>,
    key: String,
    location: Ident,
    required: bool,
    rule: Vec<String>,
}

#[derive(PartialEq)]
struct Model {
    one: Vec<String>,
    maybe: Vec<String>,
    money: bool,
    fields: Vec<Member>,
}

// Parse whole expressions and types, preserving all tokens (including
// grouped subtrees and literal spelling) except nonfunctional rustdoc.
fn capture<T: Parse>(input: ParseStream<'_>) -> syn::Result<Vec<String>> {
    let mut cursor = input.cursor();
    let _: T = input.parse()?;
    let mut result = Vec::new();
    while cursor != input.cursor() {
        let (token, next) = cursor
            .token_tree()
            .ok_or_else(|| input.error("missing token"))?;
        result.push(token.to_string());
        cursor = next;
    }
    Ok(result)
}

impl Parse for Member {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        let property = input.parse()?;
        input.parse::<Token![:]>()?;
        let tag = capture::<Type>(input)?;
        input.parse::<Token![=]>()?;
        let args;
        parenthesized!(args in input);
        let key = args.parse::<LitStr>()?.value();
        args.parse::<Token![,]>()?;
        let location = args.parse()?;
        args.parse::<Token![,]>()?;
        let required = args.parse::<LitBool>()?.value;
        args.parse::<Token![,]>()?;
        let rule = capture::<Expr>(&args)?;
        args.parse::<Token![,]>()?;
        args.parse::<LitStr>()?;
        if !args.is_empty() {
            return Err(args.error("unexpected field argument"));
        }
        input.parse::<Token![;]>()?;
        Ok(Self {
            property,
            tag,
            key,
            location,
            required,
            rule,
        })
    }
}

impl Parse for Model {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        input.parse::<Ident>()?;
        input.parse::<Token![,]>()?;
        input.parse::<LitStr>()?;
        input.parse::<Token![,]>()?;
        let one = capture::<Expr>(input)?;
        input.parse::<Token![,]>()?;
        let maybe = capture::<Expr>(input)?;
        input.parse::<Token![,]>()?;
        let money = input.parse::<LitBool>()?.value;
        input.parse::<Token![;]>()?;
        let mut fields = Vec::new();
        while !input.is_empty() {
            fields.push(input.parse()?);
        }
        Ok(Self {
            one,
            maybe,
            money,
            fields,
        })
    }
}

#[derive(PartialEq)]
enum Declaration {
    Model(Model),
    Binding(String),
}

fn items(text: &str) -> Result<Vec<syn::Item>, String> {
    let file = syn::parse_file(text).map_err(|e| e.to_string())?;
    if file.attrs.iter().any(|a| !a.path().is_ident("doc")) {
        return Err("unreviewed inner attribute".into());
    }
    Ok(file.items)
}

fn exports(text: &str) -> Result<BTreeSet<String>, String> {
    let mut result = BTreeSet::new();
    for item in items(text)? {
        let binding = match item {
            syn::Item::Mod(m)
                if m.content.is_none() && m.attrs.iter().all(|a| a.path().is_ident("doc")) =>
            {
                let prefix = match m.vis {
                    syn::Visibility::Public(_) => "pub ",
                    syn::Visibility::Inherited => "",
                    _ => continue,
                };
                format!("{prefix}mod {}", m.ident)
            }
            syn::Item::Use(u)
                if matches!(u.vis, syn::Visibility::Public(_))
                    && u.leading_colon.is_none()
                    && u.attrs.iter().all(|a| a.path().is_ident("doc")) =>
            {
                let syn::UseTree::Path(p) = u.tree else {
                    continue;
                };
                if !matches!(*p.tree, syn::UseTree::Glob(_)) {
                    continue;
                }
                format!("pub use {}::*", p.ident)
            }
            _ => continue,
        };
        if !result.insert(binding.clone()) {
            return Err(format!("duplicate export: {binding}"));
        }
    }
    Ok(result)
}

fn compare_exports(expected: &str, actual: &str) -> Result<(), String> {
    auxiliary(actual)?;
    let expected = exports(expected)?;
    if expected.is_empty() {
        return Err("no export evidence".into());
    }
    // Unrelated optional catalog lookups are not operation evidence.
    if let Some(binding) = expected.difference(&exports(actual)?).next() {
        return Err(format!("missing unconditional binding: {binding}"));
    }
    Ok(())
}

fn auxiliary(actual: &str) -> Result<(), String> {
    // A standalone lookup shard can be feature-gated. Its declarations
    // are never operation evidence, conditional or not.
    let file = syn::parse_file(actual).map_err(|e| e.to_string())?;
    if let Some(name) = declarations(file.items)?.keys().next() {
        return Err(format!("declaration outside interface parts: {name}"));
    }
    Ok(())
}

fn matches_path(path: &syn::Path, base: &str, name: &str) -> bool {
    path.leading_colon.is_none()
        && path.segments.len() == 2
        && path
            .segments
            .iter()
            .zip([base, name])
            .all(|(segment, expected)| segment.ident == expected && segment.arguments.is_empty())
}

// This public path is outside the generated concrete constructor. The
// integration test separately proves the typed signature and exact JSON.
fn acl_helper(actual: &str) -> Result<(), String> {
    let mut found = false;
    for item in items(actual)? {
        let syn::Item::Impl(block) = item else {
            continue;
        };
        let Type::Path(target) = &*block.self_ty else {
            continue;
        };
        if target.qself.is_some()
            || !matches_path(&target.path, "v2", "AclRuleInput")
            || block.trait_.is_some()
            || !block.attrs.is_empty()
        {
            continue;
        }
        for item in block.items {
            let syn::ImplItem::Fn(method) = item else {
                continue;
            };
            if method.sig.ident != "without_description" {
                continue;
            }
            if found
                || !matches!(method.vis, syn::Visibility::Public(_))
                || method.attrs.iter().any(|a| !a.path().is_ident("doc"))
                || method.sig.inputs.len() != 6
                || method.sig.receiver().is_some()
            {
                return Err("unavailable or changed public ACL null helper".into());
            }
            let Some(syn::Stmt::Expr(Expr::MethodCall(call), None)) = method.block.stmts.last()
            else {
                return Err("review changed ACL null construction".into());
            };
            if call.method != "with_null"
                || call.args.len() != 1
                || !matches!(call.args.first(), Some(Expr::Path(p))
                    if p.qself.is_none() && matches_path(&p.path, "Self", "DESCRIPTION"))
            {
                return Err("missing explicit null for ACL rule description".into());
            }
            found = true;
        }
    }
    if !found {
        return Err("missing AclRuleInput::without_description".into());
    }
    Ok(())
}

fn declarations(items: Vec<syn::Item>) -> Result<BTreeMap<String, Declaration>, String> {
    let mut map = BTreeMap::new();
    for item in items {
        let syn::Item::Macro(item) = item else {
            continue;
        };
        let path: Vec<_> = item
            .mac
            .path
            .segments
            .iter()
            .map(|p| p.ident.to_string())
            .collect();
        let kind = path.join("::");
        if !matches!(
            kind.as_str(),
            "sdk::define::model" | "sdk::define::constructor" | "sdk::define::operation"
        ) {
            continue;
        }
        let name = item
            .mac
            .tokens
            .clone()
            .into_iter()
            .next()
            .ok_or("missing model")?;
        let id = format!("{kind} {name}");
        if !item.attrs.is_empty() {
            return Err(format!("conditional or attributed declaration: {id}"));
        }
        let declaration = if kind == "sdk::define::model" {
            Declaration::Model(item.mac.parse_body().map_err(|e| format!("{id}: {e}"))?)
        } else {
            // Constructor order, required arguments and the full operation
            // expression are all functional, including nested policy literals.
            Declaration::Binding(item.mac.tokens.to_string())
        };
        if map.insert(id.clone(), declaration).is_some() {
            return Err(format!("duplicate declaration: {id}"));
        }
    }
    Ok(map)
}

fn compare(expected: &str, actual: &str) -> Result<(), String> {
    let expected = declarations(items(expected)?)?;
    if expected.is_empty() {
        return Err("no projection evidence".into());
    }
    let mut actual = declarations(items(actual)?)?;
    for (name, spec) in expected {
        let found = actual
            .remove(&name)
            .ok_or_else(|| format!("missing {name}"))?;
        if found == spec {
            continue;
        }
        if let (Declaration::Model(a), Declaration::Model(b)) = (&spec, &found) {
            for (index, field) in a.fields.iter().enumerate() {
                if Some(field) != b.fields.get(index) {
                    return Err(format!(
                        "{name}: missing or changed {}.{}",
                        field.location, field.key
                    ));
                }
            }
        }
        return Err(format!("changed declaration: {name}"));
    }
    if let Some(name) = actual.keys().next() {
        return Err(format!("unexpected declaration: {name}"));
    }
    Ok(())
}

fn run() -> Result<(), String> {
    let mut data = String::new();
    if io::stdin()
        .take(LIMIT + 1)
        .read_to_string(&mut data)
        .map_err(|e| e.to_string())?
        > LIMIT as usize
    {
        return Err("projection exceeds audit limit".into());
    }
    let (expected, actual) = data.split_once('\0').ok_or("missing catalog")?;
    match std::env::args().nth(1).as_deref() {
        Some("--exports") => compare_exports(expected, actual),
        Some("--auxiliary") => auxiliary(actual),
        Some("--acl-helper") => acl_helper(actual),
        None => compare(expected, actual),
        _ => Err("unknown mode".into()),
    }
}

fn main() {
    if let Err(error) = run() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const MODEL: &str = r#"sdk::define::model! { Test, "", &[], &[], false;
        FIELD: sdk::Text = ("field", Body, false, sdk::Rule::new(sdk::schema::Kind::String), "doc");
    }"#;

    #[test]
    fn checks_real_syntax_not_prose_or_comments() {
        assert!(compare(MODEL, &MODEL.replace("doc", "other")).is_ok());
        assert!(compare(MODEL, &format!("/* {MODEL} */")).is_err());
        assert!(compare(MODEL, &format!("#[cfg(any())] {MODEL}")).is_err());
        assert!(compare(MODEL, &format!("{MODEL}{MODEL}")).is_err());
        for (old, new) in [
            ("Body", "Query"),
            ("sdk::Text", "bool"),
            ("false", "true"),
            ("String", "Uuid"),
        ] {
            assert!(compare(MODEL, &MODEL.replace(old, new)).is_err());
        }
    }

    #[test]
    fn requires_public_bindings_even_with_extra_lookup_exports() {
        let conditional = r#"#![cfg(feature = "lookup")]"#;
        assert!(auxiliary(&format!("{conditional} pub fn lookup() {{}}")).is_ok());
        assert!(auxiliary(&format!("{conditional} {MODEL}")).is_err());
        assert!(compare(MODEL, &format!("{conditional} {MODEL}")).is_err());
        let branch = "pub mod service;";
        assert!(compare_exports(branch, "mod service;").is_err());
        assert!(compare_exports(branch, "/// API\npub mod service; pub mod lookup;").is_ok());
        let leaf = "mod part_0; pub use part_0::*;";
        assert!(compare_exports(leaf, "mod part_0;").is_err());
        assert!(compare_exports(leaf, "mod part_0; use part_0::*;").is_err());
        assert!(compare_exports(leaf, &format!("#[cfg(any())] {leaf}")).is_err());
        assert!(compare_exports(leaf, &format!("{leaf} pub use lookup::get;")).is_ok());
    }

    #[test]
    fn acl_null_requires_the_actual_public_method_and_member() {
        let source = r#"impl v2::AclRuleInput {
            pub fn without_description(a: A, b: B, c: C, d: D, e: E, f: F) -> Result<Self> {
                Record::empty().with_null(Self::DESCRIPTION)
            }
        }"#;
        assert!(acl_helper(source).is_ok());
        assert!(acl_helper(&format!("/* {source} */")).is_err());
        for (old, new) in [
            ("AclRuleInput", "AclRule"),
            ("without_description", "other"),
            ("pub fn", "pub(crate) fn"),
            ("pub fn", "#[cfg(any())] pub fn"),
            ("with_null", "with_default"),
            ("Self::DESCRIPTION", "Other::DESCRIPTION"),
            ("DESCRIPTION", "NOTES"),
        ] {
            assert!(acl_helper(&source.replace(old, new)).is_err());
        }
    }
}
