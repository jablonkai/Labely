//! What the studio keeps per open document. A field that means something for one document
//! only belongs in [`DocView`], so it cannot show up in another tab.

use std::sync::Arc;

use labely_core::Document;
use serde_json::Value;

use crate::app::LabelyApp;
use crate::print::DocPrint;

/// View state of one open document; never part of it. Kept while the document is open; read
/// and write the active one's with [`LabelyApp::doc_view`] and [`LabelyApp::doc_view_mut`].
#[derive(Debug, Clone)]
pub struct DocView {
    /// Data record shown on the canvas, 1-based. [`LabelyApp::activate`] goes back to 1.
    pub record: usize,
    /// Record the last find landed on, offered for printing.
    pub found_record: Option<usize>,
    /// Focused table cell (row, column) in the properties panel.
    pub table_cell: (usize, usize),
    /// The inspector shows the label even with a selection; off again when another document
    /// comes to the front.
    pub inspector_label: bool,
    /// Last `doc.check` result, with the content it was run on; read it with
    /// [`LabelyApp::check_result`].
    pub check: Option<(Arc<Document>, Value)>,
    /// What the print form holds for this document.
    pub print: DocPrint,
    /// Opened for printing (ADR-0058): the operator screen shows it, with editing locked. How
    /// the document is opened, never part of it.
    pub operator: bool,
}

impl DocView {
    const fn new() -> Self {
        Self {
            record: 1,
            found_record: None,
            table_cell: (0, 0),
            inspector_label: false,
            check: None,
            print: DocPrint::new(),
            operator: false,
        }
    }
}

impl Default for DocView {
    fn default() -> Self {
        Self::new()
    }
}

impl LabelyApp {
    /// View state of the active document; that of a new one while nothing is open.
    pub fn doc_view(&self) -> &DocView {
        static NEW: DocView = DocView::new();
        self.session
            .active_doc_id()
            .and_then(|id| self.ui.docs.get(id))
            .unwrap_or(&NEW)
    }

    /// View state of the active document, to change it. While nothing is open it belongs to
    /// no document and is never read.
    pub fn doc_view_mut(&mut self) -> &mut DocView {
        let id = self.session.active_doc_id().unwrap_or_default().to_owned();
        self.ui.docs.entry(id).or_default()
    }

    /// Forget the view state of closed documents.
    pub(crate) fn drop_closed_views(&mut self) {
        let session = &self.session;
        self.ui.docs.retain(|id, _| session.doc(Some(id)).is_some());
    }
}
