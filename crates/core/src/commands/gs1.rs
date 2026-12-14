//! GS1 data helpers for agents and the phone editors: `gs1.parse`, `gs1.build` (ADR-0056).
//!
//! Both are queries over [`crate::gs1`]: they read no document. The studio calls the same
//! functions directly.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::command::{Command, CommandError, CommandMeta, Ctx};
use crate::gs1::{self, Field, Problem};

/// Most fields `gs1.build` takes.
const MAX_FIELDS: usize = 64;

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ParseParams {
    /// GS1 data: bracketed AIs such as `(01)09501101530003(10)LOT7`, or a raw element string
    /// with ASCII GS (0x1D) after variable-length values.
    pub data: String,
}

/// One AI of parsed GS1 data.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ParsedField {
    pub ai: String,
    pub value: String,
    /// English title from the AI table; absent for an AI that is not in it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct Gs1Output {
    /// No problem is an error: the data encodes as GS1-128, GS1 DataMatrix or GS1 QR.
    pub ok: bool,
    /// The data in bracketed form, ready for `data` of a GS1 barcode or code2d.
    pub data: String,
    /// The fields in order; empty when the syntax is broken.
    pub fields: Vec<ParsedField>,
    /// Rule problems: `kind` is syntax, unknown_ai (a warning), length, digits, charset,
    /// check_digit or date; `ai` names the field; `expected` is the length, digit or format.
    pub problems: Vec<Problem>,
}

fn output(fields: Vec<Field>, problems: Vec<Problem>) -> Gs1Output {
    Gs1Output {
        ok: !problems.iter().any(Problem::is_error),
        data: gs1::build(&fields),
        fields: fields
            .into_iter()
            .map(|f| ParsedField {
                title: gs1::lookup(&f.ai).map(|d| d.title.to_owned()),
                ai: f.ai,
                value: f.value,
            })
            .collect(),
        problems,
    }
}

/// `gs1.parse`
#[derive(Debug)]
pub struct Gs1Parse;

impl Command for Gs1Parse {
    const ID: &'static str = "gs1.parse";
    type Params = ParseParams;
    type Output = Gs1Output;

    fn meta() -> CommandMeta {
        CommandMeta::query(
            "Parse GS1 data",
            "Split GS1 data (bracketed `(01)…(10)…` or a raw element string) into AI fields and \
             check each against the AI table: length, digits, GS1 character set, GTIN/SSCC/GLN \
             check digits and YYMMDD dates. Returns {ok, data (bracketed), fields:[{ai, value, \
             title?}], problems:[{ai?, kind, expected?, message}]}. Use it before setting the \
             data of a gs1_128, gs1_data_matrix or gs1_qr code.",
        )
    }

    fn run(_ctx: &mut Ctx<'_>, p: ParseParams) -> Result<Gs1Output, CommandError> {
        Ok(match gs1::parse(&p.data) {
            Ok(fields) => {
                let problems = fields.iter().filter_map(gs1::validate).collect();
                output(fields, problems)
            }
            Err(problem) => Gs1Output {
                ok: false,
                data: p.data.trim().to_owned(),
                fields: Vec::new(),
                problems: vec![problem],
            },
        })
    }
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BuildParams {
    /// The fields in order, e.g. `[{"ai": "01", "value": "09501101530003"}, {"ai": "17",
    /// "value": "250101"}]`. A value may hold `{{binding}}`s; those are not checked.
    pub fields: Vec<Field>,
}

/// `gs1.build`
#[derive(Debug)]
pub struct Gs1Build;

impl Command for Gs1Build {
    const ID: &'static str = "gs1.build";
    type Params = BuildParams;
    type Output = Gs1Output;

    fn meta() -> CommandMeta {
        CommandMeta::query(
            "Build GS1 data",
            "Build bracketed GS1 data from AI fields and check it like gs1.parse. Brackets in \
             values are escaped as `\\(` and `\\)`. Returns {ok, data, fields, problems}; set \
             `data` on a gs1_128, gs1_data_matrix or gs1_qr code with element.set_props.",
        )
    }

    fn run(_ctx: &mut Ctx<'_>, p: BuildParams) -> Result<Gs1Output, CommandError> {
        if p.fields.is_empty() {
            return Err(CommandError::bad_params("fields must not be empty").with_param("fields"));
        }
        if p.fields.len() > MAX_FIELDS {
            return Err(CommandError::bad_params(format!(
                "at most {MAX_FIELDS} fields are allowed"
            ))
            .with_param("fields"));
        }
        for (i, f) in p.fields.iter().enumerate() {
            let ai = f.ai.trim();
            if !(2..=4).contains(&ai.len()) || !ai.bytes().all(|b| b.is_ascii_digit()) {
                return Err(CommandError::bad_params(format!(
                    "`{ai}` is not a GS1 application identifier (2 to 4 digits)"
                ))
                .with_param(format!("fields[{i}].ai")));
            }
        }
        let data = gs1::build(&p.fields);
        Ok(match gs1::parse(&data) {
            Ok(fields) => {
                let problems = fields.iter().filter_map(gs1::validate).collect();
                output(fields, problems)
            }
            Err(problem) => Gs1Output {
                ok: false,
                data,
                fields: Vec::new(),
                problems: vec![problem],
            },
        })
    }
}
