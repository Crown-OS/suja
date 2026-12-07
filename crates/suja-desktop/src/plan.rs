//! Planning before the loop: one model call writes a short numbered plan. The plan guides the
//! agent and shows the user what it is going to do.

const PLAN_INSTRUCTIONS: &str = "You plan a task on a Linux desktop for an agent. The agent has \
these tools: list_windows, open_app, focus_window, read_window, look, click, type_text, \
press_keys, scroll, open_url, type_secret, ask_user and done. Write a numbered plan of 2 to 6 \
short steps. Each step says which tool to use and on what. Write only the numbered steps.";
const MOST_STEPS: usize = 6;

pub fn plan_instructions() -> &'static str {
    PLAN_INSTRUCTIONS
}

/// The numbered steps of the model's text; empty when it wrote no plan.
pub fn parse_plan(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|line| {
            let line = line.trim().trim_start_matches(['*', '-', ' ']);
            let digits = line.chars().take_while(char::is_ascii_digit).count();
            let rest = line.get(digits..)?;
            let step = rest.strip_prefix(['.', ')'])?.trim();
            (digits > 0 && !step.is_empty()).then(|| step.to_owned())
        })
        .take(MOST_STEPS)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::parse_plan;

    #[test]
    fn only_numbered_steps_count() {
        let plan =
            parse_plan("Plan:\n1. open_app Settings\n2) click Wallpaper\n- 3. done\nThat is all.");
        assert_eq!(plan, ["open_app Settings", "click Wallpaper", "done"]);
        assert!(parse_plan("I will open Settings.").is_empty());
    }
}
