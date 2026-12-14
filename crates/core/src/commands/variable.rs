//! `variable.set`, and the variables asked for at print time (issue #212).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::command::{Command, CommandError, CommandMeta, Ctx};

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetParams {
    #[serde(default)]
    pub doc_id: Option<String>,
    /// Variable name, used as `{{name}}` in text and code data.
    pub name: String,
    pub value: String,
    /// Ask for this variable when printing: the print forms show a field for it, filled
    /// with `value`, and what is typed there is used for that job only. Unchanged when
    /// absent (a new variable is not asked for).
    #[serde(default)]
    pub ask_at_print: Option<bool>,
    /// Label of the field in the print form; the variable name when empty. Unchanged when
    /// absent. Needs a variable that is asked for.
    #[serde(default)]
    pub prompt: Option<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct SetOutput {
    pub name: String,
    pub value: String,
    /// Previous value, if the variable existed.
    pub previous: Option<String>,
    /// Whether the print forms ask for this variable.
    pub ask_at_print: bool,
    /// Label of its field in the print form, when it has one.
    pub prompt: Option<String>,
}

/// `variable.set`
#[derive(Debug)]
pub struct VariableSet;

impl Command for VariableSet {
    const ID: &'static str = "variable.set";
    type Params = SetParams;
    type Output = SetOutput;

    fn meta() -> CommandMeta {
        CommandMeta::edit(
            "Set variable",
            "Set a document variable; `{{name}}` in text, barcode and 2D-code data is replaced \
             by its value when rendering and printing. With `ask_at_print` the print \
             forms ask for it (labelled `prompt`) and use the answer for that job only; \
             agents pass such values as `variables` to print.submit, export.* and \
             render.preview.",
        )
    }

    fn run(ctx: &mut Ctx<'_>, p: SetParams) -> Result<SetOutput, CommandError> {
        let name = p.name.trim().to_owned();
        if name.is_empty() || name.contains("{{") || name.contains("}}") {
            return Err(CommandError::bad_params(
                "variable name must be non-empty and contain no braces",
            )
            .with_param("name"));
        }
        let doc = ctx.doc_mut(p.doc_id.as_deref())?;
        let previous = doc.variables.insert(name.clone(), p.value.clone());
        match p.ask_at_print {
            Some(true) => {
                doc.ask_at_print.entry(name.clone()).or_default();
            }
            Some(false) => {
                doc.ask_at_print.remove(&name);
            }
            None => {}
        }
        if let Some(prompt) = p.prompt {
            let Some(ask) = doc.ask_at_print.get_mut(&name) else {
                return Err(CommandError::bad_params(format!(
                    "`prompt` is the label of a variable asked at print, and `{name}` is not"
                ))
                .with_param("prompt")
                .with_hint("pass ask_at_print: true with it"));
            };
            let prompt = prompt.trim();
            ask.label = (!prompt.is_empty()).then(|| prompt.to_owned());
        }
        let ask = doc.ask_at_print.get(&name);
        Ok(SetOutput {
            ask_at_print: ask.is_some(),
            prompt: ask.and_then(|a| a.label.clone()),
            name,
            value: p.value,
            previous,
        })
    }
}
