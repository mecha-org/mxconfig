//! `client!`: a typed client generated from a schema at compile time.

use std::path::PathBuf;

use proc_macro::{Delimiter, Group, Spacing, TokenStream, TokenTree};

/// `mxconfig::client!`, given the path to mxconfig and a `;` first.
#[proc_macro]
pub fn client(input: TokenStream) -> TokenStream {
    let mut input = input.into_iter();
    let krate: TokenStream = input.by_ref().take_while(|t| !is_punct(t, ';')).collect();
    match expand(input.collect()) {
        Ok(code) => with_crate(code, &krate),
        Err(message) => format!("compile_error!({message:?});")
            .parse()
            .expect("an escaped string is one token"),
    }
}

/// `code` with each `::mxconfig` replaced by `krate`, the only way codegen names it.
fn with_crate(code: TokenStream, krate: &TokenStream) -> TokenStream {
    let mut out: Vec<TokenTree> = Vec::new();
    for token in code {
        match token {
            TokenTree::Ident(name) if after_path_sep(&out) && name.to_string() == "mxconfig" => {
                out.truncate(out.len() - 2);
                out.extend(krate.clone());
            }
            TokenTree::Group(group) => {
                let mut new = Group::new(group.delimiter(), with_crate(group.stream(), krate));
                new.set_span(group.span());
                out.push(TokenTree::Group(new));
            }
            token => out.push(token),
        }
    }
    out.into_iter().collect()
}

/// Whether `tokens` end in `::`.
fn after_path_sep(tokens: &[TokenTree]) -> bool {
    match tokens {
        [.., TokenTree::Punct(a), b] => {
            a.as_char() == ':' && a.spacing() == Spacing::Joint && is_punct(b, ':')
        }
        _ => false,
    }
}

fn is_punct(token: &TokenTree, c: char) -> bool {
    matches!(token, TokenTree::Punct(p) if p.as_char() == c)
}

fn expand(input: TokenStream) -> Result<TokenStream, String> {
    let root =
        std::env::var("CARGO_MANIFEST_DIR").map_err(|e| format!("CARGO_MANIFEST_DIR: {e}"))?;
    let Arguments {
        path: relative,
        keys,
        name,
    } = arguments(input)?;
    let path = PathBuf::from(root).join(&relative);
    let at = |e: &dyn std::fmt::Display| format!("{relative}: {e}");
    let source = std::fs::read_to_string(&path).map_err(|e| at(&e))?;
    let mut schema = mxconfig_schema::Schema::parse(&source).map_err(|e| at(&e))?;
    if let Some(keys) = keys {
        let keys: Vec<&str> = keys.iter().map(String::as_str).collect();
        schema = schema.trimmed(&keys).map_err(|e| at(&e))?;
    }
    let code = mxconfig_codegen::rust(&schema, name.as_deref()).map_err(|e| at(&e))?;
    // Cargo rebuilds a crate when a file it includes changes.
    let tracked = format!(
        "const _: &str = include_str!({:?});",
        path.display().to_string()
    );
    format!("{code}\n{tracked}").parse().map_err(|e| at(&e))
}

/// The usage `client!` accepts.
const USAGE: &str = "expected a string literal, then optional `keys` and `name`, as in `client!(\"schema/org.example.app.toml\", keys = [\"colors.accent\"], name = \"app\")`";

/// What `client!` was given.
struct Arguments {
    path: String,
    keys: Option<Vec<String>>,
    name: Option<String>,
}

/// The path in `client!("...")`, then the `keys = [...]` and `name = "..."` options.
fn arguments(input: TokenStream) -> Result<Arguments, String> {
    let mut tokens = input.into_iter();
    let path = tokens.next().as_ref().and_then(string).ok_or(USAGE)?;
    let mut args = Arguments {
        path,
        keys: None,
        name: None,
    };
    while let Some(comma) = tokens.next() {
        let (Some(TokenTree::Ident(option)), Some(eq), Some(value)) =
            (tokens.next(), tokens.next(), tokens.next())
        else {
            return Err(USAGE.into());
        };
        if !is_punct(&comma, ',') || !is_punct(&eq, '=') {
            return Err(USAGE.into());
        }
        match (option.to_string().as_str(), &value) {
            ("keys", TokenTree::Group(list))
                if list.delimiter() == Delimiter::Bracket && args.keys.is_none() =>
            {
                let items = list.stream().into_iter().filter(|t| !is_punct(t, ','));
                args.keys = Some(
                    items
                        .map(|t| string(&t))
                        .collect::<Option<_>>()
                        .ok_or(USAGE)?,
                );
            }
            ("name", value) if args.name.is_none() => {
                args.name = Some(string(value).ok_or(USAGE)?);
            }
            _ => return Err(USAGE.into()),
        }
    }
    Ok(args)
}

/// The text of a plain string literal.
fn string(token: &TokenTree) -> Option<String> {
    let TokenTree::Literal(literal) = token else {
        return None;
    };
    let text = literal.to_string();
    text.strip_prefix('"')
        .and_then(|text| text.strip_suffix('"'))
        .filter(|text| !text.contains('\\'))
        .map(str::to_string)
}
