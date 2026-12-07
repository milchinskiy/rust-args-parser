use crate::spec::{Builtin, Kind};
use crate::{Command, Diagnostic, ErrorKind, Information, Matches, Outcome, Source};
use std::ffi::{OsStr, OsString};
use std::iter::Peekable;

pub fn parse(command: &Command, args: impl Iterator<Item = OsString>) -> Result<Outcome<Matches<'_>>, Diagnostic> {
    match scan(Matches::new(command, command.name.clone()), &mut args.peekable())? {
        Outcome::Parsed(mut matches) => {
            matches.finish()?;
            Ok(Outcome::Parsed(matches))
        }
        Outcome::Information(info) => Ok(Outcome::Information(info)),
    }
}

fn scan<'a>(
    mut matches: Matches<'a>,
    args: &mut Peekable<impl Iterator<Item = OsString>>,
) -> Result<Outcome<Matches<'a>>, Diagnostic> {
    let mut positional_only = false;
    let mut positionals = matches
        .spec
        .arguments
        .iter()
        .enumerate()
        .filter_map(|(index, arg)| if let Kind::Positional { max } = arg.kind { Some((index, max)) } else { None })
        .peekable();

    while let Some(token) = args.next() {
        if !positional_only {
            if token == "--" {
                positional_only = true;
                continue;
            }
            if option_like(&token) {
                if let Some(info) = scan_switch(&mut matches, &token, args)? {
                    return Ok(Outcome::Information(info));
                }
                continue;
            }
            let mut children = matches.spec.children.iter().enumerate();
            if let Some((index, child)) = children.find(|(_, child)| {
                token == child.name.as_str() || child.aliases.iter().any(|alias| token == alias.as_str())
            }) {
                let path = format!("{} {}", matches.path, child.name);
                match scan(Matches::new(child, path), args)? {
                    Outcome::Parsed(child) => {
                        matches.child = Some((index, Box::new(child)));
                        break;
                    }
                    Outcome::Information(info) => return Ok(Outcome::Information(info)),
                }
            }
            if positionals.peek().is_none()
                && !matches.spec.children.is_empty()
                && !token.as_encoded_bytes().starts_with(b"-")
            {
                return Err(unknown(&matches, ErrorKind::UnknownCommand, token, ""));
            }
        }
        let Some(&(index, max)) = positionals.peek() else {
            return Err(matches.error(ErrorKind::UnexpectedPositional, "unexpected positional argument").about(token));
        };
        let entry = &mut matches.entries[index];
        entry.values.push(token);
        entry.source = Some(Source::CommandLine);
        if max == Some(entry.values.len()) {
            positionals.next();
        }
    }
    Ok(Outcome::Parsed(matches))
}

fn scan_switch(
    matches: &mut Matches<'_>,
    token: &OsStr,
    args: &mut Peekable<impl Iterator<Item = OsString>>,
) -> Result<Option<Information>, Diagnostic> {
    let bytes = token.as_encoded_bytes();
    if let Some(body) = bytes.strip_prefix(b"--") {
        let end = body.iter().position(|&b| b == b'=').unwrap_or(body.len());
        let Ok(long) = std::str::from_utf8(&body[..end]) else {
            return Err(matches.error(ErrorKind::UnknownArgument, "invalid switch name").about(token));
        };
        let attached = (end < body.len()).then_some(end + 3);
        if let Some(builtin) = matches.spec.builtins().find(|b| b.long == long) {
            return information(matches, &builtin, attached.is_some(), &format!("--{long}")).map(Some);
        }
        let Some(index) = matches.spec.arguments.iter().position(|arg| arg.long.as_deref() == Some(long)) else {
            return Err(unknown(matches, ErrorKind::UnknownArgument, long.into(), "--"));
        };
        store_switch(matches, index, token, attached, args, || format!("--{long}"))?;
        return Ok(None);
    }

    for (index, &byte) in bytes.iter().enumerate().skip(1) {
        if !byte.is_ascii_alphabetic() {
            return Err(matches.error(ErrorKind::UnknownArgument, "invalid short switch").about(token));
        }
        let short = char::from(byte);
        let next = bytes.get(index + 1).copied();
        if let Some(builtin) = matches.spec.builtins().find(|b| b.short == short) {
            return information(matches, &builtin, next == Some(b'='), &format!("-{short}")).map(Some);
        }
        let Some(arg) = matches.spec.arguments.iter().position(|arg| arg.short == Some(short)) else {
            return Err(unknown(matches, ErrorKind::UnknownArgument, short.to_string().into(), "-"));
        };
        let takes_value = !matches!(matches.spec.arguments[arg].kind, Kind::Flag);
        let attached = next.filter(|&b| takes_value || b == b'=').map(|b| index + if b == b'=' { 2 } else { 1 });
        store_switch(matches, arg, token, attached, args, || format!("-{short}"))?;
        if takes_value {
            break;
        }
    }
    Ok(None)
}

fn store_switch(
    matches: &mut Matches<'_>,
    index: usize,
    token: &OsStr,
    attached: Option<usize>,
    args: &mut Peekable<impl Iterator<Item = OsString>>,
    spelling: impl FnOnce() -> String,
) -> Result<(), Diagnostic> {
    let kind = matches.spec.arguments[index].kind;
    if matches!(kind, Kind::Flag) {
        if attached.is_some() {
            return Err(matches.error(ErrorKind::InvalidValue, "flag takes no value").about(spelling()));
        }
        matches.entries[index].flags += 1;
    } else {
        let value = if let Some(offset) = attached {
            native_tail(token, offset).ok_or_else(|| {
                matches
                    .error(ErrorKind::InvalidValue, "cannot split a native attached value on this target")
                    .about(token)
            })?
        } else {
            args.next_if(|next| !option_like(next))
                .ok_or_else(|| matches.error(ErrorKind::MissingValue, "switch requires a value").about(spelling()))?
        };
        let entry = &mut matches.entries[index];
        if matches!(kind, Kind::Option { repeat: false }) {
            entry.values.clear();
        }
        entry.values.push(value);
    }
    matches.entries[index].source = Some(Source::CommandLine);
    Ok(())
}

fn option_like(token: &OsStr) -> bool {
    let bytes = token.as_encoded_bytes();
    bytes.len() > 1 && bytes.starts_with(b"-") && !negative_number(bytes)
}

fn negative_number(bytes: &[u8]) -> bool {
    let Some(body) = bytes.strip_prefix(b"-") else { return false };
    let exponent = body.iter().position(|&b| b == b'e' || b == b'E').unwrap_or(body.len());
    let (mantissa, suffix) = body.split_at(exponent);
    let digits = |bytes: &[u8]| !bytes.is_empty() && bytes.iter().all(u8::is_ascii_digit);
    let valid = mantissa.iter().position(|&b| b == b'.').map_or_else(
        || digits(mantissa),
        |dot| {
            let (left, right) = (&mantissa[..dot], &mantissa[dot + 1..]);
            (left.is_empty() || digits(left))
                && (right.is_empty() || digits(right))
                && !(left.is_empty() && right.is_empty())
        },
    );
    valid
        && (suffix.is_empty() || {
            let exponent = &suffix[1..];
            digits(exponent.strip_prefix(b"+").or_else(|| exponent.strip_prefix(b"-")).unwrap_or(exponent))
        })
}

fn native_tail(token: &OsStr, offset: usize) -> Option<OsString> {
    if let Some(text) = token.to_str() {
        return text.get(offset..).map(OsString::from);
    }
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        token.as_bytes().get(offset..).map(|tail| OsStr::from_bytes(tail).to_os_string())
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::{OsStrExt, OsStringExt};
        let prefix = std::str::from_utf8(token.as_encoded_bytes().get(..offset)?).ok()?;
        let tail: Vec<_> = token.encode_wide().skip(prefix.encode_utf16().count()).collect();
        Some(OsString::from_wide(&tail))
    }
    #[cfg(not(any(unix, windows)))]
    None
}

fn information(
    matches: &Matches<'_>,
    builtin: &Builtin<'_>,
    attached: bool,
    spelling: &str,
) -> Result<Information, Diagnostic> {
    if attached {
        return Err(matches.error(ErrorKind::InvalidValue, "informational switch takes no value").about(spelling));
    }
    #[cfg(feature = "help")]
    if builtin.kind == crate::InformationKind::Help {
        return Ok(crate::help::render(matches.spec, &matches.path));
    }
    Ok(Information::new(builtin.kind, builtin.text.into()))
}

fn unknown(matches: &Matches<'_>, kind: ErrorKind, token: OsString, prefix: &str) -> Diagnostic {
    let message = if kind == ErrorKind::UnknownCommand { "unknown command" } else { "unknown switch" };
    #[cfg(feature = "suggest")]
    let suggestions = crate::suggest::for_token(matches.spec, &token, prefix);
    let mut spelling = OsString::from(prefix);
    spelling.push(token);
    let error = matches.error(kind, message).about(spelling);
    #[cfg(feature = "suggest")]
    let error = error.suggest(suggestions);
    error
}
