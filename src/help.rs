use crate::spec::{Argument, Kind};
use crate::{Command, Information};
use std::fmt::Write;

#[derive(Clone, Copy, Debug)]
enum Style {
    Usage,
    Heading,
    Executable,
    Switch,
    Positional,
    Value,
    Command,
}

#[cfg(feature = "color")]
impl Style {
    fn ansi(self) -> &'static str {
        match self {
            Self::Usage => "\x1b[1;4;37m",
            Self::Heading => "\x1b[4;37m",
            Self::Executable => "\x1b[1;97m",
            Self::Switch => "\x1b[94m",
            Self::Positional => "\x1b[93m",
            Self::Value => "\x1b[96m",
            Self::Command => "\x1b[95m",
        }
    }
}

#[derive(Debug, Default)]
pub struct Text {
    pub plain: String,
    #[cfg(feature = "color")]
    spans: Vec<(std::ops::Range<usize>, Style)>,
}

impl Text {
    fn paint(&mut self, text: &str, style: Style) {
        #[cfg(feature = "color")]
        self.spans.push((self.plain.len()..self.plain.len() + text.len(), style));
        #[cfg(not(feature = "color"))]
        let _ = style;
        self.plain.push_str(text);
    }

    fn append(&mut self, label: Self) {
        #[cfg(feature = "color")]
        self.spans.extend(label.spans.into_iter().map(|(range, style)| {
            let offset = self.plain.len();
            (range.start + offset..range.end + offset, style)
        }));
        self.plain.push_str(&label.plain);
    }

    #[cfg(feature = "color")]
    pub fn colored(&self) -> String {
        let mut out = String::with_capacity(self.plain.len());
        let mut end = 0;
        for (range, style) in &self.spans {
            out.push_str(&self.plain[end..range.start]);
            out.push_str(style.ansi());
            out.push_str(&self.plain[range.clone()]);
            out.push_str("\x1b[0m");
            end = range.end;
        }
        out.push_str(&self.plain[end..]);
        out
    }
}

pub fn render(command: &Command, path: &str) -> Information {
    let mut out = Text::default();
    if !command.description.is_empty() {
        let _ = writeln!(out.plain, "{}\n", command.description);
    }
    out.paint("Usage:", Style::Usage);
    // Validated command names contain no spaces. The path uses canonical names.
    for (index, name) in path.split(' ').enumerate() {
        out.plain.push(' ');
        out.paint(name, if index == 0 { Style::Executable } else { Style::Command });
    }

    let switches = command.arguments.iter().filter(|arg| !matches!(arg.kind, Kind::Positional { .. }));
    let cli_required = |arg: &Argument| arg.min > 0 && arg.env.is_none() && arg.default.is_none();
    if command.builtins().next().is_some() || switches.clone().any(|arg| !cli_required(arg)) {
        out.plain.push(' ');
        out.paint("[options]", Style::Switch);
    }
    for arg in switches.clone().filter(|arg| cli_required(arg)) {
        out.plain.push(' ');
        out.append(option_label(arg, false));
    }
    for arg in &command.arguments {
        if let Kind::Positional { max } = arg.kind {
            let name = arg.value_name.as_deref().unwrap_or(&arg.id);
            let many = if max == Some(1) { "" } else { "..." };
            let (left, right) = if arg.min == 0 { ('[', ']') } else { ('<', '>') };
            out.plain.push(' ');
            out.paint(&format!("{left}{name}{many}{right}"), Style::Positional);
        }
    }
    if !command.children.is_empty() {
        let label = if command.require_child { "<command>" } else { "[command]" };
        out.plain.push(' ');
        out.paint(label, Style::Command);
    }
    out.plain.push('\n');

    section(
        &mut out,
        "Options:",
        switches.map(|arg| (option_label(arg, true), details(arg))).chain(command.builtins().map(|b| {
            let mut label = Text::default();
            switch_names(&mut label, Some(b.short), Some(b.long));
            (label, format!("Show {}", b.long))
        })),
    );
    section(
        &mut out,
        "Arguments:",
        command
            .arguments
            .iter()
            .filter(|arg| matches!(arg.kind, Kind::Positional { .. }))
            .map(|arg| (label(arg.value_name.as_deref().unwrap_or(&arg.id), Style::Positional), details(arg))),
    );
    section(
        &mut out,
        "Commands:",
        command.children.iter().map(|child| {
            let mut label = label(&child.name, Style::Command);
            for alias in &child.aliases {
                label.plain.push_str(", ");
                label.paint(alias, Style::Command);
            }
            (label, child.description.lines().next().unwrap_or_default().into())
        }),
    );
    section(
        &mut out,
        "Groups:",
        command.groups.iter().map(|(name, mode)| {
            let members = command
                .arguments
                .iter()
                .filter(|arg| arg.group.as_ref() == Some(name))
                .map(Argument::spelling)
                .collect::<Vec<_>>()
                .join(", ");
            let mode = match mode {
                crate::GroupMode::Exclusive => "At most one",
                crate::GroupMode::Required => "At least one",
                crate::GroupMode::ExactlyOne => "Exactly one",
            };
            (label(name, Style::Heading), format!("{mode} of {members}"))
        }),
    );
    Information::help(out)
}

fn label(text: &str, style: Style) -> Text {
    let mut label = Text::default();
    label.paint(text, style);
    label
}

fn section(out: &mut Text, title: &str, rows: impl Iterator<Item = (Text, String)>) {
    let rows: Vec<_> = rows.map(|(label, text)| (label.plain.chars().count(), label, text)).collect();
    if let Some(width) = rows.iter().map(|(len, _, _)| *len).max() {
        out.plain.push('\n');
        out.paint(title, Style::Heading);
        out.plain.push('\n');
        for (len, label, text) in rows {
            out.plain.push_str("  ");
            out.append(label);
            if !text.is_empty() {
                let _ = write!(out.plain, "{:pad$}{text}", "", pad = width - len + 2);
            }
            out.plain.push('\n');
        }
    }
}

fn switch_names(label: &mut Text, short: Option<char>, long: Option<&str>) {
    if let Some(short) = short {
        label.paint(&format!("-{short}"), Style::Switch);
        if long.is_some() {
            label.plain.push_str(", ");
        }
    }
    if let Some(long) = long {
        label.paint(&format!("--{long}"), Style::Switch);
    }
}

fn option_label(arg: &Argument, show_both: bool) -> Text {
    let mut label = Text::default();
    let short = if show_both || arg.long.is_none() { arg.short } else { None };
    switch_names(&mut label, short, arg.long.as_deref());
    if let Kind::Option { repeat } = arg.kind {
        let name = arg.value_name.as_deref().unwrap_or("VALUE");
        label.plain.push(' ');
        label.paint(&format!("<{name}>"), Style::Value);
        if repeat {
            label.plain.push_str("...");
        }
    }
    label
}

fn details(arg: &Argument) -> String {
    let mut text = arg.help.clone();
    if arg.min > 0 {
        let _ = write!(text, " [required]");
    }
    if let Kind::Positional { max } = arg.kind {
        if arg.min > 1 || max.is_some_and(|max| max > 1) {
            let upper = max.map_or_else(|| "unbounded".into(), |max| max.to_string());
            let _ = write!(text, " [count: {}..={upper}]", arg.min);
        }
    }
    if let Some(env) = &arg.env {
        let _ = write!(text, " [env: {env}]");
    }
    if let Some(default) = &arg.default {
        let _ = write!(text, " [default: {default:?}]");
    }
    text.trim_start().into()
}
