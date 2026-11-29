//! The person's own templates for new notes (ADR 0015): a name and a text, saved from a note,
//! renamed, deleted. Kept in `templates.json` in Hangar Note's data folder, never in Hangar's
//! files:
//!
//! ```json
//! { "version": 1,
//!   "templates": [ { "id": "<uuid>", "name": "Weekly review", "text": "# Week\n..." } ] }
//! ```
//!
//! The built-in templates (checklist, meeting, day plan) are UI texts in the twelve languages
//! (`i18n/<lang>.json`, `src/templates.ts`), not entries of this file. Unknown fields at the top
//! and in each template are kept and written back, so a newer build's survive this one's writes.
//!
//! The rules live in [`Templates`], pure; [`crate::docfile::DocStore`] applies one change at a
//! time to the file as it is on disk, under `.templates.json.lock`.

use serde::{Deserialize, Serialize, Serializer};
use serde_json::{Map, Value};

use crate::docfile::{DocIo, DocStore, Document};
use crate::notes::{check_id, validate_title, INVALID_ID_CODE, INVALID_TITLE_CODE};

pub const TEMPLATES_FILE: &str = "templates.json";
pub const TEMPLATES_VERSION: u32 = 1;
/// Enough for anyone's own templates, few enough for one menu.
pub const MAX_TEMPLATES: usize = 50;
/// The limit of a category's name (ADR 0011), so a template stays one line of a menu.
pub const MAX_TEMPLATE_NAME_CHARS: usize = 40;
/// A template is a start, not a document: 64 KiB of UTF-8.
pub const MAX_TEMPLATE_BYTES: usize = 64 * 1024;
/// Fifty full templates, each escaped as JSON at worst six bytes per byte, fit below this.
const MAX_TEMPLATES_FILE_BYTES: usize = 24 * 1024 * 1024;

/// Another template has that name already (without regard to case).
pub const TEMPLATE_EXISTS_CODE: &str = "template-exists";
/// [`MAX_TEMPLATES`] exist already.
pub const TEMPLATE_LIMIT_CODE: &str = "template-limit";
/// The note is longer than [`MAX_TEMPLATE_BYTES`].
pub const TEMPLATE_TOO_LARGE_CODE: &str = "template-too-large";

pub type TemplateStore = DocStore<Templates>;

/// One template. `extra`: fields of a newer build, written back as they were; they stay in the
/// backend, a window sees a [`TemplateView`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Template {
    pub id: String,
    pub name: String,
    pub text: String,
    #[serde(flatten)]
    extra: Map<String, Value>,
}

impl Template {
    pub fn id(&self) -> &str {
        &self.id
    }
}

/// A template as a window sees it (security review N1): its ID, name and text, never the fields of
/// a newer build, which only the backend keeps and writes back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TemplateView {
    pub id: String,
    pub name: String,
    pub text: String,
}

impl From<&Template> for TemplateView {
    fn from(template: &Template) -> Self {
        Self {
            id: template.id.clone(),
            name: template.name.clone(),
            text: template.text.clone(),
        }
    }
}

/// What a delete took away, so "Undo" can put it back as it was, its unknown fields included. It
/// stays in the backend (`NotesService`); a window gets only a [`DeletedTemplateRef`].
#[derive(Debug, Clone, PartialEq)]
pub struct DeletedTemplate {
    pub template: Template,
    /// Its place in the order.
    pub position: usize,
}

/// What a window learns of a delete: which template went, from where. "Undo" names the ID only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DeletedTemplateRef {
    pub id: String,
    pub position: usize,
}

#[derive(Debug, thiserror::Error)]
pub enum TemplateError {
    #[error("Invalid template name: {0}")]
    InvalidName(&'static str),
    #[error("A template with that name exists already")]
    Exists,
    #[error("No more templates allowed")]
    Limit,
    #[error("The text is longer than a template may be")]
    TooLarge,
    #[error("Unknown template")]
    Unknown,
    #[error("Invalid template ID")]
    InvalidId,
    #[error(transparent)]
    Io(#[from] DocIo),
}

impl TemplateError {
    /// The fixed code of every variant (security review B4).
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidName(_) => INVALID_TITLE_CODE,
            Self::Exists => TEMPLATE_EXISTS_CODE,
            Self::Limit => TEMPLATE_LIMIT_CODE,
            Self::TooLarge => TEMPLATE_TOO_LARGE_CODE,
            Self::Unknown => crate::fsio::StorageCode::NotFound.as_str(),
            Self::InvalidId => INVALID_ID_CODE,
            Self::Io(error) => error.code().as_str(),
        }
    }
}

impl Serialize for TemplateError {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.code())
    }
}

/// A template's name by the rules of note titles (`notes::validate_title`), at most
/// [`MAX_TEMPLATE_NAME_CHARS`] characters.
pub fn validate_template_name(name: &str) -> Result<String, TemplateError> {
    let name = validate_title(name).map_err(|error| match error {
        crate::notes::NotesError::InvalidTitle(reason) => TemplateError::InvalidName(reason),
        _ => TemplateError::InvalidName("invalid"),
    })?;
    if name.chars().count() > MAX_TEMPLATE_NAME_CHARS {
        return Err(TemplateError::InvalidName("too long"));
    }
    Ok(name)
}

/// The name a template saved from a note starts with: the note's title, cut to the limit at a
/// character, never inside one.
pub fn name_from_title(title: &str) -> String {
    let cut: String = title.chars().take(MAX_TEMPLATE_NAME_CHARS).collect();
    cut.trim_end().to_owned()
}

fn same_name(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

fn checked_id(id: &str) -> Result<String, TemplateError> {
    check_id(id).map_err(|_| TemplateError::InvalidId)
}

fn canonical_id(id: &str) -> bool {
    check_id(id).is_ok_and(|checked| checked == id)
}

/// All templates in their order. Pure.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Templates {
    list: Vec<Template>,
    /// Fields of a newer build at the top of the file.
    extra: Map<String, Value>,
}

#[derive(Serialize)]
struct OnDisk<'a> {
    version: u32,
    templates: &'a [Template],
    #[serde(flatten)]
    extra: &'a Map<String, Value>,
}

impl Document for Templates {
    const MAX_BYTES: usize = MAX_TEMPLATES_FILE_BYTES;

    /// `None` for anything that is not version 1 of this layout; templates that break a rule are
    /// dropped one by one (the file is untrusted).
    fn parse(bytes: &[u8]) -> Option<Self> {
        let Value::Object(mut top) = serde_json::from_slice::<Value>(bytes).ok()? else {
            return None;
        };
        if top.remove("version")?.as_u64()? != u64::from(TEMPLATES_VERSION) {
            return None;
        }
        let list = match top.remove("templates") {
            None => Vec::new(),
            Some(Value::Array(list)) => list,
            Some(_) => return None,
        };
        let mut parsed = Self {
            extra: top,
            ..Self::default()
        };
        for value in list {
            if parsed.list.len() >= MAX_TEMPLATES {
                break;
            }
            let Some(template) = Self::parse_template(value) else {
                continue;
            };
            let taken = parsed
                .list
                .iter()
                .any(|other| other.id == template.id || same_name(&other.name, &template.name));
            if !taken {
                parsed.list.push(template);
            }
        }
        Some(parsed)
    }

    fn to_bytes(&self) -> serde_json::Result<Vec<u8>> {
        serde_json::to_vec_pretty(&OnDisk {
            version: TEMPLATES_VERSION,
            templates: &self.list,
            extra: &self.extra,
        })
    }
}

impl Templates {
    fn parse_template(value: Value) -> Option<Template> {
        let Value::Object(mut fields) = value else {
            return None;
        };
        let Value::String(id) = fields.remove("id")? else {
            return None;
        };
        let Value::String(name) = fields.remove("name")? else {
            return None;
        };
        let Value::String(text) = fields.remove("text")? else {
            return None;
        };
        if !canonical_id(&id) || text.len() > MAX_TEMPLATE_BYTES {
            return None;
        }
        let name = validate_template_name(&name).ok()?;
        Some(Template {
            id,
            name,
            text,
            extra: fields,
        })
    }

    /// The templates in their order.
    pub fn list(&self) -> &[Template] {
        &self.list
    }

    fn position(&self, id: &str) -> Option<usize> {
        self.list.iter().position(|template| template.id == id)
    }

    fn known(&self, id: &str) -> Result<usize, TemplateError> {
        let id = checked_id(id)?;
        self.position(&id).ok_or(TemplateError::Unknown)
    }

    fn taken(&self, name: &str, except: Option<&str>) -> bool {
        self.list
            .iter()
            .any(|other| Some(other.id.as_str()) != except && same_name(&other.name, name))
    }

    /// `base`, else "`base` 2", "`base` 3" and so on, cut so the whole stays within the limit:
    /// saving a note twice gives two templates, never an error.
    fn free_name(&self, base: &str) -> Result<String, TemplateError> {
        let base = validate_template_name(base)?;
        if !self.taken(&base, None) {
            return Ok(base);
        }
        for n in 2..=MAX_TEMPLATES + 1 {
            let suffix = format!(" {n}");
            let room = MAX_TEMPLATE_NAME_CHARS - suffix.chars().count();
            let head: String = base.chars().take(room).collect();
            let name = format!("{}{suffix}", head.trim_end());
            if !self.taken(&name, None) {
                return Ok(name);
            }
        }
        Err(TemplateError::Exists)
    }

    /// A new template at the end under the ID given (the caller makes a fresh one), named `name`
    /// or, when that is taken, `name` with the next free number.
    pub fn create(&mut self, id: &str, name: &str, text: &str) -> Result<Template, TemplateError> {
        let id = checked_id(id)?;
        if self.list.len() >= MAX_TEMPLATES {
            return Err(TemplateError::Limit);
        }
        if text.len() > MAX_TEMPLATE_BYTES {
            return Err(TemplateError::TooLarge);
        }
        if self.position(&id).is_some() {
            return Err(TemplateError::InvalidId);
        }
        let template = Template {
            id,
            name: self.free_name(name)?,
            text: text.to_owned(),
            extra: Map::new(),
        };
        self.list.push(template.clone());
        Ok(template)
    }

    /// A new name; another template's name is refused ([`TemplateError::Exists`]).
    pub fn rename(&mut self, id: &str, name: &str) -> Result<Template, TemplateError> {
        let at = self.known(id)?;
        let name = validate_template_name(name)?;
        if self.taken(&name, Some(&self.list[at].id)) {
            return Err(TemplateError::Exists);
        }
        self.list[at].name = name;
        Ok(self.list[at].clone())
    }

    pub fn delete(&mut self, id: &str) -> Result<DeletedTemplate, TemplateError> {
        let position = self.known(id)?;
        let template = self.list.remove(position);
        Ok(DeletedTemplate { template, position })
    }

    /// Puts a deleted template back at its place ("Undo"), its unknown fields included; back
    /// already: as it is. A name taken meanwhile gets the next free number.
    pub fn restore(&mut self, deleted: &DeletedTemplate) -> Result<Template, TemplateError> {
        let id = checked_id(&deleted.template.id)?;
        if let Some(at) = self.position(&id) {
            return Ok(self.list[at].clone());
        }
        if self.list.len() >= MAX_TEMPLATES {
            return Err(TemplateError::Limit);
        }
        if deleted.template.text.len() > MAX_TEMPLATE_BYTES {
            return Err(TemplateError::TooLarge);
        }
        let mut template = deleted.template.clone();
        template.id = id;
        template.name = self.free_name(&deleted.template.name)?;
        let to = deleted.position.min(self.list.len());
        self.list.insert(to, template.clone());
        Ok(template)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meta::MetaWrites;
    use crate::test_support::TempDir;

    const T1: &str = "11111111-1111-4111-8111-111111111111";
    const T2: &str = "22222222-2222-4222-8222-222222222222";
    const T3: &str = "33333333-3333-4333-8333-333333333333";

    fn names(data: &Templates) -> Vec<&str> {
        data.list().iter().map(|t| t.name.as_str()).collect()
    }

    #[test]
    fn a_taken_name_gets_the_next_number_when_saving() {
        let mut data = Templates::default();
        data.create(T1, "Weekly", "a").unwrap();
        assert_eq!(data.create(T2, "weekly", "b").unwrap().name, "weekly 2");
        assert_eq!(data.create(T3, "Weekly", "c").unwrap().name, "Weekly 3");
        // A long name is cut so the number still fits.
        let long = "x".repeat(MAX_TEMPLATE_NAME_CHARS);
        let mut data = Templates::default();
        data.create(T1, &long, "").unwrap();
        let second = data.create(T2, &long, "").unwrap();
        assert_eq!(second.name.chars().count(), MAX_TEMPLATE_NAME_CHARS);
        assert!(second.name.ends_with(" 2"));
    }

    #[test]
    fn names_follow_the_title_rules() {
        let mut data = Templates::default();
        for bad in ["", "  ", "a\nb", "a\u{2028}b", &"x".repeat(41)] {
            assert!(
                matches!(data.create(T1, bad, ""), Err(TemplateError::InvalidName(_))),
                "{bad:?}"
            );
        }
        assert_eq!(name_from_title(&"ü".repeat(50)), "ü".repeat(40));
        assert_eq!(
            name_from_title("Plan for the week ahead and the one after it"),
            "Plan for the week ahead and the one afte"
        );
        assert_eq!(TemplateError::InvalidName("x").code(), "invalid-title");
    }

    #[test]
    fn renaming_refuses_another_s_name() {
        let mut data = Templates::default();
        data.create(T1, "Week", "").unwrap();
        data.create(T2, "Day", "").unwrap();
        assert_eq!(data.rename(T1, "WEEK").unwrap().name, "WEEK");
        assert!(matches!(
            data.rename(T2, "week"),
            Err(TemplateError::Exists)
        ));
        assert!(matches!(data.rename(T3, "x"), Err(TemplateError::Unknown)));
        assert!(matches!(
            data.rename("no", "x"),
            Err(TemplateError::InvalidId)
        ));
        assert_eq!(TemplateError::Exists.code(), "template-exists");
        assert_eq!(TemplateError::Unknown.code(), "not-found");
    }

    #[test]
    fn limits_hold() {
        let mut data = Templates::default();
        let big = "x".repeat(MAX_TEMPLATE_BYTES + 1);
        assert!(matches!(
            data.create(T1, "Big", &big),
            Err(TemplateError::TooLarge)
        ));
        assert_eq!(TemplateError::TooLarge.code(), "template-too-large");
        for n in 0..MAX_TEMPLATES {
            let id = format!("{n:08}-1111-4111-8111-111111111111");
            data.create(&id, &format!("t{n}"), "").unwrap();
        }
        assert!(matches!(
            data.create(T1, "more", ""),
            Err(TemplateError::Limit)
        ));
        assert_eq!(TemplateError::Limit.code(), "template-limit");
    }

    #[test]
    fn deleting_can_be_undone_at_the_same_place() {
        let mut data = Templates::default();
        data.create(T1, "One", "1").unwrap();
        data.create(T2, "Two", "2").unwrap();
        data.create(T3, "Three", "3").unwrap();
        let before = data.clone();
        let deleted = data.delete(T2).unwrap();
        assert_eq!(deleted.position, 1);
        assert_eq!(names(&data), ["One", "Three"]);
        data.restore(&deleted).unwrap();
        assert_eq!(data, before);
        // Undo twice changes nothing more.
        data.restore(&deleted).unwrap();
        assert_eq!(data, before);
        // A name taken meanwhile gets a number; a forged one is checked.
        let deleted = data.delete(T2).unwrap();
        data.rename(T3, "Two").unwrap();
        assert_eq!(data.restore(&deleted).unwrap().name, "Two 2");
        let mut forged = deleted.clone();
        forged.template.id = "x".into();
        assert!(matches!(
            data.restore(&forged),
            Err(TemplateError::InvalidId)
        ));
    }

    /// Security review N1: a window sees ID, name and text only; the fields of a newer build stay
    /// in the backend and come back with an undone delete.
    #[test]
    fn unknown_fields_stay_in_the_backend_and_survive_an_undo() {
        let json = serde_json::json!({
            "version": 1,
            "templates": [{ "id": T1, "name": "Week", "text": "x", "icon": "star" }]
        });
        let mut data = Templates::parse(json.to_string().as_bytes()).unwrap();
        let view = TemplateView::from(&data.list()[0]);
        assert_eq!(
            serde_json::to_value(&view).unwrap(),
            serde_json::json!({ "id": T1, "name": "Week", "text": "x" })
        );
        let deleted = data.delete(T1).unwrap();
        assert_eq!(
            serde_json::to_value(DeletedTemplateRef {
                id: deleted.template.id().to_owned(),
                position: deleted.position
            })
            .unwrap(),
            serde_json::json!({ "id": T1, "position": 0 })
        );
        data.restore(&deleted).unwrap();
        let written: Value = serde_json::from_slice(&data.to_bytes().unwrap()).unwrap();
        assert_eq!(written["templates"][0]["icon"], "star");
    }

    #[test]
    fn the_file_is_untrusted_and_unknown_fields_survive() {
        let json = serde_json::json!({
            "version": 1,
            "future": true,
            "templates": [
                { "id": T1, "name": "Week", "text": "# Week\n", "icon": "star" },
                { "id": T1, "name": "Twice", "text": "" },
                { "id": T2, "name": "week", "text": "" },
                { "id": T3, "name": "Big", "text": "x".repeat(MAX_TEMPLATE_BYTES + 1) },
                { "id": "T3", "name": "Upper", "text": "" },
                { "id": T3, "name": "bad\nname", "text": "" },
                { "id": T3, "name": "No text" },
                "garbage"
            ]
        });
        let data = Templates::parse(json.to_string().as_bytes()).unwrap();
        assert_eq!(names(&data), ["Week"]);
        let written: Value = serde_json::from_slice(&data.to_bytes().unwrap()).unwrap();
        assert_eq!(written["future"], true);
        assert_eq!(written["templates"][0]["icon"], "star");
        for bad in [
            &b"{ cut"[..],
            br#"{"version":2,"templates":[]}"#,
            br#"{"templates":[]}"#,
            br#"{"version":1,"templates":{}}"#,
        ] {
            assert!(Templates::parse(bad).is_none());
        }
    }

    #[test]
    fn the_store_keeps_both_writers_changes() {
        let dir = TempDir::new("templates-store");
        let path = dir.path().join(TEMPLATES_FILE);
        let a = TemplateStore::open(&path, MetaWrites::Allowed);
        let b = TemplateStore::open(&path, MetaWrites::Allowed);
        a.change(|data| data.create(T1, "One", "1")).unwrap();
        b.change(|data| data.create(T2, "One", "2")).unwrap();
        assert_eq!(names(&a.refresh()), ["One", "One 2"]);
        assert!(dir.path().join(".templates.json.lock").is_file());
    }
}
