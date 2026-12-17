//! `labely watch`: a folder of data files printed with a template (issue #215, ADR-0051).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant, SystemTime};

use serde_json::Value;

const TEMPLATE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../core/templates/name-badge.labely"
);
const XLSX: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../core/tests/fixtures/items.xlsx"
);

fn path_str(p: &Path) -> &str {
    p.to_str().expect("UTF-8 temp path")
}

/// A watch folder, a template beside it and a fake printer's spool directory.
struct Fixture {
    _root: tempfile::TempDir,
    inbox: PathBuf,
    template: PathBuf,
    spool: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let root = tempfile::tempdir().expect("tempdir");
        let inbox = root.path().join("inbox");
        let spool = root.path().join("spool");
        let templates = root.path().join("templates");
        for d in [&inbox, &spool, &templates] {
            std::fs::create_dir(d).expect("mkdir");
        }
        // The name badge with its name bound to the `name` column, and its second line to
        // the `team` variable.
        let text = std::fs::read_to_string(TEMPLATE)
            .expect("template")
            .replace("\"Alex Example\"", "\"{{name}}\"")
            .replace("\"Team · Role\"", "\"{{team}}\"");
        assert!(text.contains("{{name}}") && text.contains("{{team}}"));
        let mut doc: Value = serde_json::from_str(&text).expect("template JSON");
        doc["variables"] = serde_json::json!({"team": "Team"});
        let template = templates.join("badge.labely");
        std::fs::write(&template, serde_json::to_string_pretty(&doc).expect("JSON"))
            .expect("write");
        Self {
            _root: root,
            inbox,
            template,
            spool,
        }
    }

    fn fake(&self) -> String {
        format!("fake:{}", path_str(&self.spool))
    }

    fn command(&self, printer: &str, extra: &[&str]) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_labely"));
        c.args(["--json", "watch", path_str(&self.inbox)])
            .args(["--template", path_str(&self.template), "-p", printer])
            .args(extra)
            .env("LABELY_DATA_DIR", self._root.path().join("data"))
            .env("LC_ALL", "en_US.UTF-8")
            .env("LANG", "en_US.UTF-8")
            .stdin(Stdio::null());
        c
    }

    /// `labely --json watch INBOX … --once` with no settle time unless `extra` gives one.
    fn once(&self, printer: &str, extra: &[&str]) -> Run {
        let mut args = vec!["--once"];
        if !extra.contains(&"--settle-ms") {
            args.extend(["--settle-ms", "0"]);
        }
        args.extend(extra);
        Run::of(self.command(printer, &args).output().expect("run labely"))
    }

    fn drop_file(&self, name: &str, content: &str) -> PathBuf {
        let p = self.inbox.join(name);
        std::fs::write(&p, content).expect("write data file");
        p
    }

    fn names(&self, sub: &str) -> Vec<String> {
        let dir = if sub.is_empty() {
            self.inbox.clone()
        } else {
            self.inbox.join(sub)
        };
        // A subfolder the watcher has not made yet holds nothing.
        let Ok(entries) = std::fs::read_dir(dir) else {
            return Vec::new();
        };
        let mut names: Vec<String> = entries
            .map(|e| e.expect("entry"))
            .filter(|e| e.file_type().expect("type").is_file())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            // The watcher's lock file stays in the folder.
            .filter(|name| name != ".labely-watch.lock")
            .collect();
        names.sort();
        names
    }

    /// Every page the fake printer wrote, by job, in order.
    fn pages(&self) -> Vec<Vec<u8>> {
        let mut jobs: Vec<PathBuf> = std::fs::read_dir(&self.spool)
            .expect("spool")
            .map(|e| e.expect("entry").path())
            .filter(|p| p.is_dir())
            .collect();
        jobs.sort();
        let mut out = Vec::new();
        for job in jobs {
            let mut pages: Vec<PathBuf> = std::fs::read_dir(job)
                .expect("job")
                .map(|e| e.expect("entry").path())
                .filter(|p| p.extension().is_some_and(|x| x == "png"))
                .collect();
            pages.sort();
            out.extend(pages.iter().map(|p| std::fs::read(p).expect("page")));
        }
        out
    }
}

/// A finished run: its exit state and the JSON lines it wrote.
struct Run {
    ok: bool,
    lines: Vec<Value>,
    stderr: String,
}

impl Run {
    fn of(out: Output) -> Self {
        let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
        let lines = String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(|l| serde_json::from_str(l).unwrap_or_else(|e| panic!("`{l}`: {e}\n{stderr}")))
            .collect();
        Self {
            ok: out.status.success(),
            lines,
            stderr,
        }
    }

    fn file(&self, name: &str) -> &Value {
        self.lines
            .iter()
            .find(|l| l["file"] == name)
            .unwrap_or_else(|| panic!("no line for {name}: {:?}\n{}", self.lines, self.stderr))
    }

    fn summary(&self) -> &Value {
        &self.lines.last().expect("a summary line")["summary"]
    }
}

fn rel(sub: &str, name: &str) -> String {
    Path::new(sub).join(name).display().to_string()
}

/// Give `path` a modification time `age` in the past.
fn age(path: &Path, age: Duration) {
    let f = std::fs::OpenOptions::new()
        .write(true)
        .open(path)
        .expect("open");
    f.set_modified(SystemTime::now() - age).expect("set mtime");
}

#[test]
fn once_prints_what_is_there_and_files_it_away() {
    let fx = Fixture::new();
    let csv = "name\nAda\nBob\n";
    fx.drop_file("b-names.csv", csv);
    fx.drop_file("c-names.tsv", "name\tteam\nCy\tQA\n");
    std::fs::copy(XLSX, fx.inbox.join("a-items.xlsx")).expect("copy xlsx");
    // Not data files: left alone.
    fx.drop_file("notes.txt", "hello");
    fx.drop_file(".hidden.csv", csv);
    fx.drop_file("names.csv.part", csv);
    fx.drop_file("~$a-items.xlsx", "lock");
    // A folder is not looked into, whatever its name.
    std::fs::create_dir(fx.inbox.join("sub.csv")).expect("mkdir");
    std::fs::write(fx.inbox.join("sub.csv").join("deep.csv"), csv).expect("write");

    let run = fx.once(&fx.fake(), &[]);
    assert!(run.ok, "{}", run.stderr);
    for name in ["a-items.xlsx", "b-names.csv", "c-names.tsv"] {
        let line = run.file(name);
        assert_eq!(line["ok"], true, "{line}");
        assert_eq!(line["moved_to"], rel("done", name), "{line}");
        assert_eq!(line["result"]["state"], "done", "{line}");
    }
    assert_eq!(run.file("b-names.csv")["result"]["labels"], 2);
    assert_eq!(run.file("c-names.tsv")["result"]["labels"], 1);
    assert_eq!(
        run.summary(),
        &serde_json::json!({"printed": 3, "failed": 0, "waiting": 0})
    );
    assert_eq!(
        fx.names("done"),
        ["a-items.xlsx", "b-names.csv", "c-names.tsv"]
    );
    assert_eq!(
        std::fs::read_to_string(fx.inbox.join("done").join("b-names.csv")).expect("read"),
        csv,
        "the file is moved, not rewritten"
    );
    assert!(fx.names("failed").is_empty());
    assert!(fx.names("processing").is_empty());
    assert_eq!(
        fx.names(""),
        [
            ".hidden.csv",
            "names.csv.part",
            "notes.txt",
            "~$a-items.xlsx"
        ]
    );
    assert!(fx.inbox.join("sub.csv").join("deep.csv").is_file());
    let xlsx_rows = run.file("a-items.xlsx")["result"]["labels"]
        .as_u64()
        .expect("labels") as usize;
    assert_eq!(fx.pages().len(), xlsx_rows + 3);

    // A second run finds nothing: no file is printed twice, and `done` is not watched.
    let again = fx.once(&fx.fake(), &[]);
    assert!(again.ok, "{}", again.stderr);
    assert_eq!(
        again.summary(),
        &serde_json::json!({"printed": 0, "failed": 0, "waiting": 0})
    );
    assert_eq!(fx.pages().len(), xlsx_rows + 3);
}

#[test]
fn a_file_that_is_still_being_written_is_left_alone() {
    let fx = Fixture::new();
    // Written a moment ago: its writer may not be done.
    fx.drop_file("fresh.csv", "name\nAda\n");
    // Created, content still to come.
    age(&fx.drop_file("empty.csv", ""), Duration::from_secs(3600));
    // Unchanged for an hour.
    age(
        &fx.drop_file("old.csv", "name\nBob\n"),
        Duration::from_secs(3600),
    );

    let run = fx.once("sim:", &["--settle-ms", "600000"]);
    assert!(run.ok, "{}", run.stderr);
    assert_eq!(run.file("old.csv")["ok"], true);
    assert_eq!(run.file("fresh.csv")["waiting"], true);
    assert_eq!(run.file("empty.csv")["waiting"], true);
    assert_eq!(
        run.summary(),
        &serde_json::json!({"printed": 1, "failed": 0, "waiting": 2})
    );
    assert_eq!(fx.names(""), ["empty.csv", "fresh.csv"]);
    assert_eq!(fx.names("done"), ["old.csv"]);

    // Once it has settled it is printed.
    age(&fx.inbox.join("fresh.csv"), Duration::from_secs(3600));
    let run = fx.once("sim:", &["--settle-ms", "600000"]);
    assert!(run.ok, "{}", run.stderr);
    assert_eq!(fx.names("done"), ["fresh.csv", "old.csv"]);
    assert_eq!(fx.names(""), ["empty.csv"]);
}

#[test]
fn a_bad_file_goes_to_failed_and_the_rest_still_prints() {
    let fx = Fixture::new();
    fx.drop_file("a-broken.xlsx", "this is not a spreadsheet");
    fx.drop_file("b-good.csv", "name\nAda\n");
    fx.drop_file("c-binary.csv", "name\n\u{0}\u{1}");
    std::fs::write(fx.inbox.join("c-binary.csv"), [0xff, 0xfe, 0x00, 0xff]).expect("write");
    fx.drop_file("d-good.csv", "name\nBob\n");

    let run = fx.once(&fx.fake(), &[]);
    assert!(!run.ok, "a failed file makes the run fail");
    assert!(run.stderr.contains("a-broken.xlsx"), "{}", run.stderr);
    let broken = run.file("a-broken.xlsx");
    assert_eq!(broken["ok"], false, "{broken}");
    assert_eq!(broken["moved_to"], rel("failed", "a-broken.xlsx"));
    assert_eq!(broken["command"], "data.attach_xlsx", "{broken}");
    assert_eq!(broken["error"]["code"], "bad_params", "{broken}");
    assert_eq!(run.file("b-good.csv")["ok"], true);
    assert_eq!(run.file("d-good.csv")["ok"], true);
    assert_eq!(run.summary()["printed"], 2);
    assert_eq!(run.summary()["failed"], 2);
    assert_eq!(fx.names("done"), ["b-good.csv", "d-good.csv"]);
    assert_eq!(
        fx.names("failed"),
        [
            "a-broken.xlsx",
            "a-broken.xlsx.error.txt",
            "c-binary.csv",
            "c-binary.csv.error.txt"
        ]
    );
    let note = std::fs::read_to_string(fx.inbox.join("failed").join("a-broken.xlsx.error.txt"))
        .expect("note");
    assert!(note.contains("[bad_params] (data.attach_xlsx)"), "{note}");
    assert!(fx.names("").is_empty());
    assert!(fx.names("processing").is_empty());
    assert_eq!(fx.pages().len(), 2);
    // `failed` is not watched: nothing is retried.
    let again = fx.once(&fx.fake(), &[]);
    assert!(again.ok, "{}", again.stderr);
    assert_eq!(fx.pages().len(), 2);
}

#[test]
fn a_name_taken_in_done_or_failed_is_not_overwritten() {
    let fx = Fixture::new();
    for round in 1..=3 {
        fx.drop_file("orders.csv", &format!("name\nRound {round}\n"));
        fx.drop_file("bad.xlsx", &format!("broken {round}"));
        let run = fx.once("sim:", &[]);
        assert!(!run.ok);
        let expected = match round {
            1 => "orders.csv".to_owned(),
            n => format!("orders-{n}.csv"),
        };
        assert_eq!(run.file("orders.csv")["moved_to"], rel("done", &expected));
    }
    assert_eq!(
        fx.names("done"),
        ["orders-2.csv", "orders-3.csv", "orders.csv"]
    );
    for (name, round) in [("orders.csv", 1), ("orders-2.csv", 2), ("orders-3.csv", 3)] {
        assert_eq!(
            std::fs::read_to_string(fx.inbox.join("done").join(name)).expect("read"),
            format!("name\nRound {round}\n")
        );
    }
    assert_eq!(
        fx.names("failed"),
        [
            "bad-2.xlsx",
            "bad-2.xlsx.error.txt",
            "bad-3.xlsx",
            "bad-3.xlsx.error.txt",
            "bad.xlsx",
            "bad.xlsx.error.txt"
        ]
    );
    assert_eq!(
        std::fs::read_to_string(fx.inbox.join("failed").join("bad-3.xlsx")).expect("read"),
        "broken 3"
    );
}

#[test]
fn print_options_and_variables_reach_every_file() {
    let fx = Fixture::new();
    fx.drop_file("names.csv", "name\nAda\n");
    let run = fx.once(&fx.fake(), &["--copies", "2"]);
    assert!(run.ok, "{}", run.stderr);
    assert_eq!(run.file("names.csv")["result"]["copies"], 2);
    let plain = fx.pages();
    assert_eq!(plain.len(), 1);

    let other = Fixture::new();
    other.drop_file("names.csv", "name\nAda\n");
    let run = other.once(&other.fake(), &["--var", "team=Night shift"]);
    assert!(run.ok, "{}", run.stderr);
    assert_eq!(run.file("names.csv")["warnings"], serde_json::json!([]));
    let with_var = other.pages();
    assert_eq!(with_var.len(), 1);
    assert_ne!(with_var, plain, "the variable reached the label");
}

#[test]
fn a_file_left_in_processing_is_not_printed_again() {
    let fx = Fixture::new();
    // What a killed watcher leaves behind.
    std::fs::create_dir(fx.inbox.join("processing")).expect("mkdir");
    std::fs::write(
        fx.inbox.join("processing").join("orders.csv"),
        "name\nAda\n",
    )
    .expect("write");
    let run = fx.once(&fx.fake(), &[]);
    assert!(!run.ok);
    let line = run.file("orders.csv");
    assert_eq!(line["ok"], false, "{line}");
    assert_eq!(line["moved_to"], rel("failed", "orders.csv"));
    assert_eq!(fx.names("failed"), ["orders.csv", "orders.csv.error.txt"]);
    assert!(fx.names("processing").is_empty());
    assert!(fx.pages().is_empty());
}

#[test]
fn a_wrong_template_printer_or_folder_stops_before_any_file_is_touched() {
    let fx = Fixture::new();
    fx.drop_file("names.csv", "name\nAda\n");
    let untouched = |why: &str| {
        assert_eq!(fx.names(""), ["names.csv"], "{why}");
        assert!(fx.pages().is_empty(), "{why}");
    };

    let run = fx.once("nowhere:1", &[]);
    assert!(!run.ok);
    assert!(run.stderr.contains("device.connect"), "{}", run.stderr);
    untouched("printer");

    let out = Command::new(env!("CARGO_BIN_EXE_labely"))
        .args(["watch", path_str(&fx.inbox), "--once", "-p", "sim:"])
        .args(["--template", path_str(&fx.inbox.join("missing.labely"))])
        .output()
        .expect("run labely");
    assert!(!out.status.success());
    untouched("missing template");

    // A data file is no template.
    let out = Command::new(env!("CARGO_BIN_EXE_labely"))
        .args(["watch", path_str(&fx.inbox), "--once", "-p", "sim:"])
        .args(["--template", path_str(&fx.inbox.join("names.csv"))])
        .output()
        .expect("run labely");
    assert!(!out.status.success());
    untouched("bad template");

    let out = Command::new(env!("CARGO_BIN_EXE_labely"))
        .args(["watch", path_str(&fx.inbox.join("nope")), "--once"])
        .args(["--template", path_str(&fx.template), "-p", "sim:"])
        .output()
        .expect("run labely");
    assert!(!out.status.success());
    assert!(!fx.inbox.join("nope").exists());
    untouched("missing folder");
}

#[cfg(unix)]
#[test]
fn a_link_is_not_a_data_file() {
    let fx = Fixture::new();
    let secret = fx._root.path().join("secret.csv");
    std::fs::write(&secret, "name\nSecret\n").expect("write");
    age(&secret, Duration::from_secs(3600));
    std::os::unix::fs::symlink(&secret, fx.inbox.join("link.csv")).expect("symlink");
    let run = fx.once(&fx.fake(), &[]);
    assert!(run.ok, "{}", run.stderr);
    assert_eq!(run.summary()["printed"], 0);
    assert!(fx.pages().is_empty());
    assert!(secret.is_file());
}

#[cfg(unix)]
#[test]
fn links_in_place_of_the_watchers_own_files_are_refused() {
    use std::os::unix::fs::symlink;
    let fx = Fixture::new();
    let outside = fx._root.path().join("outside");
    std::fs::create_dir(&outside).expect("mkdir");
    std::fs::write(outside.join("mine.csv"), "name\nMine\n").expect("write");
    fx.drop_file("names.csv", "name\nAda\n");

    let plant = |name: &str, target: &Path| {
        let link = fx.inbox.join(name);
        let _ = std::fs::remove_dir(&link);
        let _ = std::fs::remove_file(&link);
        symlink(target, &link).expect("symlink");
        let run = fx.once(&fx.fake(), &[]);
        assert!(!run.ok, "{name}");
        assert!(run.stderr.contains("is a link"), "{name}: {}", run.stderr);
        assert_eq!(fx.names(""), ["names.csv"], "{name}");
        std::fs::remove_file(&link).expect("remove link");
    };
    plant(".labely-watch.lock", &outside.join("new"));
    plant(".labely-watch.lock", &outside.join("mine.csv"));
    for sub in ["processing", "done", "failed"] {
        plant(sub, &outside);
    }
    let left: Vec<_> = std::fs::read_dir(&outside)
        .expect("outside")
        .map(|e| e.expect("entry").file_name())
        .collect();
    assert_eq!(left, ["mine.csv"]);
    assert!(fx.pages().is_empty());

    let run = fx.once(&fx.fake(), &[]);
    assert!(run.ok, "{}", run.stderr);
    assert_eq!(fx.names("done"), ["names.csv"]);
}

#[test]
fn an_error_note_never_replaces_a_file() {
    let fx = Fixture::new();
    let failed = fx.inbox.join("failed");
    std::fs::create_dir(&failed).expect("mkdir");
    let mine = failed.join("bad.xlsx.error.txt");
    #[cfg(unix)]
    let target = {
        let target = fx._root.path().join("mine.txt");
        std::fs::write(&target, "mine").expect("write");
        std::os::unix::fs::symlink(&target, &mine).expect("symlink");
        target
    };
    #[cfg(not(unix))]
    let target = {
        std::fs::write(&mine, "mine").expect("write");
        mine
    };
    fx.drop_file("bad.xlsx", "broken");
    let run = fx.once("sim:", &[]);
    assert!(!run.ok);
    assert_eq!(
        run.file("bad.xlsx")["moved_to"],
        rel("failed", "bad-2.xlsx")
    );
    assert_eq!(std::fs::read_to_string(&target).expect("read"), "mine");
    let note = std::fs::read_to_string(failed.join("bad-2.xlsx.error.txt")).expect("note");
    assert!(note.contains("[bad_params]"), "{note}");
}

/// A running watcher that is killed when the test ends, however it ends.
struct Running(Option<std::process::Child>);

impl Running {
    fn child(&mut self) -> &mut std::process::Child {
        self.0.as_mut().expect("child")
    }

    fn finish(mut self) -> Output {
        self.0
            .take()
            .expect("child")
            .wait_with_output()
            .expect("wait")
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// Wait until `done()` holds, at most 60 s.
fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(60);
    while !done() {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn the_watcher_prints_files_as_they_arrive() {
    let fx = Fixture::new();
    let mut child = Running(Some(
        fx.command(&fx.fake(), &["--interval-ms", "20", "--settle-ms", "0"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn labely"),
    ));
    let lines = file_lines(&mut child);
    // It makes its folders before it looks for files.
    wait_for("the done folder", || fx.inbox.join("done").is_dir());

    // The way a careful writer does it: a temporary name, then a rename.
    let part = fx.drop_file("first.csv.part", "name\nAda\n");
    std::thread::sleep(Duration::from_millis(100));
    assert!(part.is_file(), "a .part file is left alone");
    std::fs::rename(&part, fx.inbox.join("first.csv")).expect("rename");
    wait_for("first.csv", || fx.names("done") == ["first.csv"]);

    // A bad file in between does not stop it.
    fx.drop_file("second.xlsx", "broken");
    wait_for("second.xlsx", || {
        fx.names("failed") == ["second.xlsx", "second.xlsx.error.txt"]
    });
    fx.drop_file("third.csv", "name\nBob\nCy\n");
    wait_for("third.csv", || {
        fx.names("done") == ["first.csv", "third.csv"]
    });
    assert_eq!(fx.pages().len(), 3);
    assert!(fx.names("").is_empty());
    assert!(
        child.child().try_wait().expect("try_wait").is_none(),
        "still running"
    );

    // A file is moved before its line is written, so wait for the lines themselves.
    let files: Vec<String> = (0..3)
        .map(|_| {
            let line = lines
                .recv_timeout(Duration::from_secs(60))
                .expect("a line per file");
            line["file"].as_str().expect("file").to_owned()
        })
        .collect();
    assert_eq!(files, ["first.csv", "second.xlsx", "third.csv"]);
    child.child().kill().expect("kill");
}

/// The JSON lines a running watcher writes that name a file, as they come.
fn file_lines(child: &mut Running) -> std::sync::mpsc::Receiver<Value> {
    use std::io::BufRead as _;
    let stdout = child.child().stdout.take().expect("piped stdout");
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in std::io::BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            let Ok(value) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            if value["file"].is_string() && tx.send(value).is_err() {
                break;
            }
        }
    });
    rx
}

#[test]
fn a_second_watcher_on_the_folder_is_refused() {
    let fx = Fixture::new();
    let mut first = Running(Some(
        fx.command("sim:", &["--interval-ms", "20", "--settle-ms", "0"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn labely"),
    ));
    // A printed file shows that the first watcher holds the lock and is past its own start-up
    // recovery, which would file anything it finds in `processing` under `failed`.
    fx.drop_file("warmup.csv", "name\nGrace\n");
    wait_for("the first watcher's first file", || {
        fx.names("done").contains(&"warmup.csv".to_string())
    });
    // What the first watcher has in flight.
    let in_flight = fx.inbox.join("processing").join("orders.csv");
    std::fs::write(&in_flight, "name\nAda\n").expect("write");

    let second = fx.once("sim:", &[]);
    assert!(!second.ok, "a second watcher must not start");
    assert!(
        second.stderr.contains("another watcher"),
        "{}",
        second.stderr
    );
    assert!(second.lines.is_empty(), "{:?}", second.lines);
    assert!(
        in_flight.is_file(),
        "the first watcher's file is left alone"
    );
    assert!(fx.names("failed").is_empty());

    // The lock goes with the process; the lock file that stays behind blocks nobody.
    first.child().kill().expect("kill");
    first.finish();
    assert!(fx.inbox.join(".labely-watch.lock").is_file());
    let after = fx.once("sim:", &[]);
    assert_eq!(
        after.file("orders.csv")["moved_to"],
        rel("failed", "orders.csv")
    );
    assert_eq!(after.summary()["failed"], 1);
}

#[cfg(unix)]
#[test]
fn a_file_that_cannot_be_claimed_is_reported_and_fails_the_run() {
    use std::os::unix::fs::PermissionsExt as _;
    let fx = Fixture::new();
    let processing = fx.inbox.join("processing");
    std::fs::create_dir(&processing).expect("mkdir");
    let set_mode = |mode: u32| {
        std::fs::set_permissions(&processing, std::fs::Permissions::from_mode(mode))
            .expect("chmod");
    };
    set_mode(0o555);
    if std::fs::write(processing.join("probe"), "x").is_ok() {
        // Root writes anywhere; the case cannot be made.
        set_mode(0o755);
        return;
    }
    fx.drop_file("names.csv", "name\nAda\n");
    let run = fx.once(&fx.fake(), &[]);
    set_mode(0o755);
    assert!(!run.ok, "an unclaimable file must not look like success");
    let line = run.file("names.csv");
    assert_eq!(line["ok"], false, "{line}");
    assert_eq!(line["blocked"], true, "{line}");
    assert!(run.stderr.contains("names.csv"), "{}", run.stderr);
    assert_eq!(
        run.summary(),
        &serde_json::json!({"printed": 0, "failed": 0, "waiting": 1})
    );
    assert_eq!(fx.names(""), ["names.csv"]);
    assert!(fx.pages().is_empty());
}

#[cfg(unix)]
#[test]
fn a_fake_printer_directory_behind_a_link_is_made_and_allowed() {
    let fx = Fixture::new();
    let real = fx._root.path().join("real");
    std::fs::create_dir(&real).expect("mkdir");
    let link = fx._root.path().join("link");
    std::os::unix::fs::symlink(&real, &link).expect("symlink");
    fx.drop_file("names.csv", "name\nAda\n");
    let printer = format!("fake:{}", path_str(&link.join("spool-out")));
    let run = fx.once(&printer, &[]);
    assert!(run.ok, "{}", run.stderr);
    assert_eq!(run.file("names.csv")["ok"], true);
    assert!(real.join("spool-out").join("job-0001").is_dir());
}

#[cfg(unix)]
#[test]
fn an_interrupt_stops_the_watcher_cleanly() {
    let fx = Fixture::new();
    fx.drop_file("names.csv", "name\nAda\n");
    let mut child = Running(Some(
        fx.command("sim:", &["--interval-ms", "20", "--settle-ms", "0"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn labely"),
    ));
    // The handlers are installed before the first file is taken.
    wait_for("names.csv", || fx.names("done") == ["names.csv"]);
    let killed = Command::new("kill")
        .args(["-INT", &child.child().id().to_string()])
        .status()
        .expect("kill -INT");
    assert!(killed.success());
    let run = Run::of(child.finish());
    assert!(run.ok, "an interrupt is a clean exit: {}", run.stderr);
    assert_eq!(
        run.summary(),
        &serde_json::json!({"printed": 1, "failed": 0, "waiting": 0})
    );
}
