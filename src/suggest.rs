use crate::Command;
use std::ffi::OsStr;

pub fn for_token(command: &Command, token: &OsStr, prefix: &str) -> Vec<String> {
    let Some(needle) = token.to_str() else { return Vec::new() };
    let needle: Vec<_> = needle.chars().collect();
    let limit = match needle.len() {
        0 | 1 => return Vec::new(),
        2..=4 => 1,
        _ => 2,
    };
    let mut scored = Vec::new();
    let mut consider = |name: &str| {
        if needle.len().abs_diff(name.chars().count()) <= limit {
            let distance = edit_distance(&needle, &name.chars().collect::<Vec<_>>());
            if distance <= limit {
                scored.push((distance, format!("{prefix}{name}")));
            }
        }
    };
    if prefix == "--" {
        for name in command.arguments.iter().filter_map(|arg| arg.long.as_deref()) {
            consider(name);
        }
        for builtin in command.builtins() {
            consider(builtin.long);
        }
    } else if prefix.is_empty() {
        for child in &command.children {
            consider(&child.name);
            for alias in &child.aliases {
                consider(alias);
            }
        }
    }
    scored.sort_unstable();
    scored.into_iter().take(3).map(|(_, name)| name).collect()
}

// Three rows are sufficient for insertions, deletions, substitutions, and adjacent swaps.
fn edit_distance(needle: &[char], candidate: &[char]) -> usize {
    let mut older = vec![0; candidate.len() + 1];
    let mut previous: Vec<_> = (0..=candidate.len()).collect();
    let mut current = vec![0; candidate.len() + 1];
    for (i, &a) in needle.iter().enumerate() {
        current[0] = i + 1;
        for (j, &b) in candidate.iter().enumerate() {
            let distance = (current[j] + 1).min(previous[j + 1] + 1).min(previous[j] + usize::from(a != b));
            current[j + 1] = if i > 0 && j > 0 && a == candidate[j - 1] && b == needle[i - 1] {
                distance.min(older[j - 1] + 1)
            } else {
                distance
            };
        }
        std::mem::swap(&mut older, &mut previous);
        std::mem::swap(&mut previous, &mut current);
    }
    previous[candidate.len()]
}
