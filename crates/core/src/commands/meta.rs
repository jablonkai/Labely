//! `command.list`, `command.batch`.

use std::collections::{BTreeMap, BTreeSet};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::API_VERSION;
use crate::command::{Command, CommandError, CommandMeta, Ctx};
use crate::document::ElementId;
use crate::envelope::Envelope;
use crate::registry::{CommandInfo, Registry};
use crate::session::take_envelope_params;
use crate::steps::{Step, StepValue, has_refs, resolve};

/// Maximum steps per batch.
pub const MAX_BATCH_STEPS: usize = 128;
/// Maximum total size of kept step results, bytes.
pub const MAX_BATCH_RESULT_BYTES: usize = 4 * 1024 * 1024;
const MAX_BATCH_DEPTH: u32 = 4;

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListParams {
    /// Only list ids starting with this prefix, e.g. `element.`.
    #[serde(default)]
    pub prefix: Option<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct ListOutput {
    pub api_version: u32,
    pub commands: Vec<CommandInfo>,
    /// Params accepted by every command in addition to its own.
    pub envelope_params: BTreeMap<String, String>,
}

/// `command.list`
#[derive(Debug)]
pub struct CommandList;

impl Command for CommandList {
    const ID: &'static str = "command.list";
    type Params = ListParams;
    type Output = ListOutput;

    fn meta() -> CommandMeta {
        CommandMeta::query(
            "List commands",
            "List every command with its kind, description and JSON Schemas for params and \
             result. Optional `prefix` filters ids (e.g. `element.`).",
        )
    }

    fn run(ctx: &mut Ctx<'_>, p: ListParams) -> Result<ListOutput, CommandError> {
        let prefix = p.prefix.unwrap_or_default();
        let commands = ctx
            .session()
            .registry()
            .list()
            .into_iter()
            .filter(|c| c.id.starts_with(&prefix))
            .collect();
        let envelope_params = BTreeMap::from([
            (
                "terse".to_owned(),
                "boolean; true drops `result` from the envelope".to_owned(),
            ),
            (
                "coalesce".to_owned(),
                "string key; consecutive edits with the same key form one undo step".to_owned(),
            ),
        ]);
        Ok(ListOutput {
            api_version: API_VERSION,
            commands,
            envelope_params,
        })
    }
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BatchParams {
    /// Steps to run in order (max 128).
    pub steps: Vec<Step>,
    /// All or nothing (default true): any failure restores the state from before the batch,
    /// and success is one undo step. Steps that cannot be rolled back are refused: device
    /// commands (`print.*`, `device.*`, `job.*` queue control) except the ones that only read
    /// (`device.list`, `.models`, `.status`, `.settings`, `paper.detect`), file and
    /// library writes (`doc.save`, `export.*`, `template.*`, `paper.*` and `job.history_*`
    /// writes), `doc.open`, `doc.close`, `history.*` and nested batches.
    #[serde(default = "default_true")]
    pub atomic: bool,
    /// Stop at the first failed step (default true; always true when atomic).
    #[serde(default = "default_true")]
    pub stop_on_error: bool,
    /// Undo step label (default `command.batch`).
    #[serde(default)]
    pub label: Option<String>,
    /// Omit per-step `result` from the reply.
    #[serde(default)]
    pub terse: bool,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct StepResult {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<CommandError>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct BatchOutput {
    /// Steps that succeeded.
    pub completed: usize,
    /// Steps that failed (only non-zero when `atomic` is false).
    pub failed: usize,
    pub results: Vec<StepResult>,
    /// Elements created by all steps.
    pub created: Vec<ElementId>,
}

/// `command.batch`
#[derive(Debug)]
pub struct CommandBatch;

impl Command for CommandBatch {
    const ID: &'static str = "command.batch";
    type Params = BatchParams;
    type Output = BatchOutput;

    fn meta() -> CommandMeta {
        CommandMeta::edit(
            "Run batch",
            "Run several commands as one. Params: steps [{id, params}], atomic (default true: all \
             or nothing, one undo step), stop_on_error (default true), label, terse. A param \
             string that is exactly `$N`, `$N.path` or `$last.path` takes a value from an earlier \
             step's result, e.g. `$0.id` or `$1.created.0`; `$$` escapes a literal `$`. Max 128 \
             steps.",
        )
        .journal(false)
        .undoable(false)
        .standalone()
    }

    fn run(ctx: &mut Ctx<'_>, p: BatchParams) -> Result<BatchOutput, CommandError> {
        if ctx.session().batch_depth >= MAX_BATCH_DEPTH {
            return Err(too_deep());
        }
        p.check(ctx.session().registry())?;

        let before = ctx.session().state.clone();
        ctx.session().batch_depth += 1;

        let mut warnings = Vec::new();
        let out = p.run_steps(&mut warnings, &mut |id, params| {
            ctx.session().execute(id, params)
        })?;
        for w in warnings {
            ctx.warn(w);
        }
        if p.atomic {
            let label = p.label.as_deref().unwrap_or(Self::ID);
            ctx.session().collapse_history(&before, label);
        }
        Ok(out)
    }
}

impl BatchParams {
    /// What can be refused before any step runs.
    fn check(&self, registry: &Registry) -> Result<(), CommandError> {
        let n = self.steps.len();
        if n == 0 {
            return Err(CommandError::bad_params("`steps` is empty").with_param("steps"));
        }
        if n > MAX_BATCH_STEPS {
            return Err(CommandError::bad_params(format!(
                "{n} steps exceed the limit of {MAX_BATCH_STEPS}; split the batch"
            ))
            .with_param("steps"));
        }
        let atomic = self.atomic;

        // Validate before running anything.
        for (i, step) in self.steps.iter().enumerate() {
            let Some(entry) = registry.get(&step.id) else {
                let mut e = registry.unknown(&step.id);
                e.message = format!("step {i}: {}; nothing was changed", e.message);
                e.param = Some(format!("steps.{i}.id"));
                return Err(e);
            };
            if atomic && entry.meta.refused_in_atomic() {
                return Err(CommandError::bad_params(format!(
                    "step {i} ({}) cannot run inside an atomic batch because it cannot be rolled \
                     back; nothing was changed",
                    step.id
                ))
                .with_param(format!("steps.{i}.id"))
                .with_hint("run it after the batch, or pass atomic:false"));
            }
            if atomic && !has_refs(&step.params) {
                let mut params = match &step.params {
                    Value::Null => Value::Object(Default::default()),
                    v => v.clone(),
                };
                if let Value::Object(m) = &mut params {
                    m.remove("coalesce");
                    if step.id != CommandBatch::ID {
                        m.remove("terse");
                    }
                }
                if let Err(e) = entry.validate(&params) {
                    return Err(step_failed(i, &step.id, e));
                }
            }
        }
        Ok(())
    }

    /// Run the steps in order through `exec`. The error of a failed step ends an atomic batch.
    fn run_steps(
        &self,
        warnings: &mut Vec<String>,
        exec: &mut dyn FnMut(&str, Value) -> Envelope,
    ) -> Result<BatchOutput, CommandError> {
        let n = self.steps.len();
        let mut values: Vec<Option<StepValue>> = Vec::with_capacity(n);
        let mut results = Vec::with_capacity(n);
        let mut created = Vec::new();
        let mut completed = 0;
        let mut failed = 0;
        let mut bytes = 0usize;
        let mut over_limit = false;

        for (i, step) in self.steps.iter().enumerate() {
            let envelope = match resolve(&step.params, i, &values) {
                Ok(params) => exec(&step.id, params),
                Err(msg) => Envelope::failure(
                    CommandError::bad_params(msg).with_param(format!("steps.{i}.params")),
                ),
            };
            for w in &envelope.warnings {
                warnings.push(format!("step {i}: {w}"));
            }
            if envelope.ok {
                completed += 1;
                created.extend(envelope.created.iter().copied());
                let result = envelope.result.clone().unwrap_or(Value::Null);
                let size = serde_json::to_string(&result).map(|s| s.len()).unwrap_or(0);
                bytes += size;
                let keep = !self.terse && bytes <= MAX_BATCH_RESULT_BYTES;
                if bytes > MAX_BATCH_RESULT_BYTES && !over_limit {
                    over_limit = true;
                    warnings.push(format!(
                        "results from step {i} on were dropped from the reply: over the 4 MiB limit"
                    ));
                }
                results.push(StepResult {
                    ok: true,
                    result: keep.then_some(result.clone()),
                    error: None,
                });
                values.push(Some(StepValue {
                    result,
                    created: envelope.created,
                    changed: envelope.changed,
                    warnings: envelope.warnings,
                }));
            } else {
                let error = envelope
                    .error
                    .unwrap_or_else(|| CommandError::internal("step failed without an error"));
                if self.atomic {
                    return Err(step_failed(i, &step.id, error));
                }
                failed += 1;
                warnings.push(format!("step {i} ({}) failed: {}", step.id, error.message));
                results.push(StepResult {
                    ok: false,
                    result: None,
                    error: Some(error),
                });
                values.push(None);
                if self.stop_on_error {
                    break;
                }
            }
        }
        Ok(BatchOutput {
            completed,
            failed,
            results,
            created,
        })
    }
}

/// Whether `params` are those of a batch with a step that may wait for a printer or the print
/// queue, and if so whether the batch is atomic. A nested batch counts as such a step: its
/// own steps may come from a reference. Malformed params are left for the command to refuse.
fn waiting_batch(id: &str, params: &Value) -> Option<bool> {
    if id != CommandBatch::ID {
        return None;
    }
    let atomic = match params.get("atomic") {
        None => true,
        Some(v) => v.as_bool()?,
    };
    let registry = Registry::builtin();
    let waits = params.get("steps")?.as_array()?.iter().any(|s| {
        s.get("id").and_then(Value::as_str).is_some_and(|id| {
            id == CommandBatch::ID || registry.get(id).is_some_and(|e| e.meta.detached)
        })
    });
    waits.then_some(atomic)
}

/// Whether command `id` is an atomic batch with a step that waits for a printer. Such a step
/// only reads, so a host that must not block runs the batch on a [`Session::detached`] copy
/// and takes it over with [`Session::adopt_batch`].
///
/// [`Session::detached`]: crate::Session::detached
/// [`Session::adopt_batch`]: crate::Session::adopt_batch
pub fn batch_runs_on_copy(id: &str, params: &Value) -> bool {
    waiting_batch(id, params) == Some(true)
}

/// Run a non-atomic batch that may wait for a printer or the print queue as what it is, a
/// sequence of commands: each step goes through `exec` on its own, so the host is free while
/// one waits. `None`, with nothing run, for every other command.
pub fn execute_split(
    id: &str,
    params: &Value,
    exec: &mut dyn FnMut(&str, Value) -> Envelope,
) -> Option<Envelope> {
    split_at(id, params, 0, exec)
}

fn split_at(
    id: &str,
    params: &Value,
    depth: u32,
    exec: &mut dyn FnMut(&str, Value) -> Envelope,
) -> Option<Envelope> {
    if waiting_batch(id, params) != Some(false) {
        return None;
    }
    let mut params = params.clone();
    take_envelope_params(id, &mut params).ok()?;
    let batch: BatchParams = serde_json::from_value(params).ok()?;
    if depth >= MAX_BATCH_DEPTH {
        return Some(Envelope::failure(too_deep()));
    }
    if let Err(e) = batch.check(Registry::builtin()) {
        return Some(Envelope::failure(e));
    }
    let (mut changed, mut created) = (BTreeSet::new(), BTreeSet::new());
    let mut warnings = Vec::new();
    let out = batch.run_steps(&mut warnings, &mut |id, params| {
        let env = match split_at(id, &params, depth + 1, exec) {
            Some(env) => env,
            None => exec(id, params),
        };
        changed.extend(env.changed.iter().copied());
        created.extend(env.created.iter().copied());
        env
    });
    let result = out.and_then(|o| {
        serde_json::to_value(o).map_err(|e| CommandError::internal(format!("batch result: {e}")))
    });
    Some(match result {
        Ok(result) => Envelope::success(
            Some(result),
            changed.difference(&created).copied().collect(),
            created.into_iter().collect(),
            warnings,
        ),
        Err(e) => Envelope::failure(e),
    })
}

fn too_deep() -> CommandError {
    CommandError::bad_params("batches are nested too deeply")
}

fn step_failed(i: usize, id: &str, mut e: CommandError) -> CommandError {
    e.message = format!("step {i} ({id}) failed: {}; nothing was changed", e.message);
    e
}
