//! Autosave and crash recovery (ADR-0046).

use egui::{Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use labely_studio::{LabelyApp, StudioOptions};
use serde_json::json;

use crate::common::{add_rect, close_window, harness, new_doc, options};

/// Options whose recovery copies go to `dir`, as several runs of one installed studio.
fn recovery_options(dir: &std::path::Path) -> StudioOptions {
    StudioOptions {
        recovery_dir: Some(dir.to_owned()),
        ..options()
    }
}

/// Every file under the recovery directory `root` with the extension `ext`.
fn recovery_files(root: &std::path::Path, ext: &str) -> Vec<std::path::PathBuf> {
    let mut files = Vec::new();
    for session in std::fs::read_dir(root).into_iter().flatten().flatten() {
        for f in std::fs::read_dir(session.path())
            .into_iter()
            .flatten()
            .flatten()
        {
            if f.path().extension().is_some_and(|e| e == ext) {
                files.push(f.path());
            }
        }
    }
    files.sort();
    files
}

fn recovery_copies(root: &std::path::Path) -> Vec<std::path::PathBuf> {
    recovery_files(root, "labely-recovery")
}

/// Let the autosave delay pass and wait for the writer thread.
fn autosave_due(h: &mut Harness<'_, LabelyApp>) {
    let due = std::time::Instant::now() + labely_studio::recovery::AUTOSAVE_AFTER;
    assert_eq!(h.state_mut().autosave(due), None);
    h.state_mut().recovery.flush();
}

/// A studio with a saved and edited "Alpha" (one rectangle in its file, two open) and a
/// never-saved "Beta", both with a recovery copy. Dropping it is a crash: nothing is tidied.
fn crashed_session(
    recovery: &std::path::Path,
    alpha_file: &std::path::Path,
) -> Harness<'static, LabelyApp> {
    let mut h = harness(LabelyApp::new(None, recovery_options(recovery)));
    h.run();
    new_doc(&mut h, "Alpha");
    add_rect(&mut h);
    assert!(
        h.state_mut()
            .run("doc.save", json!({"path": alpha_file}))
            .ok
    );
    add_rect(&mut h);
    new_doc(&mut h, "Beta");
    add_rect(&mut h);
    autosave_due(&mut h);
    assert_eq!(recovery_copies(recovery).len(), 2);
    h
}

/// Issue #115: an unsaved document gets a recovery copy a few seconds after a change, in the
/// recovery directory only, and saving removes it.
#[test]
fn autosave_copies_unsaved_documents_and_save_removes_the_copy() {
    use labely_studio::recovery::AUTOSAVE_AFTER;
    let dir = tempfile::tempdir().unwrap();
    let (recovery, user) = (dir.path().join("recovery"), dir.path().join("user"));
    std::fs::create_dir(&user).unwrap();
    let mut h = harness(LabelyApp::new(None, recovery_options(&recovery)));
    h.run();
    let now = std::time::Instant::now();
    assert_eq!(h.state_mut().autosave(now), None, "nothing open");

    // An empty new document is nothing to lose: no copy, and no frame asked for.
    new_doc(&mut h, "Shelf");
    assert_eq!(h.state_mut().autosave(now + AUTOSAVE_AFTER), None);
    assert!(!recovery.exists());

    // A change is copied once the delay has passed, not before.
    add_rect(&mut h);
    let now = std::time::Instant::now();
    let wait = h.state_mut().autosave(now).expect("a copy is due");
    assert!(wait <= AUTOSAVE_AFTER, "{wait:?}");
    h.state_mut().recovery.flush();
    assert!(recovery_copies(&recovery).is_empty());
    autosave_due(&mut h);
    let copies = recovery_copies(&recovery);
    assert_eq!(copies.len(), 1);
    assert!(copies[0].starts_with(h.state().recovery.dir()));
    let first = std::fs::read_to_string(&copies[0]).unwrap();
    assert!(first.contains("\"name\": \"Shelf\""), "{first}");
    assert!(recovery_files(&recovery, "tmp").is_empty());
    // Up to date: the window is idle again.
    let later = std::time::Instant::now() + AUTOSAVE_AFTER * 10;
    assert_eq!(h.state_mut().autosave(later), None);

    // The next change replaces the copy.
    add_rect(&mut h);
    autosave_due(&mut h);
    assert_eq!(recovery_copies(&recovery), copies);
    assert_ne!(std::fs::read_to_string(&copies[0]).unwrap(), first);

    // Saving removes it, and nothing was written next to the user's file.
    let file = user.join("shelf.labely");
    assert!(h.state_mut().run("doc.save", json!({"path": file})).ok);
    h.run();
    h.state_mut().recovery.flush();
    assert!(recovery_copies(&recovery).is_empty());
    assert_eq!(std::fs::read_dir(&user).unwrap().count(), 1);

    // An edit of the saved document is copied with its file named in the header line.
    add_rect(&mut h);
    autosave_due(&mut h);
    let copy = std::fs::read_to_string(&recovery_copies(&recovery)[0]).unwrap();
    let header: serde_json::Value = serde_json::from_str(copy.lines().next().unwrap()).unwrap();
    assert_eq!(header["path"], json!(file));
    // Undoing back to the saved state leaves nothing to recover.
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    assert!(!h.state().session.is_dirty(None));
    h.state_mut().recovery.flush();
    assert!(recovery_copies(&recovery).is_empty());
}

/// Issue #115: closing with "Don't save" removes the copy, and so does a clean quit.
#[test]
fn discarding_and_quitting_leave_no_recovery_copy() {
    let dir = tempfile::tempdir().unwrap();
    let recovery = dir.path().join("recovery");
    let mut h = harness(LabelyApp::new(None, recovery_options(&recovery)));
    h.run();
    new_doc(&mut h, "Alpha");
    add_rect(&mut h);
    new_doc(&mut h, "Beta");
    add_rect(&mut h);
    autosave_due(&mut h);
    assert_eq!(recovery_copies(&recovery).len(), 2);

    // Beta is closed without saving: only Alpha's copy stays.
    h.key_press_modifiers(Modifiers::COMMAND, Key::W);
    h.run();
    h.get_by_label("Don’t save").click();
    h.run();
    h.state_mut().recovery.flush();
    assert_eq!(recovery_copies(&recovery).len(), 1);

    // Quit, answering "Don't save" for Alpha: the session directory goes.
    let session_dir = h.state().recovery.dir().to_owned();
    assert!(session_dir.is_dir());
    assert!(close_window(&mut h));
    h.get_by_label("Don’t save").click();
    h.run();
    assert!(h.state().ui.quit.as_ref().is_some_and(|q| q.confirmed));
    assert!(!session_dir.exists());
    assert_eq!(std::fs::read_dir(&recovery).unwrap().count(), 0);
    // Frames after the quit write nothing.
    autosave_due(&mut h);
    assert_eq!(std::fs::read_dir(&recovery).unwrap().count(), 0);
    drop(h);

    // The next start has nothing to offer.
    let mut h = harness(LabelyApp::new(None, recovery_options(&recovery)));
    h.run();
    assert_eq!(h.state().ui.dialog, None);
    assert!(h.state().recovery.found().is_empty());
}

/// Issue #115: after a crash the next start offers the copies; restored documents are
/// unsaved, keep their name and file, and the file is untouched until the user saves.
#[test]
fn crash_recovery_restores_unsaved_documents() {
    use labely_studio::app::Dialog;
    let dir = tempfile::tempdir().unwrap();
    let (recovery, alpha_file) = (dir.path().join("recovery"), dir.path().join("alpha.labely"));
    let crashed = crashed_session(&recovery, &alpha_file);
    let on_disk = std::fs::read_to_string(&alpha_file).unwrap();

    // A second studio started while the first still runs leaves its copies alone.
    let mut other = harness(LabelyApp::new(None, recovery_options(&recovery)));
    other.run();
    assert!(other.state().recovery.found().is_empty());
    assert_eq!(other.state().ui.dialog, None);
    drop(other);
    assert_eq!(recovery_copies(&recovery).len(), 2);

    // The crash: the first studio goes away without tidying up.
    let old_dir = crashed.state().recovery.dir().to_owned();
    drop(crashed);
    assert_eq!(recovery_copies(&recovery).len(), 2);

    let mut h = harness(LabelyApp::new(None, recovery_options(&recovery)));
    h.run();
    assert_eq!(h.state().ui.dialog, Some(Dialog::Recover));
    assert_eq!(h.state().session.doc_ids().count(), 0);
    assert!(h.query_by_label("Restore unsaved documents?").is_some());
    assert!(h.query_by_label("Alpha").is_some());
    assert!(h.query_by_label("Beta").is_some());
    assert!(
        h.query_by_label(&alpha_file.display().to_string())
            .is_some()
    );
    // While the offer is open, a third studio does not get the same copies.
    let third = LabelyApp::new(None, recovery_options(&recovery));
    assert!(third.recovery.found().is_empty());
    drop(third);

    h.get_by_label("Restore").click();
    h.run();
    assert_eq!(h.state().ui.dialog, None);
    let docs = labely_core::commands::doc::open_docs(&h.state().session);
    let seen: Vec<_> = docs
        .iter()
        .map(|d| (d.name.as_str(), d.path.clone(), d.dirty))
        .collect();
    assert_eq!(
        seen,
        [
            ("Alpha", Some(alpha_file.display().to_string()), true),
            ("Beta", None, true)
        ]
    );
    let alpha = docs[0].doc_id.clone();
    let rects = |h: &Harness<'_, LabelyApp>, id: &str| {
        h.state().session.doc(Some(id)).unwrap().elements().count()
    };
    assert_eq!(rects(&h, &alpha), 2, "the unsaved edit is back");
    assert!(h.state().editing(), "a restored document is in front");
    // The user's file is as it was saved; the copies moved to this studio.
    assert_eq!(std::fs::read_to_string(&alpha_file).unwrap(), on_disk);
    assert!(!old_dir.exists());
    let copies = recovery_copies(&recovery);
    assert_eq!(copies.len(), 2);
    assert!(
        copies
            .iter()
            .all(|c| c.starts_with(h.state().recovery.dir()))
    );
    // They are up to date: nothing is due.
    let later = std::time::Instant::now() + labely_studio::recovery::AUTOSAVE_AFTER * 10;
    assert_eq!(h.state_mut().autosave(later), None);

    // Save writes the restored document to its file and removes its copy.
    h.state_mut().activate(&alpha);
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::S);
    h.run();
    assert!(!h.state().session.is_dirty(Some(&alpha)));
    assert_ne!(std::fs::read_to_string(&alpha_file).unwrap(), on_disk);
    h.state_mut().recovery.flush();
    assert_eq!(recovery_copies(&recovery).len(), 1);
}

/// Issue #115: "Discard" at start-up deletes the copies of the crashed studio.
#[test]
fn crash_recovery_discard_deletes_the_copies() {
    let dir = tempfile::tempdir().unwrap();
    let (recovery, alpha_file) = (dir.path().join("recovery"), dir.path().join("alpha.labely"));
    drop(crashed_session(&recovery, &alpha_file));
    let on_disk = std::fs::read_to_string(&alpha_file).unwrap();

    // Quitting with the question unanswered keeps the copies for the next start.
    let mut h = harness(LabelyApp::new(None, recovery_options(&recovery)));
    h.run();
    assert!(h.query_by_label("Restore unsaved documents?").is_some());
    close_window(&mut h);
    assert!(h.state().ui.quit.as_ref().is_some_and(|q| q.confirmed));
    drop(h);
    assert_eq!(recovery_copies(&recovery).len(), 2);

    let mut h = harness(LabelyApp::new(None, recovery_options(&recovery)));
    h.run();
    h.get_by_label("Discard").click();
    h.run();
    assert_eq!(h.state().ui.dialog, None);
    assert_eq!(h.state().session.doc_ids().count(), 0);
    assert_eq!(std::fs::read_dir(&recovery).unwrap().count(), 0);
    assert_eq!(std::fs::read_to_string(&alpha_file).unwrap(), on_disk);
}

/// Issue #115: a recovery copy that does not read or validate is skipped with a message;
/// the start-up goes on and the readable copies are still offered.
#[test]
fn unreadable_recovery_copy_is_skipped() {
    let dir = tempfile::tempdir().unwrap();
    let (recovery, alpha_file) = (dir.path().join("recovery"), dir.path().join("alpha.labely"));
    drop(crashed_session(&recovery, &alpha_file));
    let copies = recovery_copies(&recovery);
    // Alpha's copy is cut off in the middle; Beta's gets a label no command would accept.
    let alpha = std::fs::read_to_string(&copies[0]).unwrap();
    std::fs::write(&copies[0], &alpha[..alpha.len() / 2]).unwrap();
    let beta = std::fs::read_to_string(&copies[1]).unwrap();
    assert!(beta.contains("\"width_mm\": 40.0"), "{beta}");
    std::fs::write(
        &copies[1],
        beta.replacen("\"width_mm\": 40.0", "\"width_mm\": -1.0", 1),
    )
    .unwrap();
    // And a session directory holding only rubbish.
    let junk = recovery.join("junk");
    std::fs::create_dir(&junk).unwrap();
    std::fs::write(junk.join("lock"), "").unwrap();
    std::fs::write(junk.join("doc1.labely-recovery"), [0xff, 0x00, 0x7b]).unwrap();

    let mut h = harness(LabelyApp::new(None, recovery_options(&recovery)));
    h.run();
    assert_eq!(h.state().ui.dialog, None, "nothing readable to offer");
    assert!(h.state().recovery.found().is_empty());
    assert_eq!(h.state().session.doc_ids().count(), 0);
    let status = h.state().ui.status.clone().expect("a message");
    assert!(status.error);
    assert!(status.text.contains("could not be read"), "{}", status.text);
    let named = copies[0].with_extension("unreadable").display().to_string();
    assert!(status.text.contains(&named), "{}", status.text);
    // Kept under another name for a rescue by hand, and not reported again.
    assert!(recovery_copies(&recovery).is_empty());
    assert_eq!(recovery_files(&recovery, "unreadable").len(), 3);
    drop(h);
    let app = LabelyApp::new(None, recovery_options(&recovery));
    assert!(app.ui.status.is_none());
    assert!(app.recovery.found().is_empty());
}

/// Issue #274: a never-saved label without elements can still hold work.
#[test]
fn an_emptied_or_data_only_label_is_worth_saving() {
    let dir = tempfile::tempdir().unwrap();
    let recovery = dir.path().join("recovery");
    let mut h = harness(LabelyApp::new(None, recovery_options(&recovery)));
    h.run();
    new_doc(&mut h, "Untouched");
    let mut worth = Vec::new();
    for (name, id, params) in [
        ("Data", "data.attach_csv", json!({"text": "name\nA\n"})),
        ("Serial", "data.set_serial", json!({})),
        (
            "Variable",
            "variable.set",
            json!({"name": "lot", "value": "7"}),
        ),
    ] {
        new_doc(&mut h, name);
        let env = h.state_mut().run(id, params);
        assert!(env.ok, "{:?}", env.error);
        worth.push(h.state().session.active_doc_id().unwrap().to_owned());
    }
    new_doc(&mut h, "Emptied");
    add_rect(&mut h);
    assert!(h.state_mut().run("element.delete", json!({"ids": [1]})).ok);
    worth.push(h.state().session.active_doc_id().unwrap().to_owned());
    let app = h.state();
    let needs: Vec<_> = app
        .session
        .doc_ids()
        .filter(|id| app.needs_save(id))
        .collect();
    assert_eq!(needs, worth);
    autosave_due(&mut h);
    assert_eq!(recovery_copies(&recovery).len(), worth.len());
    drop(h);

    // Brought back after a crash there is nothing to undo, but the copies stay.
    let mut h = harness(LabelyApp::new(None, recovery_options(&recovery)));
    h.run();
    h.get_by_label("Restore").click();
    h.run();
    autosave_due(&mut h);
    assert_eq!(recovery_copies(&recovery).len(), worth.len());
}

/// Issue #274: without a session directory of its own, the studio leaves the restored copies
/// where they are and keeps them up to date there.
#[test]
fn restored_copies_stay_when_they_cannot_be_moved() {
    let dir = tempfile::tempdir().unwrap();
    let (recovery, alpha_file) = (dir.path().join("recovery"), dir.path().join("alpha.labely"));
    drop(crashed_session(&recovery, &alpha_file));
    let copies = recovery_copies(&recovery);
    let old_dir = copies[0].parent().unwrap().to_owned();

    let restore = || {
        let mut h = harness(LabelyApp::new(None, recovery_options(&recovery)));
        // A file in its place: the session directory cannot be made.
        std::fs::write(h.state().recovery.dir(), "").unwrap();
        h.run();
        h.get_by_label("Restore").click();
        h.run();
        h
    };
    let mut h = restore();
    assert_eq!(h.state().session.doc_ids().count(), 2);
    assert_eq!(recovery_copies(&recovery), copies);
    let other = LabelyApp::new(None, recovery_options(&recovery));
    assert!(other.recovery.found().is_empty(), "they are in use");
    drop(other);

    // An edit reaches the copy; saving removes it.
    let before = std::fs::read(&copies[1]).unwrap();
    add_rect(&mut h);
    autosave_due(&mut h);
    assert_ne!(std::fs::read(&copies[1]).unwrap(), before);
    let alpha = h.state().session.doc_ids().next().unwrap().to_owned();
    assert!(h.state_mut().run("doc.save", json!({"doc_id": alpha})).ok);
    h.run();
    h.state_mut().recovery.flush();
    assert_eq!(recovery_copies(&recovery), copies[1..]);

    // After another crash it is offered again, and a clean quit tidies up.
    drop(h);
    let mut h = restore();
    assert_eq!(h.state().session.doc(None).unwrap().elements().count(), 2);
    assert!(close_window(&mut h));
    h.get_by_label("Don’t save").click();
    h.run();
    assert!(h.state().ui.quit.as_ref().is_some_and(|q| q.confirmed));
    assert!(!old_dir.exists());
}
