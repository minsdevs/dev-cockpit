//! Today's study plan, for the desktop widget.

use serde::{Deserialize, Serialize};

use crate::checks::{self, Link, List};

const LIST: &str = "study";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StudyPlan {
    /// When the plan was last copied from its source, in seconds since 1970.
    #[serde(default)]
    pub synced_at: Option<f64>,
    pub days: Vec<StudyDay>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StudyDay {
    /// `2026-12-28`
    pub date: String,
    /// `14:00`
    #[serde(default)]
    pub start: Option<String>,
    #[serde(default)]
    pub end: Option<String>,
    pub title: String,
    pub steps: Vec<StudyStep>,
    #[serde(default)]
    pub links: Vec<Link>,
    #[serde(default)]
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StudyStep {
    /// Unique over all days, and the same each time the plan is written.
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub links: Vec<Link>,
    /// Filled in from the ticks; ignored in the file.
    #[serde(default)]
    pub done: bool,
}

pub fn read() -> Result<Option<StudyPlan>, String> {
    let list = List::new(LIST);
    let Some(mut plan) = list.items::<StudyPlan>()? else {
        return Ok(None);
    };
    let checks = list.checks()?;
    for step in plan.days.iter_mut().flat_map(|d| &mut d.steps) {
        step.done = checks.contains_key(&step.id);
    }
    Ok(Some(plan))
}

pub fn set_done(id: &str, done: bool) -> Result<(), String> {
    List::new(LIST).set_done(id, done)
}

pub fn open(url: &str) -> Result<(), String> {
    let plan = read()?.ok_or("There is no study plan")?;
    let links = plan
        .days
        .iter()
        .flat_map(|d| d.links.iter().chain(d.steps.iter().flat_map(|s| &s.links)));
    checks::open(url, links)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plan_needs_only_dates_titles_and_steps() {
        let plan: StudyPlan = serde_json::from_str(
            r#"{"days": [{"date": "2026-12-28", "title": "Networks",
                "steps": [{"id": "2026-12-28/book", "label": "Book"}]}]}"#,
        )
        .unwrap();
        let day = &plan.days[0];
        assert_eq!((plan.synced_at, &day.start, &day.end), (None, &None, &None));
        assert!(day.links.is_empty() && day.notes.is_empty());
        assert_eq!((day.steps[0].text.as_str(), day.steps[0].done), ("", false));
        // The page reads the same names the file uses.
        let page = serde_json::to_value(&plan).unwrap();
        assert!(page.get("syncedAt").is_some());
    }

    #[test]
    fn a_step_without_an_id_is_an_error_not_a_guess() {
        let step = r#"{"label": "Book", "text": "p.1~10"}"#;
        let error = serde_json::from_str::<StudyStep>(step).unwrap_err();
        assert!(error.to_string().contains("id"), "{error}");
    }
}
