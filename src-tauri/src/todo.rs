//! What only the user can do, for the desktop widget.

use serde::{Deserialize, Serialize};

use crate::checks::{self, Link, List};

const LIST: &str = "todo";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TodoItem {
    /// The same each time the list is written.
    pub id: String,
    pub title: String,
    /// `2027-01-15` or `2027-01-15T18:00`, local time.
    #[serde(default)]
    pub due: Option<String>,
    /// One short line: what exactly, or where.
    #[serde(default)]
    pub detail: String,
    #[serde(default)]
    pub links: Vec<Link>,
    /// Filled in from the ticks; ignored in the file.
    #[serde(default)]
    pub done: bool,
}

pub fn read() -> Result<Option<Vec<TodoItem>>, String> {
    let list = List::new(LIST);
    let Some(mut items) = list.items::<Vec<TodoItem>>()? else {
        return Ok(None);
    };
    let checks = list.checks()?;
    for item in &mut items {
        item.done = checks.contains_key(&item.id);
    }
    Ok(Some(items))
}

pub fn set_done(id: &str, done: bool) -> Result<(), String> {
    List::new(LIST).set_done(id, done)
}

pub fn open(url: &str) -> Result<(), String> {
    let items = read()?.ok_or("There is no to-do list")?;
    checks::open(url, items.iter().flat_map(|i| &i.links))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_item_needs_only_an_id_and_a_title() {
        let items: Vec<TodoItem> = serde_json::from_str(
            r#"[
                {"id": "a", "title": "Return the book"},
                {"id": "b", "title": "Hand in the form", "due": "2027-01-15T18:00",
                 "detail": "Room 201", "links": [{"label": "Form", "url": "https://example.com/form"}]}
            ]"#,
        )
        .unwrap();
        assert_eq!(items[0].due, None);
        assert!(items[0].detail.is_empty() && items[0].links.is_empty() && !items[0].done);
        assert_eq!(items[1].due.as_deref(), Some("2027-01-15T18:00"));
        assert_eq!(items[1].links[0].label, "Form");
        assert!(serde_json::from_str::<TodoItem>(r#"{"id": "a"}"#).is_err());
    }
}
