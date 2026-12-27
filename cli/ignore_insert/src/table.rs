use crate::form::{Form, Place, TemplateError};

struct Row {
    never: &'static [&'static str],
    place: Place,
    template: &'static str,
    tool: &'static str,
}

include!(env!("DX_IGNORE_FORMS_GEN"));

#[inline]
pub fn registered_forms() -> Result<Vec<Form>, TemplateError> {
    ROWS.iter()
        .map(|row| Form::new(row.tool, row.template, row.place, row.never))
        .collect()
}
