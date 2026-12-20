//! Select untrusted evidence from shell transcripts with a dollar prompt.
//! Never infer that a command actually ran from a printed line.

pub fn summary(lines: &[String]) -> Option<String> {
    let (command, action, number, text) = evidence(lines)?;
    Some(format!("{command}: $ cargo {action}\n{number}: {text}"))
}

pub(crate) fn spoken(lines: &[String]) -> Option<String> {
    let (_, _, number, text) = evidence(lines)?;
    let diagnostic = text.strip_prefix("error: ")?.replace('`', "");
    Some(format!("Terminal line {number} says {diagnostic}."))
}

fn evidence(lines: &[String]) -> Option<(usize, &str, usize, String)> {
    let mut failure = None;
    let mut invocation = None;
    for (index, line) in lines.iter().enumerate() {
        if let Some(command) = line.trim_start().strip_prefix('$') {
            if command.trim().is_empty() {
                invocation = None;
                continue;
            }
            let mut words = command.split_whitespace();
            invocation = match (words.next(), words.next()) {
                (
                    Some("cargo"),
                    Some(action @ ("build" | "test" | "check" | "clippy" | "run" | "bench")),
                ) if command
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || " -_./:=".contains(c)) =>
                {
                    Some((index + 1, action))
                }
                _ => None,
            };
            failure = None;
        } else if let Some((command_line, action)) = invocation {
            if line.trim() == "^C" || line.trim_start().starts_with("Finished ") {
                failure = None;
                invocation = None;
            } else if let Some(summary) = diagnostic(line) {
                if failure.is_some() {
                    failure = None;
                    invocation = None;
                } else {
                    failure = Some((command_line, action, index + 1, summary));
                }
            }
        }
    }
    failure
}

fn diagnostic(line: &str) -> Option<String> {
    let rest = line
        .strip_prefix("error: could not compile `")
        .or_else(|| line.strip_prefix("error: failed to run custom build command for `"))?;
    let (package, _) = rest.split_once('`')?;
    let name = package.split_whitespace().next()?;
    if name.len() > 64
        || !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
    {
        return None;
    }
    let prefix = line.strip_suffix(rest)?;
    Some(format!("{prefix}{name}`"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multiple_failures_are_ambiguous_until_the_next_command() {
        let mut lines = [
            "$ cargo check",
            "error: could not compile `a`",
            "error: could not compile `b`",
        ]
        .map(String::from)
        .to_vec();
        assert_eq!(summary(&lines), None);
        lines.extend(
            ["$ cargo build", "error: could not compile `c` (lib)", "$ "].map(String::from),
        );
        assert_eq!(
            summary(&lines).as_deref(),
            Some("4: $ cargo build\n5: error: could not compile `c`")
        );
    }

    #[test]
    fn a_printed_log_is_not_a_build() {
        let lines = ["$ cat log", "error: could not compile `a`"].map(String::from);
        assert_eq!(summary(&lines), None);
    }
}
