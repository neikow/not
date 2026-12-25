//! The field that adds a task, on a list's page and for subtasks. With a GitHub repository it opens an issue
//! too (ADR 0048): in a public one the first press only says so and the second publishes.

use not_core::date::Date;
use not_core::{IssueAsk, NoIssue, RepoAsk, Store};
use serde::Deserialize;

use super::{esc, icon, urlencode};

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct AddForm {
    pub text: String,
    pub back: String,
    /// The list's repository, and whether it's still ticked.
    listed: String,
    in_repo: Option<String>,
    /// What the page said it would publish (see [`published`]).
    confirm: String,
}

/// In the address after a press that didn't, or didn't only, add the task.
#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Asked {
    /// Typed, and still to be confirmed.
    ask: String,
    /// Not in the list's repository.
    off: Option<String>,
    /// Added, but without an issue.
    no_issue: Option<String>,
}

/// The repository and title to publish: changing either asks again.
fn published(ask: &RepoAsk) -> String {
    format!("{} {}", ask.repo, ask.title)
}

/// Adds what was typed. Returns what the page to go back to needs in its address.
pub fn quick_add(
    store: &Store,
    target: &str,
    form: &AddForm,
    today: Date,
) -> not_core::Result<Option<String>> {
    if form.text.trim().is_empty() {
        return Ok(None);
    }
    let off = !form.listed.is_empty() && form.in_repo.is_none();
    let dismissed: Vec<String> = off.then(|| format!("@{}", form.listed)).into_iter().collect();
    let ask = store.quick_add_repo(target, &form.text, today, &dismissed)?;
    if let Some(ask) = &ask
        && ask.issue == IssueAsk::Public
        && form.confirm != published(ask)
    {
        let off = if off { "&off=1" } else { "" };
        return Ok(Some(format!("ask={}{off}", urlencode(form.text.trim()))));
    }
    store.quick_add_confirmed(target, &form.text, today, None, &dismissed, ask.as_ref())?;
    Ok(match ask.filter(|a| a.typed).map(|a| a.issue) {
        Some(IssueAsk::No(NoIssue::Repeats)) => Some("no_issue=repeats".to_owned()),
        Some(IssueAsk::No(NoIssue::NoApp)) => Some("no_issue=app".to_owned()),
        _ => None,
    })
}

/// `back`, with `query` added.
pub fn with_query(back: &str, query: Option<String>) -> String {
    let join = if back.contains('?') { '&' } else { '?' };
    query.map_or_else(|| back.to_owned(), |q| format!("{back}{join}{q}"))
}

impl Asked {
    /// Says that the task was added without an issue.
    pub fn notice(&self) -> String {
        let why = match self.no_issue.as_deref() {
            Some("repeats") => NoIssue::Repeats,
            Some("app") => NoIssue::NoApp,
            _ => return String::new(),
        };
        format!(
            r#"<div class="toast" role="status"><span>{}</span></div>"#,
            esc(why.label())
        )
    }
}

/// The field for new tasks in `target`. `hidden` is more of the form.
pub fn form(
    store: &Store,
    target: &str,
    action: &str,
    hidden: &str,
    (label, placeholder): (&str, &str),
    asked: &Asked,
    today: Date,
) -> String {
    let ask = |input: &str, dismissed: &[String]| {
        let ask = store.quick_add_repo(target, input, today, dismissed);
        ask.ok().flatten()
    };
    let listed = ask("x", &[]).map(|a| a.repo);
    let chip = listed.as_ref().map_or_else(String::new, |repo| {
        format!(
            r#"<input type="hidden" name="listed" value="{0}"><label class="chip" title="{0}"><input type="checkbox" name="in_repo" aria-label="In {0}"{1}><span>@{0}</span></label>"#,
            esc(repo),
            if asked.off.is_none() { " checked" } else { "" }
        )
    });
    let dismissed: Vec<String> = listed
        .filter(|_| asked.off.is_some())
        .map(|r| format!("@{r}"))
        .into_iter()
        .collect();
    let public = ask(&asked.ask, &dismissed).filter(|a| !asked.ask.is_empty() && a.issue == IssueAsk::Public);
    let (confirm, button) = match &public {
        Some(ask) => (
            format!(
                r#"<input type="hidden" name="confirm" value="{}"><p class="public" role="status">{}</p>"#,
                esc(&published(ask)),
                IssueAsk::Public.note()
            ),
            r#"<button class="publish">Publish</button>"#.to_owned(),
        ),
        None => (
            String::new(),
            format!(r#"<button aria-label="Add">{}</button>"#, icon("plus")),
        ),
    };
    let repos: Vec<String> = store.repos().into_iter().map(|r| r.name).collect();
    // Filled in by the script, after what's typed.
    let (list, known) = if repos.is_empty() {
        ("", String::new())
    } else {
        let known = format!(
            r#"<datalist id="repos" data-repos="{}"></datalist>"#,
            esc(&repos.join(" "))
        );
        (r#" list="repos""#, known)
    };
    format!(
        r#"<form method="post" action="{action}" class="add" data-quick>{hidden}<input name="text" value="{}" placeholder="{placeholder}" aria-label="{label}" aria-keyshortcuts="n" autocomplete="off"{list} required>{chip}{confirm}{button}{known}</form>"#,
        esc(&asked.ask),
    )
}
