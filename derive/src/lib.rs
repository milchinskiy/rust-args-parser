//! Procedural derives for rust-args-parser.

#![forbid(unsafe_code)]

use proc_macro::TokenStream;
use proc_macro2::{Span, TokenStream as Tokens};
use quote::{quote, quote_spanned};
use std::collections::{BTreeMap, HashSet};
use syn::ext::IdentExt;
use syn::parse::ParseStream;
use syn::spanned::Spanned;
use syn::{
    Attribute, Data, DeriveInput, Expr, Field, Fields, Ident, Lit, LitBool, LitChar, LitStr, Meta, Path, Result, Token,
    Type,
};

#[proc_macro_derive(Parser, attributes(arg, command))]
pub fn parser(input: TokenStream) -> TokenStream {
    derive(input, Flavor::Parser)
}

#[proc_macro_derive(Args, attributes(arg, command))]
pub fn args(input: TokenStream) -> TokenStream {
    derive(input, Flavor::Args)
}

#[proc_macro_derive(Subcommand, attributes(arg, command))]
pub fn subcommand(input: TokenStream) -> TokenStream {
    derive(input, Flavor::Subcommand)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Flavor {
    Parser,
    Args,
    Subcommand,
}

fn derive(input: TokenStream, flavor: Flavor) -> TokenStream {
    let input = syn::parse_macro_input!(input as DeriveInput);
    expand(&input, flavor).unwrap_or_else(syn::Error::into_compile_error).into()
}

#[derive(Default)]
struct Attributes {
    values: BTreeMap<String, (Ident, Option<Expr>)>,
    aliases: Vec<LitStr>,
    groups: Vec<(LitStr, LitStr)>,
    krate: Option<Path>,
}

impl Attributes {
    fn parse(attrs: &[Attribute], namespace: &str, allowed: &[&str]) -> Result<Self> {
        let mut result = Self::default();
        for attr in attrs {
            if attr.path().is_ident(namespace) {
                attr.parse_nested_meta(|meta| {
                    let key = meta.path.get_ident().ok_or_else(|| meta.error("expected an attribute name"))?;
                    let name = key.to_string();
                    if !allowed.contains(&name.as_str()) {
                        return Err(meta.error(format!("unsupported {namespace} attribute `{name}`")));
                    }
                    match name.as_str() {
                        "crate" => {
                            if result.krate.is_some() {
                                return Err(meta.error("duplicate crate attribute"));
                            }
                            result.krate = Some(meta.value()?.parse()?);
                        }
                        "alias" => result.aliases.push(meta.value()?.parse()?),
                        "group" if namespace == "command" => {
                            let contents;
                            syn::parenthesized!(contents in meta.input);
                            result.groups.push(parse_group(&contents)?);
                        }
                        _ => {
                            let value = if meta.input.peek(Token![=]) { Some(meta.value()?.parse()?) } else { None };
                            if result.values.insert(name.clone(), (key.clone(), value)).is_some() {
                                return Err(meta.error(format!("duplicate attribute `{name}`")));
                            }
                        }
                    }
                    Ok(())
                })?;
            }
        }
        Ok(result)
    }

    fn has(&self, name: &str) -> bool {
        self.values.contains_key(name)
    }

    fn optional(&self, name: &str) -> Option<&Expr> {
        self.values.get(name).and_then(|(_, value)| value.as_ref())
    }

    fn value(&self, name: &str) -> Result<Option<&Expr>> {
        match self.values.get(name) {
            Some((_, Some(value))) => Ok(Some(value)),
            Some((key, None)) => Err(syn::Error::new(key.span(), format!("`{name}` requires a value"))),
            None => Ok(None),
        }
    }

    fn bare(&self, name: &str) -> Result<bool> {
        if let Some((_, Some(expr))) = self.values.get(name) {
            Err(syn::Error::new(expr.span(), format!("`{name}` takes no value")))
        } else {
            Ok(self.has(name))
        }
    }

    fn integer(&self, name: &str) -> Result<Option<usize>> {
        self.value(name)?
            .map(|value| {
                if let Expr::Lit(expr) = value {
                    if let Lit::Int(lit) = &expr.lit {
                        return lit.base10_parse();
                    }
                }
                Err(syn::Error::new(value.span(), "expected a nonnegative integer literal"))
            })
            .transpose()
    }

    fn flag(&self, name: &str) -> Result<bool> {
        match self.optional(name) {
            Some(Expr::Lit(expr)) if matches!(expr.lit, Lit::Bool(_)) => {
                Ok(matches!(&expr.lit, Lit::Bool(LitBool { value: true, .. })))
            }
            Some(value) => Err(syn::Error::new(value.span(), "expected true or false")),
            None => Ok(self.has(name)),
        }
    }
}

fn parse_group(input: ParseStream<'_>) -> Result<(LitStr, LitStr)> {
    let mut name = None;
    let mut mode = None;
    while !input.is_empty() {
        let key: Ident = input.parse()?;
        let slot = match key.to_string().as_str() {
            "name" => &mut name,
            "mode" => &mut mode,
            _ => return Err(syn::Error::new(key.span(), "expected group name or mode")),
        };
        if slot.is_some() {
            return Err(syn::Error::new(key.span(), "duplicate group property"));
        }
        input.parse::<Token![=]>()?;
        *slot = Some(input.parse::<LitStr>()?);
        if !input.is_empty() {
            input.parse::<Token![,]>()?;
        }
    }
    name.zip(mode).ok_or_else(|| input.error("group requires name and mode"))
}

fn reject_attr(attrs: &[Attribute], name: &str, message: &str) -> Result<()> {
    if let Some(attr) = attrs.iter().find(|attr| attr.path().is_ident(name)) {
        return Err(syn::Error::new(attr.span(), message));
    }
    Ok(())
}

fn docs(attrs: &[Attribute]) -> Option<LitStr> {
    let lines = attrs
        .iter()
        .filter_map(|attr| {
            let Meta::NameValue(meta) = &attr.meta else { return None };
            if !meta.path.is_ident("doc") {
                return None;
            }
            let Expr::Lit(expr) = &meta.value else { return None };
            let Lit::Str(text) = &expr.lit else { return None };
            Some(text.value().trim().to_owned())
        })
        .collect::<Vec<_>>()
        .join("\n");
    (!lines.trim().is_empty()).then(|| LitStr::new(lines.trim(), Span::call_site()))
}

fn kebab(ident: &Ident) -> String {
    let source = ident.unraw().to_string();
    let mut chars = source.chars().peekable();
    let mut output = String::new();
    let mut previous = None;
    while let Some(ch) = chars.next() {
        if ch == '_' {
            if !output.is_empty() && !output.ends_with('-') {
                output.push('-');
            }
        } else {
            if ch.is_uppercase()
                && previous.is_some_and(|p: char| {
                    p.is_lowercase()
                        || p.is_numeric()
                        || (p.is_uppercase() && chars.peek().is_some_and(|c| c.is_lowercase()))
                })
            {
                output.push('-');
            }
            output.extend(ch.to_lowercase());
        }
        previous = Some(ch);
    }
    output.trim_end_matches('-').to_owned()
}

fn type_path<'a>(ty: &'a Type, name: &str, modules: &[&str]) -> Option<&'a syn::PathSegment> {
    let Type::Path(path) = ty else { return None };
    if path.qself.is_some() {
        return None;
    }
    let parts = &path.path.segments;
    let last = parts.last()?;
    if last.ident != name {
        return None;
    }
    (parts.len() == 1 && path.path.leading_colon.is_none()
        || parts.len() == 3
            && modules.iter().any(|module| {
                let mut path = module.split("::");
                parts[0].ident == path.next().unwrap_or_default() && parts[1].ident == path.next().unwrap_or_default()
            }))
    .then_some(last)
}

fn wrapper<'a>(ty: &'a Type, name: &str, modules: &[&str]) -> Result<Option<&'a Type>> {
    let Some(segment) = type_path(ty, name, modules) else { return Ok(None) };
    if let syn::PathArguments::AngleBracketed(arguments) = &segment.arguments {
        if arguments.args.len() == 1 {
            if let Some(syn::GenericArgument::Type(ty)) = arguments.args.first() {
                return Ok(Some(ty));
            }
        }
    }
    Err(syn::Error::new(ty.span(), format!("expected `{name}<T>`")))
}

fn optional(ty: &Type) -> Result<Option<&Type>> {
    wrapper(ty, "Option", &["core::option", "std::option"])
}

fn repeated(ty: &Type) -> Result<Option<&Type>> {
    wrapper(ty, "Vec", &["alloc::vec", "std::vec"])
}

fn ensure_owned(ty: &Type) -> Result<()> {
    if matches!(
        ty,
        Type::Reference(_) | Type::Slice(_) | Type::Ptr(_) | Type::Infer(_) | Type::ImplTrait(_) | Type::Never(_)
    ) || optional(ty)?.is_some()
        || repeated(ty)?.is_some()
    {
        return Err(syn::Error::new(ty.span(), "expected an owned scalar type with at most one Option or Vec wrapper"));
    }
    Ok(())
}

const METADATA: &[&str] = &["name", "version", "description", "author"];
const ARGUMENT: &[&str] = &[
    "short",
    "long",
    "positional",
    "help",
    "env",
    "default_value",
    "group",
    "required",
    "value_name",
    "min",
    "max",
    "action",
    "value_parser",
];

struct Expansion {
    krate: Path,
    command: Ident,
    matches: Ident,
    raw: Ident,
}

impl Expansion {
    fn new(krate: Option<Path>) -> Self {
        Self {
            krate: krate.unwrap_or_else(|| syn::parse_quote!(::rust_args_parser)),
            command: Ident::new("__rap_command", Span::mixed_site()),
            matches: Ident::new("__rap_matches", Span::mixed_site()),
            raw: Ident::new("__rap_raw", Span::mixed_site()),
        }
    }

    fn command(&self, attrs: &Attributes, docs: &[Attribute], default_name: &LitStr) -> Result<Tokens> {
        let Self { krate, .. } = self;
        let mut builder = quote!(#krate::Command::new(#default_name));
        if attrs.has("name") {
            builder = if let Some(expr) = attrs.optional("name") {
                check_literal_name(expr)?;
                quote!(#krate::Command::new(#expr))
            } else {
                quote!(#krate::Command::new(#krate::__derive::cargo_name(::core::option_env!("CARGO_PKG_NAME"), #default_name)))
            };
        } else {
            check_name(default_name)?;
        }
        for (&key, variable) in
            METADATA[1..].iter().zip(["CARGO_PKG_VERSION", "CARGO_PKG_DESCRIPTION", "CARGO_PKG_AUTHORS"])
        {
            let method = Ident::new(key, default_name.span());
            if let Some(value) = attrs.optional(key) {
                builder.extend(quote!(.#method(#value)));
            } else if attrs.has(key) {
                builder.extend(quote!(.#method(::core::option_env!(#variable).unwrap_or_default())));
            } else if key == "description" {
                if let Some(doc) = self::docs(docs) {
                    builder.extend(quote!(.description(#doc)));
                }
            }
        }
        for alias in &attrs.aliases {
            check_name(alias)?;
            builder.extend(quote!(.alias(#alias)));
        }
        Ok(builder)
    }

    fn groups(&self, attrs: &Attributes) -> Result<Tokens> {
        let Self { krate, command, .. } = self;
        let mut output = Tokens::new();
        let mut names = HashSet::new();
        for (name, mode) in &attrs.groups {
            check_name(name)?;
            if !names.insert(name.value()) {
                return Err(syn::Error::new(name.span(), "duplicate group name"));
            }
            let mode = match mode.value().as_str() {
                "exclusive" => quote!(Exclusive),
                "required" => quote!(Required),
                "exactly_one" => quote!(ExactlyOne),
                _ => return Err(syn::Error::new(mode.span(), "expected exclusive, required, or exactly_one")),
            };
            output.extend(quote!(let #command = #command.group(#name, #krate::GroupMode::#mode);));
        }
        Ok(output)
    }

    fn validated<'a>(&self, value: Tokens, validators: impl IntoIterator<Item = Option<&'a Expr>>) -> Tokens {
        let Self { krate, matches, .. } = self;
        let decoded = Ident::new("__rap_decoded", Span::mixed_site());
        let mut validators = validators.into_iter().flatten().peekable();
        if validators.peek().is_none() {
            return quote!(::core::result::Result::Ok(#value));
        }
        quote!({
            let #decoded = #value;
            #(#krate::__derive::validate(#matches, &#decoded, #validators)?;)*
            ::core::result::Result::Ok(#decoded)
        })
    }

    fn fields(&self, fields: &syn::FieldsNamed, allow_child: bool) -> Result<(Tokens, Tokens)> {
        let Self { krate, command, matches, .. } = self;
        let mut augment = Tokens::new();
        let mut decode = Tokens::new();
        let mut seen = FieldNames::default();
        let mut has_child = false;
        for field in &fields.named {
            let ident = field.ident.as_ref().ok_or_else(|| syn::Error::new(field.span(), "expected a named field"))?;
            let ty = &field.ty;
            let attrs = Attributes::parse(&field.attrs, "command", &["flatten", "subcommand"])?;
            let flatten = attrs.bare("flatten")?;
            let child = attrs.bare("subcommand")?;
            let (steps, value) = if flatten || child {
                reject_attr(&field.attrs, "arg", "composed fields cannot also declare argument attributes")?;
                if flatten && child {
                    return Err(syn::Error::new(field.span(), "choose flatten or subcommand"));
                }
                if flatten {
                    ensure_owned(ty)?;
                    (quote!(<#ty as #krate::Args>::augment(#command)), quote!(<#ty as #krate::Args>::decode(#matches)?))
                } else {
                    if !allow_child || has_child {
                        return Err(syn::Error::new(
                            field.span(),
                            "only a Parser or subcommand variant may declare one subcommand field",
                        ));
                    }
                    has_child = true;
                    if let Some(inner) = optional(ty)? {
                        ensure_owned(inner)?;
                        (
                            quote!(<#inner as #krate::Subcommand>::augment(#command)),
                            quote!(#krate::__derive::child::<#inner>(#matches)?),
                        )
                    } else {
                        ensure_owned(ty)?;
                        (
                            quote!(<#ty as #krate::Subcommand>::augment(#command).require_subcommand()),
                            quote!(#krate::__derive::required_child::<#ty>(#matches)?),
                        )
                    }
                }
            } else {
                self.argument(field, ident, &mut seen)?
            };
            augment.extend(quote!(let #command = #steps;));
            decode.extend(quote!(#ident: #value,));
        }
        Ok((augment, decode))
    }

    fn argument(&self, field: &Field, ident: &Ident, seen: &mut FieldNames) -> Result<(Tokens, Tokens)> {
        let Self { krate, command, matches, raw } = self;
        let attrs = Attributes::parse(&field.attrs, "arg", ARGUMENT)?;
        let id = LitStr::new(&kebab(ident), ident.span());
        check_name(&id)?;
        if !seen.ids.insert(id.value()) {
            return Err(syn::Error::new(id.span(), "duplicate normalized argument ID"));
        }
        let ty = &field.ty;
        let option = optional(ty)?;
        let vector = repeated(ty)?;
        let element = option.or(vector).unwrap_or(ty);
        ensure_owned(element)?;
        let switches = attrs.has("short") || attrs.has("long");
        let positional = attrs.bare("positional")? || !switches;
        if positional && switches {
            return Err(syn::Error::new(field.span(), "a positional cannot declare switches"));
        }
        let count = match attrs.value("action")? {
            Some(Expr::Lit(expr)) if matches!(&expr.lit, Lit::Str(lit) if lit.value() == "count") => true,
            Some(expr) => return Err(syn::Error::new(expr.span(), "expected action = \"count\"")),
            None => false,
        };
        let bool_type = type_path(ty, "bool", &["std::primitive", "core::primitive"]).is_some();
        let flag = !positional && (bool_type || count);
        if count && (bool_type || positional || option.is_some() || vector.is_some()) {
            return Err(syn::Error::new(field.span(), "count requires a scalar switch implementing TryFrom<usize>"));
        }
        let scalar = !flag && option.is_none() && vector.is_none();
        let required = attrs.flag("required")?;
        if scalar && attrs.has("required") && !required {
            return Err(syn::Error::new(
                field.span(),
                "a scalar value is required; use Option<T> for an optional value",
            ));
        }
        let min = attrs.integer("min")?;
        let max = attrs.integer("max")?;
        if (min.is_some() || max.is_some()) && (!positional || vector.is_none()) {
            return Err(syn::Error::new(field.span(), "min and max apply only to positional Vec<T> fields"));
        }
        if positional && (attrs.has("env") || attrs.has("default_value")) {
            return Err(syn::Error::new(field.span(), "positionals cannot have environment fallbacks or defaults"));
        }
        if flag && (attrs.has("value_parser") || attrs.has("default_value") || attrs.has("value_name")) {
            return Err(syn::Error::new(field.span(), "flags cannot declare value parsers, defaults, or value names"));
        }
        let minimum = usize::from(scalar || required).max(min.unwrap_or_default());
        let mut builder = if positional {
            let max = if vector.is_some() { max } else { Some(1) };
            if max.is_some_and(|n| n == 0 || n < minimum) {
                return Err(syn::Error::new(field.span(), "invalid positional cardinality"));
            }
            if seen.unbounded {
                return Err(syn::Error::new(field.span(), "positional follows an unbounded positional"));
            }
            seen.unbounded = max.is_none();
            let max = match max {
                Some(n) => quote!(::core::option::Option::Some(#n)),
                None => quote!(::core::option::Option::None),
            };
            quote!(#krate::Argument::positional(#id, #minimum, #max))
        } else if flag {
            quote!(#krate::Argument::flag(#id))
        } else if vector.is_some() {
            quote!(#krate::Argument::repeated(#id))
        } else {
            quote!(#krate::Argument::option(#id))
        };
        if !positional && minimum > 0 {
            builder.extend(quote!(.required()));
        }
        if attrs.has("short") {
            let first = id.value().chars().next().ok_or_else(|| syn::Error::new(id.span(), "empty automatic name"))?;
            let generated = LitChar::new(first, id.span());
            let value = attrs.optional("short").map_or_else(|| quote!(#generated), |e| quote!(#e));
            if let Some(Expr::Lit(expr)) = attrs.optional("short") {
                if let Lit::Char(lit) = &expr.lit {
                    seen.short(lit)?;
                }
            } else if attrs.optional("short").is_none() {
                seen.short(&generated)?;
            }
            builder.extend(quote!(.short(#value)));
        }
        if attrs.has("long") {
            let value = if let Some(expr) = attrs.optional("long") {
                if let Some(lit) = string_literal(expr) {
                    seen.long(lit)?;
                }
                quote!(#expr)
            } else {
                seen.long(&id)?;
                quote!(#id)
            };
            builder.extend(quote!(.long(#value)));
        }
        for name in ["help", "env", "default_value", "group", "value_name"] {
            let method = Ident::new(name, ident.span());
            if let Some(value) = attrs.value(name)? {
                builder.extend(quote!(.#method(#value)));
            } else if name == "help" {
                if let Some(doc) = docs(&field.attrs) {
                    builder.extend(quote!(.help(#doc)));
                }
            }
        }
        let value = if count {
            quote!(#krate::__derive::count::<#ty>(#matches, #id)?)
        } else if flag {
            quote!(#matches.count(#id) != 0)
        } else {
            let convert = if let Some(parser) = attrs.value("value_parser")? {
                quote_spanned!(parser.span()=> |#raw: ::std::ffi::OsString| #krate::__derive::custom::<#element, _>(&#raw, #parser))
            } else if type_path(element, "OsString", &["std::ffi"]).is_some()
                || type_path(element, "PathBuf", &["std::path"]).is_some()
            {
                quote!(#krate::__derive::native::<#element>)
            } else {
                quote_spanned!(element.span()=> |#raw: ::std::ffi::OsString| #krate::__derive::text::<#element>(&#raw))
            };
            let method = if vector.is_some() {
                quote!(repeated)
            } else if option.is_some() {
                quote!(optional)
            } else {
                quote!(scalar)
            };
            quote!(#krate::__derive::#method(#matches, #id, #convert)?)
        };
        Ok((quote!(#command.arg(#builder)), value))
    }
}

#[derive(Default)]
struct FieldNames {
    ids: HashSet<String>,
    longs: HashSet<String>,
    shorts: HashSet<char>,
    unbounded: bool,
}

impl FieldNames {
    fn short(&mut self, lit: &LitChar) -> Result<()> {
        if !lit.value().is_ascii_alphabetic() || !self.shorts.insert(lit.value()) {
            return Err(syn::Error::new(lit.span(), "invalid or duplicate short name"));
        }
        Ok(())
    }

    fn long(&mut self, lit: &LitStr) -> Result<()> {
        check_name(lit)?;
        if !self.longs.insert(lit.value()) {
            return Err(syn::Error::new(lit.span(), "duplicate long name"));
        }
        Ok(())
    }
}

fn string_literal(expr: &Expr) -> Option<&LitStr> {
    if let Expr::Lit(expr) = expr {
        if let Lit::Str(literal) = &expr.lit {
            return Some(literal);
        }
    }
    None
}

fn check_literal_name(expr: &Expr) -> Result<()> {
    string_literal(expr).map_or(Ok(()), check_name)
}

fn check_name(literal: &LitStr) -> Result<()> {
    let name = literal.value();
    if !name.starts_with(char::is_alphanumeric) || !name.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_') {
        return Err(syn::Error::new(
            literal.span(),
            "name must start with a letter or digit and contain only letters, digits, hyphens, or underscores",
        ));
    }
    Ok(())
}

fn expand(input: &DeriveInput, flavor: Flavor) -> Result<Tokens> {
    if !input.generics.params.is_empty() || input.generics.where_clause.is_some() {
        return Err(syn::Error::new(input.generics.span(), "generic derived types are unsupported"));
    }
    reject_attr(&input.attrs, "arg", "argument attributes belong on named fields")?;
    let mut allowed = vec!["crate", "validate"];
    if flavor != Flavor::Subcommand {
        allowed.push("group");
    }
    if flavor == Flavor::Parser {
        allowed.extend(METADATA);
    }
    let mut attrs = Attributes::parse(&input.attrs, "command", &allowed)?;
    let cx = Expansion::new(attrs.krate.take());
    if flavor == Flavor::Subcommand {
        return expand_enum(input, &attrs, &cx);
    }
    let Data::Struct(data) = &input.data else {
        return Err(syn::Error::new(input.ident.span(), "Parser and Args require a named-field struct"));
    };
    let Fields::Named(fields) = &data.fields else {
        return Err(syn::Error::new(input.ident.span(), "Parser and Args require a named-field struct"));
    };
    let Expansion { krate, command, matches, .. } = &cx;
    let name = &input.ident;
    let (steps, fields) = cx.fields(fields, flavor == Flavor::Parser)?;
    let groups = cx.groups(&attrs)?;
    let body = cx.validated(quote!(Self { #fields }), [attrs.value("validate")?]);
    let (interface, factory) = if flavor == Flavor::Parser {
        let fallback = LitStr::new(&kebab(name), name.span());
        let builder = cx.command(&attrs, &input.attrs, &fallback)?;
        (
            quote!(Parser),
            quote! {
                fn command() -> #krate::Command {
                    let #command = #builder;
                    #steps #groups #command
                }
            },
        )
    } else {
        (
            quote!(Args),
            quote! {
                fn augment(#command: #krate::Command) -> #krate::Command {
                    #steps #groups #command
                }
            },
        )
    };
    Ok(quote! {
        impl #krate::#interface for #name {
            #factory
            fn decode(#matches: &mut #krate::Matches<'_>) -> ::core::result::Result<Self, #krate::Diagnostic> {
                #body
            }
        }
    })
}

fn expand_enum(input: &DeriveInput, outer: &Attributes, cx: &Expansion) -> Result<Tokens> {
    let Data::Enum(data) = &input.data else {
        return Err(syn::Error::new(input.ident.span(), "Subcommand requires an enum"));
    };
    if data.variants.is_empty() {
        return Err(syn::Error::new(input.ident.span(), "Subcommand requires at least one variant"));
    }
    let Expansion { krate, command, matches, .. } = cx;
    let name = &input.ident;
    let selected = Ident::new("__rap_selected", Span::mixed_site());
    let enum_validator = outer.value("validate")?;
    let mut definitions = Tokens::new();
    let mut variants = Tokens::new();
    let mut names = HashSet::new();
    let mut allowed = vec!["alias", "group", "validate"];
    allowed.extend(METADATA);
    for (index, variant) in data.variants.iter().enumerate() {
        reject_attr(&variant.attrs, "arg", "argument attributes belong on named fields")?;
        let attrs = Attributes::parse(&variant.attrs, "command", &allowed)?;
        let ident = &variant.ident;
        let fallback = LitStr::new(&kebab(ident), ident.span());
        let literal_name =
            if attrs.has("name") { attrs.optional("name").and_then(string_literal) } else { Some(&fallback) };
        for lit in literal_name.into_iter().chain(&attrs.aliases) {
            if !names.insert(lit.value()) {
                return Err(syn::Error::new(lit.span(), "duplicate subcommand name or alias"));
            }
        }
        let builder = cx.command(&attrs, &variant.attrs, &fallback)?;
        let groups = cx.groups(&attrs)?;
        let (steps, value) = match &variant.fields {
            Fields::Unit => (Tokens::new(), quote!(Self::#ident)),
            Fields::Named(fields) => {
                let (steps, fields) = cx.fields(fields, true)?;
                (steps, quote!(Self::#ident { #fields }))
            }
            Fields::Unnamed(fields) if fields.unnamed.len() == 1 => {
                let field = &fields.unnamed[0];
                reject_attr(&field.attrs, "arg", "tuple variant fields use the Args delegate")?;
                reject_attr(&field.attrs, "command", "tuple variant fields use the Args delegate")?;
                let ty = &field.ty;
                ensure_owned(ty)?;
                (
                    quote!(let #command = <#ty as #krate::Args>::augment(#command);),
                    quote!(Self::#ident(<#ty as #krate::Args>::decode(#matches)?)),
                )
            }
            _ => {
                return Err(syn::Error::new(
                    variant.fields.span(),
                    "expected unit, named fields, or a single Args tuple field",
                ))
            }
        };
        definitions.extend(quote! {
            let #command = #command.subcommand({
                let #command = #builder;
                #steps #groups #command
            });
        });
        let value = cx.validated(value, [attrs.value("validate")?, enum_validator]);
        variants.extend(quote!(#index => #value,));
    }
    Ok(quote! {
        impl #krate::Subcommand for #name {
            fn augment(#command: #krate::Command) -> #krate::Command {
                #definitions #command
            }
            fn decode(#selected: usize, #matches: &mut #krate::Matches<'_>) -> ::core::result::Result<Self, #krate::Diagnostic> {
                match #selected {
                    #variants
                    _ => ::core::result::Result::Err(#krate::__derive::invalid_variant(#matches)),
                }
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_declarations_have_targeted_diagnostics() {
        let parser = Flavor::Parser;
        let subcommand = Flavor::Subcommand;
        let cases = [
            (
                parser,
                quote!(
                    #[command(name, name = "x")]
                    struct App {}
                ),
                "duplicate attribute `name`",
            ),
            (
                parser,
                quote!(
                    struct App {
                        #[arg(short, short = 'x')]
                        x: bool,
                    }
                ),
                "duplicate attribute `short`",
            ),
            (
                parser,
                quote!(
                    struct App {
                        #[arg(short)]
                        output: bool,
                        #[arg(short)]
                        other: bool,
                    }
                ),
                "duplicate short name",
            ),
            (
                parser,
                quote!(
                    struct App {
                        #[arg(long = "x")]
                        first: bool,
                        #[arg(long)]
                        x: bool,
                    }
                ),
                "duplicate long name",
            ),
            (
                parser,
                quote!(
                    struct App {
                        #[arg(short = '1')]
                        a: bool,
                    }
                ),
                "invalid or duplicate short name",
            ),
            (
                parser,
                quote!(
                    struct App {
                        #[arg(long = "")]
                        a: bool,
                    }
                ),
                "name must start",
            ),
            (
                parser,
                quote!(
                    struct App {
                        #[arg(long, positional)]
                        path: String,
                    }
                ),
                "positional cannot declare switches",
            ),
            (
                parser,
                quote!(
                    struct App {
                        #[arg(help)]
                        path: String,
                    }
                ),
                "`help` requires a value",
            ),
            (
                parser,
                quote!(
                    struct App {
                        #[arg(long, env = "X", default_value = "false")]
                        a: bool,
                    }
                ),
                "flags cannot declare",
            ),
            (
                parser,
                quote!(
                    struct App {
                        #[arg(skip)]
                        value: u16,
                    }
                ),
                "unsupported arg attribute `skip`",
            ),
            (
                parser,
                quote!(
                    struct App {
                        #[command(flatten, subcommand)]
                        value: X,
                    }
                ),
                "choose flatten or subcommand",
            ),
            (
                parser,
                quote!(
                    struct App {
                        #[command(subcommand)]
                        a: A,
                        #[command(subcommand)]
                        b: B,
                    }
                ),
                "one subcommand field",
            ),
            (
                parser,
                quote!(
                    struct App {
                        #[arg(min = 3, max = 2)]
                        values: Vec<String>,
                    }
                ),
                "invalid positional cardinality",
            ),
            (
                parser,
                quote!(
                    struct App {
                        values: Vec<String>,
                        path: String,
                    }
                ),
                "follows an unbounded positional",
            ),
            (
                parser,
                quote!(
                    struct App {
                        values: Option<Vec<String>>,
                    }
                ),
                "at most one Option or Vec wrapper",
            ),
            (
                parser,
                quote!(
                    struct App<'a> {
                        name: &'a str,
                    }
                ),
                "generic derived types are unsupported",
            ),
            (
                parser,
                quote!(
                    struct App(String);
                ),
                "require a named-field struct",
            ),
            (
                parser,
                quote!(
                    #[command(group(mode = "required"))]
                    struct App {}
                ),
                "group requires name and mode",
            ),
            (
                parser,
                quote!(
                    #[command(group(name = "g", mode = "invalid"))]
                    struct App {}
                ),
                "expected exclusive",
            ),
            (
                subcommand,
                quote!(
                    enum App {}
                ),
                "at least one variant",
            ),
            (
                subcommand,
                quote!(
                    enum App {
                        #[command(alias = "build")]
                        Clean,
                        Build,
                    }
                ),
                "duplicate subcommand name or alias",
            ),
            (
                subcommand,
                quote!(
                    enum App {
                        Run(String, String),
                    }
                ),
                "single Args tuple field",
            ),
        ];
        for (flavor, tokens, expected) in cases {
            let input = syn::parse2(tokens).unwrap();
            let error = expand(&input, flavor).unwrap_err();
            assert!(error.to_string().contains(expected), "expected {expected:?}, got {error}");
        }
    }
}
