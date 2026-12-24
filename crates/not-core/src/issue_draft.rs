//! What a task becomes as a GitHub issue (ADR 0045).

use crate::store::Store;
use crate::{Result, markdown};

/// What will be published, to show before it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssueDraft {
    pub title: String,
    /// Markdown: the notes, then the subtasks as a checklist.
    pub body: String,
    /// Pictures in the notes, which are left out.
    pub pictures: u32,
}

impl Store {
    pub fn issue_draft(&self, id: &str) -> Result<IssueDraft> {
        let task = self.task_by_id(id)?;
        let pictures = markdown::images(&task.notes).len() as u32;
        let notes: Vec<&str> = markdown::without_images(&task.notes);
        let mut parts = vec![notes.join("\n").trim().to_owned()];
        let mut list = Vec::new();
        self.checklist_of(id, 0, &mut list)?;
        parts.push(list.join("\n"));
        parts.retain(|p| !p.is_empty());
        Ok(IssueDraft {
            title: task.title,
            body: parts.join("\n\n"),
            pictures,
        })
    }

    fn checklist_of(&self, id: &str, depth: usize, out: &mut Vec<String>) -> Result<()> {
        for task in self.subtasks(id)? {
            let done = if task.completed_at.is_some() { 'x' } else { ' ' };
            out.push(format!("{}- [{done}] {}", "  ".repeat(depth), task.title));
            self.checklist_of(&task.id, depth + 1, out)?;
        }
        Ok(())
    }
}
