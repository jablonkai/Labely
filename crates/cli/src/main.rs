//! `labely`: scriptable front end over the command registry.
//!
//! Every subcommand is a thin wrapper around `Session::execute`; `labely run` exposes the
//! registry directly. `labely watch` ([`watch`]) prints the files dropped into a folder.

use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, bail};
use base64::Engine as _;
use clap::{Parser, Subcommand};
use labely_core::session::Session;
use serde_json::{Value, json};

mod watch;

#[derive(Parser)]
#[command(name = "labely", version, about = "Free, open-source label printing")]
struct Cli {
    /// Print raw JSON envelopes.
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// List all commands with their JSON schemas.
    Commands,
    /// Run one command (`--cmd`/`--params`) or a script of steps, optionally on a document.
    Run {
        /// Document to open first.
        file: Option<PathBuf>,
        #[arg(long)]
        cmd: Option<String>,
        /// JSON params for `--cmd`.
        #[arg(long, default_value = "{}")]
        params: String,
        /// JSON file: `[{"id": …, "params": {…}}, …]`, run as one atomic batch.
        #[arg(long, conflicts_with = "cmd")]
        script: Option<PathBuf>,
        /// Save the document after running (to FILE, or this path).
        #[arg(long)]
        save: Option<Option<PathBuf>>,
        /// Write the session journal (a replayable script) to this file.
        #[arg(long)]
        journal: Option<PathBuf>,
    },
    /// MCP server on stdio. Forwards to a running studio when one is listening (bridge),
    /// otherwise serves an in-process session (headless).
    Mcp {
        /// Always serve in-process, even if a studio is running.
        #[arg(long, conflicts_with = "connect")]
        headless: bool,
        /// Only bridge to a running studio; fail if none is listening.
        #[arg(long)]
        connect: bool,
        /// Headless: let agents print (otherwise print.* is refused).
        #[arg(long)]
        allow_print: bool,
        /// Headless: directory agents may read and write, except hidden files and Labely's own
        /// data (repeatable; default: current dir).
        #[arg(long = "root")]
        roots: Vec<PathBuf>,
        /// Studio connection file (default: <app-data>/mcp-connection.json).
        #[arg(long)]
        connection: Option<PathBuf>,
    },
    /// Render a document to PNG.
    Render {
        file: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        #[arg(long)]
        dpi: Option<u32>,
        /// Data record to render, 1-based.
        #[arg(long)]
        record: Option<usize>,
        /// Attach this data file first (.csv, .tsv, .xlsx, .xls, .ods, .vcf; `-` reads CSV
        /// from stdin).
        #[arg(long)]
        data: Option<PathBuf>,
    },
    /// Export labels to a PDF (one page per label, or multi-up on sheets with `--sheet`) or
    /// a PNG, by the output extension.
    Export {
        file: PathBuf,
        /// `.pdf` or `.png` file to write.
        #[arg(short, long)]
        output: PathBuf,
        #[arg(long)]
        dpi: Option<u32>,
        /// Attach this data file first (.csv, .tsv, .xlsx, .xls, .ods, .vcf; `-` reads CSV
        /// from stdin).
        #[arg(long)]
        data: Option<PathBuf>,
        /// PDF: records to export, 1-based (`all` by default). PNG: the one record (`3`).
        #[arg(long)]
        records: Option<String>,
        /// PDF without data: number of labels (serials advance per label). A PNG holds one.
        #[arg(long)]
        count: Option<u32>,
        /// Value of a variable for this run only, as `name=value` (repeatable). The
        /// document is not changed.
        #[arg(long = "var", value_name = "NAME=VALUE", value_parser = parse_var)]
        vars: Vec<(String, String)>,
        #[command(flatten)]
        sheet: SheetOpts,
    },
    /// Print a `labely://` share link of a document (ADR-0057): it opens the label in
    /// another Labely. Fails when the document is too large for a link.
    Share {
        file: PathBuf,
        /// Also write the link as a QR code PNG; fails when the link is too long for one.
        #[arg(long, value_name = "PNG")]
        qr: Option<PathBuf>,
    },
    /// Save the document of a `labely://` share link as a `.labely` file.
    OpenLink {
        /// The link (`-` reads it from stdin).
        url: String,
        /// `.labely` file to write.
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Check a document for printing problems.
    Check {
        file: PathBuf,
        #[arg(long)]
        dpi: Option<u32>,
    },
    /// Print a document.
    Print {
        file: PathBuf,
        /// `ble:<id>`, `usb:<port>`, `tcp:<host>[:<port>]`, `fake:<dir>[?model=<id>]` or
        /// `sim:<model id>`. Add `?model=<id>` for a printer that is not a NIIMBOT.
        #[arg(short, long)]
        printer: String,
        /// Attach this data file first (.csv, .tsv, .xlsx, .xls, .ods, .vcf; `-` reads CSV
        /// from stdin).
        #[arg(long)]
        data: Option<PathBuf>,
        /// Records to print, 1-based: `all` (default), `3`, `1,4,6-9`.
        #[arg(long)]
        records: Option<String>,
        /// Labels to print when there is no data (serials advance per label).
        #[arg(long)]
        count: Option<u32>,
        #[command(flatten)]
        job: JobOpts,
    },
    /// Print every data file dropped into a folder with a template, then move it to the
    /// folder's `done` or `failed` subfolder. Runs until Ctrl-C.
    Watch {
        /// Folder to watch for .csv, .tsv, .xlsx, .xls, .ods and .vcf files.
        dir: PathBuf,
        /// Document every file is printed with; each row of a file is one label.
        #[arg(short, long)]
        template: PathBuf,
        /// `ble:<id>`, `usb:<port>`, `tcp:<host>[:<port>]`, `fake:<dir>[?model=<id>]` or
        /// `sim:<model id>`. Add `?model=<id>` for a printer that is not a NIIMBOT.
        #[arg(short, long)]
        printer: String,
        /// Print the files that are ready and exit; the exit code is 1 if one failed.
        #[arg(long)]
        once: bool,
        /// How often the folder is looked at, in ms.
        #[arg(long, default_value_t = 1000, value_parser = clap::value_parser!(u64).range(10..))]
        interval_ms: u64,
        /// A file is taken when it has not changed for this long, in ms.
        #[arg(long, default_value_t = 2000)]
        settle_ms: u64,
        #[command(flatten)]
        job: JobOpts,
    },
    /// Show a printer's status (battery, lid, loaded labels).
    Status {
        #[arg(short, long)]
        printer: String,
    },
    /// Discover printers (Bluetooth and USB).
    Devices {
        #[arg(long, default_value_t = 5000)]
        timeout_ms: u64,
    },
    /// List known printer models.
    Models,
}

/// The sheet options of `labely export`: the `sheet` parameter of `export.pdf`.
#[derive(clap::Args)]
struct SheetOpts {
    /// PDF: put the labels multi-up on sheets of this page size, for an office printer.
    /// A cell has the label's size; a grid that does not fit the page is refused.
    #[arg(long, value_name = "PAGE", value_parser = ["a4", "letter", "custom"])]
    sheet: Option<String>,
    /// Page width in mm, with `--sheet custom`.
    #[arg(long, requires = "sheet", value_name = "MM")]
    page_width: Option<f64>,
    /// Page height in mm, with `--sheet custom`.
    #[arg(long, requires = "sheet", value_name = "MM")]
    page_height: Option<f64>,
    /// Label rows per sheet (default: as many as fit).
    #[arg(long, requires = "sheet")]
    rows: Option<u32>,
    /// Label columns per sheet (default: as many as fit).
    #[arg(long, visible_alias = "cols", requires = "sheet")]
    columns: Option<u32>,
    /// Page top to the first row, in mm (default: the grid is centred).
    #[arg(long, requires = "sheet", value_name = "MM")]
    margin_top: Option<f64>,
    /// Page left to the first column, in mm (default: the grid is centred).
    #[arg(long, requires = "sheet", value_name = "MM")]
    margin_left: Option<f64>,
    /// Space between two columns, in mm (default 0).
    #[arg(long, requires = "sheet", value_name = "MM")]
    gap_x: Option<f64>,
    /// Space between two rows, in mm (default 0).
    #[arg(long, requires = "sheet", value_name = "MM")]
    gap_y: Option<f64>,
    /// First cell to fill on the first sheet, 1-based, row by row (for a partly used sheet).
    #[arg(long, requires = "sheet", value_name = "CELL")]
    start: Option<u32>,
}

impl SheetOpts {
    /// The `sheet` of `export.pdf` these options stand for; `None` without `--sheet`.
    fn params(self) -> Option<Value> {
        let mut p = json!({ "page": self.sheet? });
        let lengths = [
            ("page_width_mm", self.page_width),
            ("page_height_mm", self.page_height),
            ("margin_top_mm", self.margin_top),
            ("margin_left_mm", self.margin_left),
            ("gap_x_mm", self.gap_x),
            ("gap_y_mm", self.gap_y),
        ];
        for (name, v) in lengths {
            if let Some(v) = v {
                p[name] = json!(v);
            }
        }
        for (name, v) in [
            ("rows", self.rows),
            ("columns", self.columns),
            ("start", self.start),
        ] {
            if let Some(v) = v {
                p[name] = json!(v);
            }
        }
        Some(p)
    }
}

/// The print options `labely print` and `labely watch` share.
#[derive(clap::Args)]
struct JobOpts {
    #[arg(long, default_value_t = 1)]
    copies: u16,
    #[arg(long)]
    density: Option<u8>,
    /// Column holding each record's copy count.
    #[arg(long)]
    copies_column: Option<String>,
    /// Move the print right (positive) or left, in mm (−10 to 10).
    #[arg(long, allow_hyphen_values = true)]
    offset_x: Option<f32>,
    /// Move the print down (positive) or up, in mm (−10 to 10).
    #[arg(long, allow_hyphen_values = true)]
    offset_y: Option<f32>,
    /// Mirror the print left to right (transparent or iron-on media).
    #[arg(long)]
    mirror: bool,
    /// Turn the print 180° for the other output direction.
    #[arg(long)]
    rotate_180: bool,
    /// Print 16 gray levels instead of dithered dots (B1 Pro, B2 Pro, B21 Pro).
    #[arg(long)]
    grayscale: bool,
    /// Cut after each label, on a printer with a cutter; `labely models` lists the cuts.
    #[arg(long, value_parser = ["none", "partial", "full", "half"])]
    cut: Option<String>,
    /// Value of a variable for this run only, as `name=value` (repeatable). The
    /// document is not changed.
    #[arg(long = "var", value_name = "NAME=VALUE", value_parser = parse_var)]
    vars: Vec<(String, String)>,
}

impl JobOpts {
    /// The `print.submit` params these options stand for.
    fn params(self) -> Value {
        let mut p = json!({
            "copies": self.copies,
            "variables": job_variables(self.vars),
        });
        if let Some(d) = self.density {
            p["density"] = json!(d);
        }
        if let Some(c) = self.copies_column {
            p["copies_column"] = json!(c);
        }
        if let Some(x) = self.offset_x {
            p["offset_x_mm"] = json!(x);
        }
        if let Some(y) = self.offset_y {
            p["offset_y_mm"] = json!(y);
        }
        if self.mirror {
            p["mirror"] = json!(true);
        }
        if self.rotate_180 {
            p["rotate_180"] = json!(true);
        }
        if self.grayscale {
            p["grayscale"] = json!(true);
        }
        if let Some(cut) = self.cut {
            p["cut"] = json!(cut);
        }
        p
    }
}

/// Parse a `--var name=value`; the value may be empty and may contain `=`.
fn parse_var(s: &str) -> Result<(String, String), String> {
    match s.split_once('=') {
        Some((name, value)) if !name.trim().is_empty() => {
            Ok((name.trim().to_owned(), value.to_owned()))
        }
        _ => Err("expected NAME=VALUE".to_owned()),
    }
}

/// The `variables` param of a print or export from the `--var` flags; a later flag wins.
fn job_variables(vars: Vec<(String, String)>) -> Value {
    Value::Object(vars.into_iter().map(|(n, v)| (n, Value::from(v))).collect())
}

struct Ctx {
    session: Session,
    json: bool,
    i18n: labely_i18n::I18n,
}

impl Ctx {
    /// Run a command; return its result or fail with the envelope's error.
    fn exec(&mut self, id: &str, params: Value) -> Result<Value> {
        let env = serde_json::to_value(self.session.execute(id, params))?;
        if env["ok"].as_bool() == Some(true) {
            Ok(env)
        } else {
            let e = &env["error"];
            let code = e["code"].as_str().unwrap_or("internal");
            let mut msg = format!(
                "{} [{code}] ({id}): {}",
                self.i18n.error_title(code),
                e["message"].as_str().unwrap_or("")
            );
            if let Some(h) = e["hint"].as_str() {
                msg.push_str(&format!("\n{}: {h}", self.i18n.t("cli-hint")));
            }
            if self.json {
                println!("{}", serde_json::to_string_pretty(&env)?);
            }
            bail!(msg)
        }
    }

    fn open(&mut self, file: &Path) -> Result<()> {
        self.exec("doc.open", json!({ "path": file }))
            .with_context(|| format!("opening {}", file.display()))?;
        Ok(())
    }

    /// Attach a CSV, spreadsheet or vCard file (by extension) as the document's data. `-`
    /// reads CSV from stdin and passes it inline, so no file path is checked.
    fn attach(&mut self, path: &Path) -> Result<()> {
        if path == Path::new("-") {
            let mut text = String::new();
            std::io::stdin()
                .read_to_string(&mut text)
                .context("reading CSV from stdin")?;
            self.exec("data.attach_csv", json!({ "text": text }))
                .context("attaching CSV from stdin")?;
            return Ok(());
        }
        let id = watch::attach_command(path);
        self.exec(id, json!({ "path": path }))
            .with_context(|| format!("attaching {}", path.display()))?;
        Ok(())
    }

    fn show(&self, env: &Value) -> Result<()> {
        if self.json {
            println!("{}", serde_json::to_string_pretty(env)?);
        } else {
            let r = env.get("result").unwrap_or(env);
            println!("{}", serde_json::to_string_pretty(r)?);
            for w in env["warnings"].as_array().into_iter().flatten() {
                eprintln!(
                    "{}: {}",
                    self.i18n.t("cli-warning"),
                    w.as_str().map_or_else(|| w.to_string(), str::to_owned)
                );
            }
        }
        Ok(())
    }
}

fn run(cli: Cli) -> Result<()> {
    let mut session = Session::new(labely_printers::default_services());
    session.set_template_dir(Some(labely_mcp::connection::data_dir().join("templates")));
    session.set_history_dir(Some(labely_mcp::connection::data_dir().join("history")));
    session.set_paper_file(Some(labely_mcp::connection::data_dir().join("papers.json")));
    let mut ctx = Ctx {
        session,
        json: cli.json,
        i18n: labely_i18n::I18n::new(labely_i18n::Lang::detect()),
    };
    match cli.cmd {
        Cmd::Commands => {
            let env = ctx.exec("command.list", json!({}))?;
            if ctx.json {
                ctx.show(&env)?;
            } else {
                for c in env["result"]["commands"].as_array().into_iter().flatten() {
                    println!(
                        "{:<24} {}",
                        c["id"].as_str().unwrap_or(""),
                        c["description"]
                            .as_str()
                            .or(c["label"].as_str())
                            .unwrap_or("")
                    );
                }
            }
        }
        Cmd::Run {
            file,
            cmd,
            params,
            script,
            save,
            journal,
        } => {
            if let Some(f) = &file {
                ctx.open(f)?;
            }
            let env = if let Some(script) = script {
                let steps: Value = serde_json::from_slice(&std::fs::read(&script)?)
                    .with_context(|| format!("parsing {}", script.display()))?;
                ctx.exec("command.batch", json!({ "steps": steps }))?
            } else if let Some(id) = cmd {
                let p: Value =
                    serde_json::from_str(&params).context("--params is not valid JSON")?;
                ctx.exec(&id, p)?
            } else {
                bail!("give --cmd <id> or --script <file>")
            };
            ctx.show(&env)?;
            if let Some(target) = save {
                let path = target
                    .or(file)
                    .context("--save needs a path when no FILE is open")?;
                ctx.exec("doc.save", json!({ "path": path }))?;
            }
            if let Some(out) = journal {
                let env = ctx.exec("history.journal", json!({}))?;
                let entries = &env["result"]["entries"];
                std::fs::write(&out, serde_json::to_vec_pretty(entries)?)
                    .with_context(|| format!("writing {}", out.display()))?;
            }
        }
        Cmd::Mcp {
            headless,
            connect,
            allow_print,
            roots,
            connection,
        } => mcp(headless, connect, allow_print, roots, connection)?,
        Cmd::Render {
            file,
            output,
            dpi,
            record,
            data,
        } => {
            ctx.open(&file)?;
            if let Some(d) = &data {
                ctx.attach(d)?;
            }
            let mut p = json!({});
            if let Some(d) = dpi {
                p["dpi"] = json!(d);
            }
            if let Some(r) = record {
                p["record"] = json!(r);
            }
            let env = ctx.exec("render.preview", p)?;
            let r = &env["result"];
            let png = base64::engine::general_purpose::STANDARD.decode(
                r["png_base64"]
                    .as_str()
                    .context("render.preview returned no PNG")?,
            )?;
            std::fs::write(&output, png)?;
            if ctx.json {
                println!(
                    "{}",
                    json!({ "ok": true, "output": output, "width_dots": r["width_dots"], "height_dots": r["height_dots"], "dpi": r["dpi"] })
                );
            } else {
                eprintln!(
                    "wrote {} ({}×{} dots at {} dpi)",
                    output.display(),
                    r["width_dots"],
                    r["height_dots"],
                    r["dpi"]
                );
            }
        }
        Cmd::Export {
            file,
            output,
            dpi,
            data,
            records,
            count,
            vars,
            sheet,
        } => {
            ctx.open(&file)?;
            if let Some(d) = &data {
                ctx.attach(d)?;
            }
            let pdf = output
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("pdf"));
            let mut p = json!({ "path": output, "variables": job_variables(vars) });
            if let Some(d) = dpi {
                p["dpi"] = json!(d);
            }
            let sheet = sheet.params();
            if sheet.is_some() && !pdf {
                bail!("--sheet is for PDF export; give a .pdf file in --output");
            }
            if !pdf && count.is_some_and(|c| c != 1) {
                bail!("a PNG holds one label; for --count give a .pdf file in --output");
            }
            if pdf {
                if let Some(s) = sheet {
                    p["sheet"] = s;
                }
                if let Some(r) = records {
                    p["records"] = json!(r);
                }
                if let Some(c) = count {
                    p["count"] = json!(c);
                }
            } else if let Some(r) = records {
                let r: usize = r
                    .trim()
                    .parse()
                    .context("PNG export takes one record number in --records")?;
                p["record"] = json!(r);
            }
            let env = ctx.exec(if pdf { "export.pdf" } else { "export.png" }, p)?;
            ctx.show(&env)?;
        }
        Cmd::Share { file, qr } => {
            ctx.open(&file)?;
            let env = ctx.exec("doc.share_link", json!({ "qr_png": qr.is_some() }))?;
            let r = &env["result"];
            let Some(url) = r["url"].as_str() else {
                bail!(
                    "{} is too large for a link ({} bytes, at most {}); share the file instead",
                    file.display(),
                    r["bytes"],
                    r["link_limit"]
                );
            };
            if let Some(out) = &qr {
                let Some(b64) = r["qr_png_base64"].as_str() else {
                    bail!(
                        "the link is too long for a QR code ({} bytes, at most {}); share the link or the file",
                        r["bytes"],
                        r["qr_limit"]
                    );
                };
                let png = base64::engine::general_purpose::STANDARD.decode(b64)?;
                std::fs::write(out, png).with_context(|| format!("writing {}", out.display()))?;
            }
            if ctx.json {
                ctx.show(&env)?;
            } else {
                println!("{url}");
            }
        }
        Cmd::OpenLink { url, output } => {
            let url = if url == "-" {
                let mut text = String::new();
                std::io::stdin()
                    .read_to_string(&mut text)
                    .context("reading the link from stdin")?;
                text
            } else {
                url
            };
            ctx.exec("doc.open_link", json!({ "url": url.trim() }))?;
            let env = ctx.exec("doc.save", json!({ "path": output }))?;
            ctx.show(&env)?;
        }
        Cmd::Check { file, dpi } => {
            ctx.open(&file)?;
            let mut p = json!({});
            if let Some(d) = dpi {
                p["dpi"] = json!(d);
            }
            let env = ctx.exec("doc.check", p)?;
            ctx.show(&env)?;
        }
        Cmd::Print {
            file,
            printer,
            data,
            records,
            count,
            job,
        } => {
            ctx.open(&file)?;
            if let Some(d) = &data {
                ctx.attach(d)?;
            }
            ctx.exec("device.connect", json!({ "address": printer }))?;
            let mut p = job.params();
            p["address"] = json!(printer);
            if let Some(r) = records {
                p["records"] = json!(r);
            }
            if let Some(c) = count {
                p["count"] = json!(c);
            }
            let env = ctx.exec("print.submit", p)?;
            ctx.show(&env)?;
        }
        Cmd::Watch {
            dir,
            template,
            printer,
            once,
            interval_ms,
            settle_ms,
            job,
        } => {
            let opts = watch::Options {
                dir,
                template,
                printer,
                print: job.params(),
                once,
                interval: std::time::Duration::from_millis(interval_ms),
                settle: std::time::Duration::from_millis(settle_ms),
                json: ctx.json,
            };
            watch::run(&opts, &ctx.i18n, ctx.session.services().clone())?;
        }
        Cmd::Status { printer } => {
            ctx.exec("device.connect", json!({ "address": printer }))?;
            let env = ctx.exec("device.status", json!({ "address": printer }))?;
            ctx.show(&env)?;
        }
        Cmd::Devices { timeout_ms } => {
            let env = ctx.exec("device.scan", json!({ "timeout_ms": timeout_ms }))?;
            ctx.show(&env)?;
        }
        Cmd::Models if ctx.json => {
            let env = ctx.exec("device.models", json!({}))?;
            ctx.show(&env)?;
        }
        Cmd::Models => {
            for m in labely_printers::Hub::new().registry().models() {
                let cuts: Vec<&str> = m.cut.iter().map(|c| c.as_str()).collect();
                let cut = if cuts.is_empty() {
                    String::new()
                } else {
                    format!("  cut: {}", cuts.join(","))
                };
                println!(
                    "{:<24} {:<12} {} dpi  {} dots  {}{cut}",
                    m.id, m.name, m.dpi, m.head_dots, m.task
                );
            }
        }
    }
    Ok(())
}

fn mcp(
    headless: bool,
    connect: bool,
    allow_print: bool,
    roots: Vec<PathBuf>,
    connection: Option<PathBuf>,
) -> Result<()> {
    use labely_mcp::{LabelyMcp, LocalExecutor, connection as conn};
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    rt.block_on(async move {
        if !headless {
            let path = connection.unwrap_or_else(conn::default_path);
            match conn::read(&path)? {
                Some(info) => match labely_mcp::bridge::connect(&info).await {
                    // From here on the bridge follows the connection file: a studio that
                    // restarts is found again, and there is no headless fallback mid-session.
                    Ok(bridge) => return Ok(bridge.follow(path).serve_stdio().await?),
                    Err(e) if connect => return Err(e.into()),
                    Err(e) => {
                        let i18n = labely_i18n::I18n::new(labely_i18n::Lang::detect());
                        let err = e.to_string();
                        let text = i18n.t_args(
                            "cli-mcp-fallback",
                            &[("error", labely_i18n::Arg::Str(&err))],
                        );
                        eprintln!("labely mcp: {text}");
                    }
                },
                None if connect => bail!(
                    "no running studio: {} does not exist (start the studio with MCP enabled)",
                    path.display()
                ),
                None => {}
            }
        }
        let roots = if roots.is_empty() {
            vec![std::env::current_dir()?]
        } else {
            roots
        };
        let mut policy = labely_core::Policy::agent(roots, vec![conn::data_dir()]);
        policy.allow_print = allow_print;
        let mut session = Session::with_policy(labely_printers::default_services(), policy);
        session.set_template_dir(Some(conn::data_dir().join("templates")));
        session.set_history_dir(Some(conn::data_dir().join("history")));
        session.set_paper_file(Some(conn::data_dir().join("papers.json")));
        let server = LabelyMcp::new(std::sync::Arc::new(LocalExecutor::new(session)));
        labely_mcp::serve_stdio(server).await?;
        Ok(())
    })
}

fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_env("LABELY_LOG"))
        .with_writer(std::io::stderr)
        .init();
    match run(Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e:#}");
            ExitCode::FAILURE
        }
    }
}
