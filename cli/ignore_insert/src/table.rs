use crate::form::{Form, Place, TemplateError};

struct Row {
    accepts_errors: bool,
    never: &'static [&'static str],
    place: Place,
    separator: &'static str,
    template: &'static str,
    tool: &'static str,
}

include!(env!("DX_IGNORE_FORMS_GEN"));

#[inline]
pub fn registered_forms() -> Result<Vec<Form>, TemplateError> {
    ROWS.iter()
        .map(|row| {
            Form::new(row.tool, row.template, row.place, row.never)
                .map(|form| form.with_separator(row.separator))
                .map(|form| {
                    if row.accepts_errors {
                        form
                    } else {
                        form.without_errors()
                    }
                })
        })
        .collect()
}
