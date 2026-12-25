//! Application state shared by every panel, tool and dialog.

use std::collections::HashMap;
use std::path::PathBuf;

use egui::Pos2;
use qsketch_core::{BrushSettings, ClipImage, Document, LayerId, Pt, Rgba8};

use crate::actions::{Action, Keymap};
use crate::canvas::view::CanvasView;
use crate::dialogs::Dialogs;
use crate::settings::Settings;
use crate::tools::{ToolKind, ToolOptions, ToolSession};
use crate::ui::toasts::Toasts;

pub type DocId = u64;

/// How many recently used colors the Color panel keeps.
pub const COLOR_HISTORY_LEN: usize = 20;

/// Something the user closed that Ctrl+Shift+T can bring back.
pub enum Closed {
    /// A document with all its in-memory state.
    Document(Box<DocEntry>),
    /// A panel (Layers, History, ...).
    Panel(crate::workspace::PanelKind),
}

pub struct DocEntry {
    pub id: DocId,
    pub doc: Document,
    pub view: CanvasView,
    /// Cached marching-ants outline keyed by the selection's allocation address.
    pub sel_outline: Option<(usize, Vec<[Pt; 2]>)>,
    /// Bumped whenever the composite changes, so thumbnails can refresh lazily.
    pub generation: u64,
    /// Whether the GPU texture must receive every tile this frame.
    pub needs_full_upload: bool,
    /// Layers highlighted in the Layers panel besides the active one (ids,
    /// not undoable). Only meaningful while it still contains the active
    /// layer: changing the active layer elsewhere implicitly collapses the
    /// selection back to that layer alone.
    pub selected: Vec<LayerId>,
    /// Active layer id as of the last canvas frame; a change starts a flash.
    pub flash_seen_active: Option<LayerId>,
    pub layer_flash: Option<crate::canvas::flash::LayerFlash>,
    /// Path whose format warnings (flattening, dropped features) the user
    /// has accepted, so plain Save there doesn't ask again.
    pub format_ack: Option<std::path::PathBuf>,
    /// The selection that was last cleared, for Select ▸ Reselect.
    pub last_selection: Option<std::sync::Arc<qsketch_core::Mask>>,
    /// Selection tint texture keyed by the selection's allocation address.
    pub sel_tint: Option<(usize, egui::TextureHandle, qsketch_core::IRect)>,
    /// Live collaboration over Leyline, when this document is shared.
    pub share: Option<crate::share::ShareSession>,
    /// The layer whose *mask* is the paint target (its mask thumbnail is
    /// selected in the Layers panel). Only matters while that layer is active.
    pub mask_edit: Option<LayerId>,
    /// Selected run of palette slots in the Palette panel (anchor, end),
    /// which the shading ink uses as its ramp.
    pub palette_sel: Option<(usize, usize)>,
    /// Slice selected with the Slice tool (index into `DocState::slices`).
    pub slice_sel: Option<usize>,
    /// Size of the file on disk as of the last open / save, for the status
    /// bar. `None` for a document that was never saved.
    pub file_size: Option<u64>,
    /// Where Export Image last wrote this document, for Quick Export.
    pub last_export: Option<std::path::PathBuf>,
    /// Frames selected in the Timeline as (anchor, end), inclusive and in
    /// either order; `None` = just the current frame.
    pub frame_sel: Option<(usize, usize)>,
    /// Point of the active shape layer selected with the Shape tool.
    pub shape_sel: Option<usize>,
    /// Bone tool: selected bone, animation and time.
    pub rig_ui: crate::tools::bone::RigUi,
}

impl DocEntry {
    pub fn new(id: DocId, doc: Document) -> Self {
        Self {
            id,
            doc,
            view: CanvasView::default(),
            sel_outline: None,
            generation: 1,
            needs_full_upload: true,
            selected: Vec::new(),
            format_ack: None,
            last_selection: None,
            sel_tint: None,
            share: None,
            mask_edit: None,
            palette_sel: None,
            slice_sel: None,
            flash_seen_active: None,
            layer_flash: None,
            file_size: None,
            last_export: None,
            frame_sel: None,
            shape_sel: None,
            rig_ui: Default::default(),
        }
    }

    /// Re-read the on-disk size of the document's file (after open / save).
    pub fn refresh_file_size(&mut self) {
        self.file_size = self.doc.path.as_deref().and_then(|p| std::fs::metadata(p).ok()).map(|m| m.len());
    }

    /// Ids of the selected layers (always including the active one).
    pub fn selected_ids(&self) -> Vec<LayerId> {
        let s = self.doc.state();
        let active = s.active_layer().props.id;
        if self.selected.contains(&active) {
            let mut ids: Vec<LayerId> = self.selected.iter().copied().filter(|id| s.index_of(*id).is_some()).collect();
            if !ids.contains(&active) {
                ids.push(active);
            }
            ids
        } else {
            vec![active]
        }
    }

    /// Indices of the selected layers, bottom to top.
    pub fn selected_indices(&self) -> Vec<usize> {
        let s = self.doc.state();
        let mut v: Vec<usize> = self.selected_ids().iter().filter_map(|id| s.index_of(*id)).collect();
        v.sort_unstable();
        v
    }

    /// The editable raster layers an edit should touch: every selected
    /// layer, with groups standing for their members.
    pub fn target_layers(&self) -> Vec<usize> {
        self.doc.state().raster_layers_in(&self.selected_ids())
    }

    /// Painting goes into the active layer's mask rather than its pixels.
    pub fn editing_mask(&self) -> bool {
        let s = self.doc.state();
        let l = s.active_layer();
        // An adjustment layer has no pixels of its own: its mask is always
        // what gets painted.
        (self.mask_edit == Some(l.props.id) || l.is_adjustment()) && l.mask.is_some()
    }

    /// `target_layers` as layer ids, for callers that outlive a single frame
    /// (indices shift when layers are added, deleted or reordered).
    pub fn target_layer_ids(&self) -> Vec<qsketch_core::LayerId> {
        let s = self.doc.state();
        self.target_layers().into_iter().filter_map(|i| s.layers.get(i).map(|l| l.props.id)).collect()
    }
}

/// Latest stylus information gathered from input events.
#[derive(Clone, Copy, Debug, Default)]
pub struct PenState {
    /// Pressure reported by the last pen event (None = mouse).
    pub pressure: Option<f32>,
    pub in_contact: bool,
    pub eraser: bool,
    pub tilt: [f32; 2],
    /// A tablet backend is delivering pen poses this frame.
    pub tablet_active: bool,
    /// A barrel (side) button on the stylus is currently held. The windowing
    /// layer turns every pen contact into a primary press regardless of the
    /// barrel state, so `QSketchApp::raw_input_hook` uses this to recover a
    /// right-click before egui processes the frame.
    pub barrel_held: bool,
    /// The pen tip is currently down and its press was delivered to egui as
    /// this button (after barrel remapping), so the release can be matched.
    pub tip_button: Option<egui::PointerButton>,
}

/// Why a temporary tool override is active.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TempReason {
    Space,
    /// `Q` is held: quick-rotate the view.
    QuickRotate,
    /// A color-pick chord's modifiers are held (see `MouseSettings`).
    Pick,
    /// The quick-move chord's modifiers are held, or its drag is under way
    /// (see `MouseSettings::quick_move`).
    QuickMove,
    EraserTip,
    /// Middle-button drag pans (see `MouseSettings::middle_drag_pans`).
    Middle,
}

/// The quick brush settings popup opened by right-clicking the canvas.
#[derive(Clone, Copy, Debug)]
pub struct BrushPopup {
    pub pos: Pos2,
    pub tool: ToolKind,
    /// Screen rect from the last frame, so canvas input inside it is ignored.
    pub rect: egui::Rect,
    pub just_opened: bool,
}

/// Work running on another thread (a timelapse export, say), shown with
/// its progress in the status bar and toasted when it ends.
pub struct BackgroundJob {
    pub label: String,
    pub done: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    pub total: usize,
    pub rx: std::sync::mpsc::Receiver<Result<String, String>>,
}

/// A ruler guide being dragged: a new one pulled off a ruler (`index` is
/// `None` until it is dropped on the canvas) or an existing one being moved.
#[derive(Clone, Copy, Debug)]
pub struct GuideDrag {
    pub doc: DocId,
    pub vertical: bool,
    pub index: Option<usize>,
    /// Current document coordinate along the guide's axis.
    pub pos: f32,
    /// Set while the guide is diagonal (pulled off the ruler corner, or
    /// turned with Shift).
    pub diag: Option<qsketch_core::GuideDiag>,
    /// The point a Shift-drag turns the guide around.
    pub pivot: Option<Pt>,
}

impl GuideDrag {
    pub fn guide(&self) -> qsketch_core::Guide {
        qsketch_core::Guide { vertical: self.vertical, pos: self.pos, diag: self.diag }
    }
}

/// A color pick in flight (the Eyedropper tool, or a pick chord held down).
/// The loupe follows the pointer until the button is released.
#[derive(Clone, Copy, Debug)]
pub struct PickPreview {
    pub doc: DocId,
    pub screen: egui::Pos2,
    pub doc_pos: qsketch_core::Pt,
    pub target: crate::settings::PickTarget,
    /// The color under the pointer right now.
    pub color: Rgba8,
}

pub struct AppState {
    pub docs: Vec<DocEntry>,
    pub active_doc: Option<DocId>,
    /// A canvas that was pressed or is being drawn on asks the workspace to
    /// focus its tab, so Layers / History follow the document being edited
    /// even when the press happened in a different dock leaf (a drag never
    /// counts as a click for egui_dock, which would otherwise leave the
    /// focus, and with it every panel, on the previous document).
    pub focus_doc_request: Option<DocId>,
    pub next_doc_id: DocId,

    pub tool: ToolKind,
    pub temp_tool: Option<(ToolKind, TempReason)>,
    /// Brush or Pencil, whichever was selected last: what the Brush key goes
    /// back to from any other tool.
    pub last_ink: ToolKind,
    pub session: Option<ToolSession>,
    pub session_doc: Option<DocId>,
    pub tool_opts: ToolOptions,
    /// End point of the stroke in progress (the pointer's last position).
    pub last_stroke_end: Option<(DocId, Pt)>,
    /// Shift+click line anchors, SAI style: the end of each committed stroke,
    /// keyed by the history state it produced. The anchor is the end of the
    /// newest stroke at or before the current undo position, so a cancelled
    /// (Esc) stroke never moves it and an undone line puts it back.
    pub stroke_anchors: HashMap<(DocId, u64), Pt>,
    /// Pasted pixels awaiting placement (move/scale) before commit.
    pub floating: Option<crate::tools::floating::FloatingPaste>,
    /// The last committed transform box, for lossless re-transforms.
    pub transform_memory: Option<crate::tools::floating::TransformMemory>,
    /// Text being typed/placed by the Text tool.
    pub text_edit: Option<crate::tools::text::TextEdit>,
    /// Fonts for the Text tool (loaded lazily).
    pub fonts: crate::fonts::FontLibrary,
    pub brush_popup: Option<BrushPopup>,

    pub fg: Rgba8,
    pub bg: Rgba8,
    pub swatches: Vec<Rgba8>,
    /// Most recently painted-with colors, newest first (Color panel).
    pub color_history: Vec<Rgba8>,
    /// Mirror / radial painting.
    pub symmetry: crate::tools::symmetry::Symmetry,
    /// The next canvas press sets the symmetry center.
    pub symmetry_pick_center: bool,
    pub brush: BrushSettings,
    pub pencil: BrushSettings,
    pub eraser: BrushSettings,
    pub pixel_eraser: BrushSettings,
    /// Brush used by the Selection Brush tool (paints selection, not pixels).
    pub select_brush: BrushSettings,
    pub smudge: BrushSettings,
    pub blur: BrushSettings,
    pub clone: BrushSettings,
    pub presets: Vec<BrushSettings>,

    pub clipboard: Option<ClipImage>,
    /// Whether the last internal copy also reached the OS clipboard. When it
    /// did not (another app held the clipboard), whatever the OS holds is
    /// older than ours and must not win on paste.
    pub clipboard_in_os: bool,
    pub settings: Settings,
    pub keymap: Keymap,
    pub toasts: Toasts,
    pub dialogs: Dialogs,
    pub pen: PenState,

    /// Actions queued by UI code, executed by the app after the frame's UI.
    pub pending: Vec<Action>,
    pub panels_hidden: bool,
    pub fullscreen: bool,
    pub quit_requested: bool,
    pub layout_reset_requested: bool,
    pub show_panel_requests: Vec<crate::workspace::PanelKind>,
    /// Panels asking to be closed when they are on a floating window (Escape).
    pub close_floating_requests: Vec<crate::workspace::PanelKind>,
    pub close_doc_requests: Vec<DocId>,
    /// What was closed lately, newest last, for File ▸ Reopen Closed.
    pub closed: Vec<Closed>,
    pub open_file_requests: Vec<PathBuf>,
    /// Files that were open when the app last ran, as of launch (what
    /// Open All Recent brings back).
    pub last_session: Vec<PathBuf>,
    /// A saved file has been open this run, so `settings.general.session_files`
    /// now describes this run and may be overwritten (a launch that has not
    /// opened any must not wipe the list it is about to offer).
    session_tracking: bool,
    /// Backups picked from File ▸ Restore Previous Version: (original, backup).
    pub restore_requests: Vec<(PathBuf, crate::backups::Backup)>,

    /// Pointer position over the active canvas (document coords), for the Info panel.
    pub hover_doc_pos: Option<Pt>,
    /// A brief system message shown centered in the status bar.
    pub status_msg: Option<(String, std::time::Instant)>,
    pub hover_screen_pos: Option<Pos2>,
    pub hover_color: Option<Rgba8>,
    /// Work-time clock: the previous tick, and the last moment the user was
    /// interacting. The active document's `stats.work_secs` advances while
    /// the two are close (see `QSketchApp::tick_work_time`).
    pub work_clock: Option<std::time::Instant>,
    pub last_activity: Option<std::time::Instant>,
    /// A color pick in progress: drives the zoomed loupe over the canvas.
    pub pick_preview: Option<PickPreview>,
    /// A ruler guide being dragged (see `canvas::guides`).
    pub guide_drag: Option<GuideDrag>,
    /// Seconds the pointer has been held in the auto-scroll band (velocity build-up).
    pub edge_scroll_hold: f32,
    /// Photoshop-style eye sweep: the visibility every eye the pointer
    /// crosses gets while the button pressed on an eye stays down.
    pub eye_drag: Option<bool>,

    /// Pen samples (screen pos, pressure) delivered by the tablet backend this frame.
    pub tablet_samples: Vec<(Pos2, f32)>,
    /// GPU render state, for releasing document textures.
    pub render_state: Option<egui_wgpu::RenderState>,
    pub thumbs: crate::panels::thumbs::ThumbCache,
    /// The Reference panel's picture and view.
    pub reference: crate::panels::reference::Reference,
    /// The Model panel's mesh and view.
    pub model: crate::panels::model::Model,
    /// Encodes timelapse frames off the UI thread.
    pub recorder: crate::timelapse::Recorder,
    /// Background work with progress (exports).
    pub jobs: Vec<BackgroundJob>,
    /// Layer ▸ Copy Layer Style.
    pub style_clipboard: Option<qsketch_core::LayerStyle>,
    /// A running animation playback (see `crate::anim`).
    pub playback: Option<crate::anim::Playback>,
    /// Animation › Copy Cel: a picture and its cel opacity.
    pub cel_clipboard: Option<(qsketch_core::Raster, f32)>,
    /// Timeline panel interaction state.
    pub timeline: crate::anim::TimelineUi,
    pub updater: crate::update::Updater,
    /// Crash-recovery snapshots of unsaved documents.
    pub autosave: crate::autosave::Autosave,
    /// Brush tips and grain textures (built-in + user PNGs).
    pub library: crate::brush_library::BrushLibrary,
    /// Section shown in the Brush Settings panel.
    pub brush_page: crate::panels::brush_settings::Page,

    /// The most recently applied filter (Filter ▸ Last Filter, Ctrl+F).
    pub last_filter: Option<qsketch_core::Filter>,
    /// Last-used parameters per filter kind, keyed by `Filter::id()`.
    pub filter_memory: HashMap<&'static str, qsketch_core::Filter>,
    /// The connection to a running Leyline, opened the first time sharing is used.
    pub share: Option<crate::share::link::Link>,
}

impl AppState {
    pub fn new(settings: Settings) -> Self {
        let keymap = Keymap::with_overrides(&settings.shortcuts);
        let paint = settings.paint.clone();
        let last_session = settings.general.session_files.clone();
        Self {
            docs: Vec::new(),
            active_doc: None,
            focus_doc_request: None,
            next_doc_id: 1,
            tool: ToolKind::Brush,
            temp_tool: None,
            last_ink: ToolKind::Brush,
            session: None,
            session_doc: None,
            tool_opts: ToolOptions::default(),
            last_stroke_end: None,
            stroke_anchors: HashMap::new(),
            floating: None,
            transform_memory: None,
            text_edit: None,
            fonts: Default::default(),
            brush_popup: None,
            fg: paint.foreground,
            bg: paint.background,
            swatches: paint.swatches,
            color_history: paint.recent_colors,
            symmetry: paint.symmetry,
            symmetry_pick_center: false,
            brush: paint.brush,
            pencil: paint.pencil,
            eraser: paint.eraser,
            pixel_eraser: paint.pixel_eraser,
            select_brush: paint.select_brush,
            smudge: paint.smudge,
            blur: paint.blur,
            clone: paint.clone,
            presets: paint.presets,
            clipboard: None,
            clipboard_in_os: false,
            settings,
            keymap,
            toasts: Toasts::default(),
            dialogs: Dialogs::default(),
            pen: PenState::default(),
            pending: Vec::new(),
            panels_hidden: false,
            fullscreen: false,
            quit_requested: false,
            layout_reset_requested: false,
            show_panel_requests: Vec::new(),
            close_floating_requests: Vec::new(),
            status_msg: None,
            close_doc_requests: Vec::new(),
            closed: Vec::new(),
            open_file_requests: Vec::new(),
            last_session,
            session_tracking: false,
            restore_requests: Vec::new(),
            hover_doc_pos: None,
            hover_screen_pos: None,
            hover_color: None,
            work_clock: None,
            last_activity: None,
            pick_preview: None,
            guide_drag: None,
            edge_scroll_hold: 0.0,
            eye_drag: None,
            tablet_samples: Vec::new(),
            render_state: None,
            thumbs: Default::default(),
            reference: Default::default(),
            model: Default::default(),
            recorder: Default::default(),
            jobs: Vec::new(),
            style_clipboard: None,
            playback: None,
            cel_clipboard: None,
            timeline: Default::default(),
            updater: Default::default(),
            autosave: Default::default(),
            library: crate::brush_library::BrushLibrary::load(),
            brush_page: Default::default(),
            last_filter: None,
            filter_memory: HashMap::new(),
            share: None,
        }
    }

    pub fn effective_tool(&self) -> ToolKind {
        self.temp_tool.map(|(t, _)| t).unwrap_or(self.tool)
    }

    /// The tool the Brush key selects: from the Brush the Pencil and the other
    /// way round, from any other tool the one of the two used last.
    pub fn ink_tool(&self) -> ToolKind {
        match self.tool {
            ToolKind::Brush => ToolKind::Pencil,
            ToolKind::Pencil => ToolKind::Brush,
            _ => self.last_ink,
        }
    }

    pub fn set_tool(&mut self, tool: ToolKind) {
        if matches!(tool, ToolKind::Brush | ToolKind::Pencil) {
            self.last_ink = tool;
        }
        if self.tool != tool {
            self.cancel_session();
            // Switching tools finalizes a floating paste (Photoshop behavior) or text.
            crate::tools::floating::commit(self);
            crate::tools::text::commit(self);
            self.tool = tool;
            if tool == ToolKind::Bone {
                // The Bone tool's controls live in the Rig panel.
                self.show_panel_requests.push(crate::workspace::PanelKind::Rig);
            }
            self.tool_opts.crop_rect = None;
            self.brush_popup = None;
        }
    }

    /// Land every edit still in flight before the document is changed under
    /// it: the stroke in progress is dropped, floating pixels (a paste or a
    /// transform), a text placement and Liquify are committed. (An edit that
    /// changes no pixels goes `liquify::beneath` instead, and Liquify stays
    /// open.) They each hold a
    /// layer *index* and render their preview into the working state, so an
    /// action that edits the layer list or commits while they are up would
    /// point them at the wrong layer and snapshot the preview into history —
    /// where Esc could no longer take it back.
    pub fn settle(&mut self) {
        // A live filter preview lives in the working state: take it off
        // before anything else commits, or it is baked into that undo step
        // (and the next parameter change filters an already-filtered image).
        if let Some(d) = self.dialogs.filter.as_mut() {
            if d.applied.take().is_some() {
                let doc = d.doc;
                if let Some(e) = self.docs.iter_mut().find(|x| x.id == doc) {
                    e.doc.revert_working();
                }
            }
        }
        // Liquify's preview is work, not a setting: it becomes a step.
        crate::dialogs::liquify::land(self);
        self.cancel_session();
        crate::tools::floating::commit(self);
        crate::tools::text::commit(self);
    }

    pub fn cancel_session(&mut self) {
        // A Liquify drag only captures the pointer; its preview belongs to the
        // dialog and must not be reverted from under it.
        if matches!(self.session, Some(crate::tools::ToolSession::Liquify)) {
            self.session = None;
            self.session_doc = None;
            return;
        }
        if self.session.take().is_some() {
            if let Some(id) = self.session_doc.take() {
                if let Some(d) = self.doc_mut(id) {
                    d.doc.revert_working();
                }
            }
        }
        self.session_doc = None;
    }

    /// Where a Shift+click line starts: the end of the newest committed
    /// stroke that is still in the document's undo history at or before the
    /// current state.
    pub fn shift_anchor(&self, doc_id: DocId) -> Option<Pt> {
        let entry = self.doc(doc_id)?;
        let h = &entry.doc.history;
        let entries = h.entries();
        let cur = h.cursor().min(entries.len().saturating_sub(1));
        entries[..=cur].iter().rev().find_map(|e| self.stroke_anchors.get(&(doc_id, e.id)).copied())
    }

    /// Remember `end` as the anchor of the state the document is now at
    /// (call right after a stroke commits).
    pub fn record_stroke_anchor(&mut self, doc_id: DocId, end: Pt) {
        let Some(entry) = self.doc(doc_id) else { return };
        let h = &entry.doc.history;
        let (id, oldest) = (h.current_id(), h.entries().first().map(|e| e.id).unwrap_or(0));
        // Forget anchors of states that fell off the history (or of closed tabs).
        let live: Vec<DocId> = self.docs.iter().map(|d| d.id).collect();
        self.stroke_anchors.retain(|(d, i), _| live.contains(d) && (*d != doc_id || *i >= oldest));
        self.stroke_anchors.insert((doc_id, id), end);
    }

    pub fn doc(&self, id: DocId) -> Option<&DocEntry> {
        self.docs.iter().find(|d| d.id == id)
    }

    pub fn doc_mut(&mut self, id: DocId) -> Option<&mut DocEntry> {
        self.docs.iter_mut().find(|d| d.id == id)
    }

    pub fn active(&self) -> Option<&DocEntry> {
        self.active_doc.and_then(|id| self.doc(id))
    }

    pub fn active_mut(&mut self) -> Option<&mut DocEntry> {
        let id = self.active_doc?;
        self.doc_mut(id)
    }

    pub fn add_document(&mut self, mut doc: Document) -> DocId {
        let id = self.next_doc_id;
        self.next_doc_id += 1;
        doc.history.set_limit(self.settings.general.undo_limit);
        let mut entry = DocEntry::new(id, doc);
        entry.refresh_file_size();
        self.docs.push(entry);
        self.active_doc = Some(id);
        id
    }

    /// The document `steps` places after the active one in tab order
    /// (negative steps go back), wrapping around.
    pub fn document_from_active(&self, steps: isize) -> Option<DocId> {
        if self.docs.is_empty() {
            return None;
        }
        let n = self.docs.len() as isize;
        let at = self.active_doc.and_then(|id| self.docs.iter().position(|d| d.id == id)).unwrap_or(0) as isize;
        Some(self.docs[((at + steps).rem_euclid(n)) as usize].id)
    }

    /// Take a document out of the app, handing back what it was.
    pub fn remove_document(&mut self, id: DocId) -> Option<DocEntry> {
        crate::share::stop(self, id);
        if self.session_doc == Some(id) {
            self.session = None;
            self.session_doc = None;
        }
        if self.floating.as_ref().is_some_and(|f| f.doc == id) {
            self.floating = None;
        }
        if self.text_edit.as_ref().is_some_and(|t| t.doc == id) {
            self.text_edit = None;
        }
        let entry = self.docs.iter().position(|d| d.id == id).map(|at| self.docs.remove(at));
        if self.active_doc == Some(id) {
            self.active_doc = self.docs.last().map(|d| d.id);
        }
        entry
    }

    /// Keep `settings.general.session_files` matching the saved documents
    /// that are open, so the next launch can offer them back. Returns true
    /// when it changed and the settings want saving. Frozen while quitting:
    /// closing the tabs one by one is not the user dropping them.
    pub fn track_session(&mut self) -> bool {
        if self.quit_requested {
            return false;
        }
        let paths: Vec<PathBuf> = self.docs.iter().filter_map(|d| d.doc.path.clone()).collect();
        self.session_tracking |= !paths.is_empty();
        if !self.session_tracking || paths == self.settings.general.session_files {
            return false;
        }
        self.settings.general.session_files = paths;
        true
    }

    /// Keep a closed document or panel for Reopen Closed. Documents keep
    /// everything (unsaved edits and undo history too), so only the last few
    /// are held on to.
    pub fn remember_closed(&mut self, item: Closed) {
        const MAX_CLOSED: usize = 16;
        const MAX_CLOSED_DOCS: usize = 5;
        self.closed.push(item);
        let docs = self.closed.iter().filter(|c| matches!(c, Closed::Document(_))).count();
        if docs > MAX_CLOSED_DOCS {
            if let Some(at) = self.closed.iter().position(|c| matches!(c, Closed::Document(_))) {
                self.closed.remove(at);
            }
        }
        if self.closed.len() > MAX_CLOSED {
            self.closed.remove(0);
        }
    }

    /// Bring back the most recently closed document or panel (Ctrl+Shift+T).
    /// Returns what it was, for the toast; documents get their tab from the
    /// per-frame tab sync.
    pub fn reopen_closed(&mut self) -> Option<String> {
        Some(match self.closed.pop()? {
            Closed::Document(entry) => {
                let mut entry = *entry;
                entry.needs_full_upload = true;
                entry.generation += 1;
                let (id, title) = (entry.id, entry.doc.title.clone());
                self.docs.push(entry);
                self.active_doc = Some(id);
                self.focus_doc_request = Some(id);
                title
            }
            Closed::Panel(kind) => {
                let name = kind.static_title().to_string();
                self.show_panel_requests.push(kind);
                name
            }
        })
    }

    /// Give `tool` the brush `preset`. See [`adopt_preset`].
    pub fn apply_preset(&mut self, tool: ToolKind, preset: BrushSettings) {
        if let Some(b) = self.brush_for_tool_mut(tool) {
            *b = adopt_preset(tool, b, preset);
        }
    }

    /// Brush settings used by the current painting tool.
    pub fn current_brush(&self) -> Option<&BrushSettings> {
        self.brush_for_tool(self.effective_tool())
    }

    /// Brush settings for a specific tool, regardless of any temporary tool.
    pub fn brush_for_tool(&self, tool: ToolKind) -> Option<&BrushSettings> {
        match tool {
            ToolKind::Brush | ToolKind::Line => Some(&self.brush),
            ToolKind::Pencil => Some(&self.pencil),
            ToolKind::Eraser => Some(&self.eraser),
            ToolKind::PixelEraser => Some(&self.pixel_eraser),
            ToolKind::SelectBrush => Some(&self.select_brush),
            ToolKind::Smudge => Some(&self.smudge),
            ToolKind::Blur => Some(&self.blur),
            ToolKind::Clone => Some(&self.clone),
            _ => None,
        }
    }

    pub fn current_brush_mut(&mut self) -> Option<&mut BrushSettings> {
        self.brush_for_tool_mut(self.effective_tool())
    }

    /// Brush settings for a specific tool, regardless of any temporary tool.
    pub fn brush_for_tool_mut(&mut self, tool: ToolKind) -> Option<&mut BrushSettings> {
        match tool {
            ToolKind::Brush | ToolKind::Line => Some(&mut self.brush),
            ToolKind::Pencil => Some(&mut self.pencil),
            ToolKind::Eraser => Some(&mut self.eraser),
            ToolKind::PixelEraser => Some(&mut self.pixel_eraser),
            ToolKind::SelectBrush => Some(&mut self.select_brush),
            ToolKind::Smudge => Some(&mut self.smudge),
            ToolKind::Blur => Some(&mut self.blur),
            ToolKind::Clone => Some(&mut self.clone),
            _ => None,
        }
    }

    /// Drop the Brushes panel's stroke previews (keyed by row) so edited
    /// presets re-render.
    pub fn forget_preset_previews(&mut self) {
        for k in 0..=self.presets.len() {
            self.library.forget_stroke_preview(&format!("preset-{k}"));
        }
    }

    /// Unique untitled document title.
    pub fn untitled_title(&self) -> String {
        let mut n = 1;
        loop {
            let t = format!("Untitled-{n}");
            if !self.docs.iter().any(|d| d.doc.title == t) {
                return t;
            }
            n += 1;
        }
    }

    /// Copy live paint settings back into `settings` for persistence.
    pub fn sync_settings(&mut self) {
        self.settings.paint.brush = self.brush.clone();
        self.settings.paint.pencil = self.pencil.clone();
        self.settings.paint.eraser = self.eraser.clone();
        self.settings.paint.pixel_eraser = self.pixel_eraser.clone();
        self.settings.paint.select_brush = self.select_brush.clone();
        self.settings.paint.smudge = self.smudge.clone();
        self.settings.paint.blur = self.blur.clone();
        self.settings.paint.clone = self.clone.clone();
        self.settings.paint.presets = self.presets.clone();
        self.settings.paint.foreground = self.fg;
        self.settings.paint.background = self.bg;
        self.settings.paint.swatches = self.swatches.clone();
        self.settings.paint.recent_colors = self.color_history.clone();
        self.settings.paint.symmetry = self.symmetry;
        self.settings.shortcuts = self.keymap.overrides();
    }

    /// Record a color the user painted with (front of the Color panel's history).
    pub fn note_color_used(&mut self, c: Rgba8) {
        if self.color_history.first() == Some(&c) {
            return;
        }
        self.color_history.retain(|x| *x != c);
        self.color_history.insert(0, c);
        self.color_history.truncate(COLOR_HISTORY_LEN);
    }

    /// Apply the pressure curve from settings to a raw pressure value.
    pub fn curve_pressure(&self, raw: f32) -> f32 {
        let t = &self.settings.tablet;
        let p = if raw <= t.min_pressure { 0.0 } else { (raw - t.min_pressure) / (1.0 - t.min_pressure) };
        qsketch_core::brush::pressure_curve(p, t.pressure_gamma)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use qsketch_core::Rgba8;

    fn app_with_docs(n: usize) -> (AppState, Vec<DocId>) {
        let mut state = AppState::new(crate::settings::Settings::default());
        let ids =
            (0..n).map(|i| state.add_document(qsketch_core::Document::new(8, 8, None, format!("doc{i}")))).collect();
        (state, ids)
    }

    #[test]
    fn reopen_closed_brings_back_the_last_document_with_its_edits() {
        let (mut state, ids) = app_with_docs(2);
        let d = state.doc_mut(ids[1]).unwrap();
        d.doc.state_mut().layers[0].raster.set_pixel(3, 4, Rgba8::new(9, 8, 7, 255));
        d.doc.commit("Paint");
        crate::files::force_close(&mut state, ids[1]);
        assert!(state.doc(ids[1]).is_none());
        assert_eq!(state.active_doc, Some(ids[0]));
        let name = state.reopen_closed().expect("something to reopen");
        assert_eq!(name, "doc1");
        let back = state.doc(ids[1]).expect("the document is back");
        assert_eq!(back.doc.state().layers[0].raster.get_pixel(3, 4), Rgba8::new(9, 8, 7, 255));
        assert!(back.doc.can_undo(), "undo history survives");
        assert_eq!(state.active_doc, Some(ids[1]));
        assert!(state.reopen_closed().is_none(), "nothing left");
    }

    #[test]
    fn the_brush_key_swaps_brush_and_pencil_and_remembers_which() {
        let (mut state, _) = app_with_docs(1);
        state.set_tool(ToolKind::Brush);
        state.set_tool(state.ink_tool());
        assert_eq!(state.tool, ToolKind::Pencil, "again swaps");
        for other in [ToolKind::Eraser, ToolKind::PixelEraser, ToolKind::Move] {
            state.set_tool(other);
        }
        state.set_tool(state.ink_tool());
        assert_eq!(state.tool, ToolKind::Pencil, "back to the one in use before the eraser");
        state.set_tool(state.ink_tool());
        assert_eq!(state.tool, ToolKind::Brush);
        state.set_tool(ToolKind::Eraser);
        assert_eq!(state.ink_tool(), ToolKind::Brush);
    }

    #[test]
    fn reopen_closed_goes_newest_first_across_documents_and_panels() {
        let (mut state, ids) = app_with_docs(2);
        crate::files::force_close(&mut state, ids[0]);
        state.remember_closed(Closed::Panel(crate::workspace::PanelKind::Layers));
        crate::files::force_close(&mut state, ids[1]);
        assert_eq!(state.reopen_closed().as_deref(), Some("doc1"));
        assert_eq!(state.reopen_closed().as_deref(), Some("Layers"));
        assert_eq!(state.show_panel_requests, vec![crate::workspace::PanelKind::Layers]);
        assert_eq!(state.reopen_closed().as_deref(), Some("doc0"));
    }

    #[test]
    fn session_files_follow_the_open_saved_documents() {
        let at = |n: &str| Some(PathBuf::from(format!("/tmp/{n}.qsk")));
        let mut settings = crate::settings::Settings::default();
        settings.general.session_files = vec![PathBuf::from("/tmp/last-run.qsk")];
        let mut state = AppState::new(settings);
        let ids: Vec<DocId> =
            (0..3).map(|i| state.add_document(qsketch_core::Document::new(8, 8, None, format!("doc{i}")))).collect();
        // A launch with only a blank document must not wipe the last session.
        assert!(!state.track_session());
        assert_eq!(state.settings.general.session_files, [PathBuf::from("/tmp/last-run.qsk")]);
        state.doc_mut(ids[0]).unwrap().doc.path = at("a");
        state.doc_mut(ids[1]).unwrap().doc.path = at("b");
        assert!(state.track_session());
        assert_eq!(state.settings.general.session_files, [PathBuf::from("/tmp/a.qsk"), PathBuf::from("/tmp/b.qsk")]);
        assert!(!state.track_session(), "unchanged");
        // Closing a tab drops it from the list...
        crate::files::force_close(&mut state, ids[1]);
        assert!(state.track_session());
        assert_eq!(state.settings.general.session_files, [PathBuf::from("/tmp/a.qsk")]);
        // ...but quitting closes everything without touching it.
        state.quit_requested = true;
        crate::files::force_close(&mut state, ids[0]);
        assert!(!state.track_session());
        assert_eq!(state.settings.general.session_files, [PathBuf::from("/tmp/a.qsk")]);
        // What the launch started with is still on offer.
        assert_eq!(state.last_session, [PathBuf::from("/tmp/last-run.qsk")]);
    }

    #[test]
    fn only_the_last_few_closed_documents_are_kept() {
        let (mut state, ids) = app_with_docs(8);
        for id in &ids {
            crate::files::force_close(&mut state, *id);
        }
        assert_eq!(state.closed.len(), 5);
        assert_eq!(state.reopen_closed().as_deref(), Some("doc7"));
    }
}

/// The brush `tool` ends up with when `preset` is picked for it.
///
/// The Pencil and the erasers carry a pixel switch of their own (anti-aliasing
/// off, in the options bar). A preset may turn it off, as Pixel does, but
/// never back on: picking the Flat Marker for a pixel pencil changes its tip,
/// not what kind of tool it is. With anti-aliasing on, a dab follows the
/// pointer inside a pixel and its edge shifts from dab to dab.
pub fn adopt_preset(tool: ToolKind, current: &BrushSettings, preset: BrushSettings) -> BrushSettings {
    if !tool.has_pixel_switch() || current.antialias || !preset.antialias {
        return preset;
    }
    BrushSettings { antialias: false, pixel_perfect: current.pixel_perfect, ..preset }
}

#[cfg(test)]
mod preset_tests {
    use super::*;

    #[test]
    fn a_pixel_pencil_stays_one_when_it_takes_a_preset() {
        let pixel = BrushSettings::preset("Pixel");
        let marker = BrushSettings::preset("Flat Marker");
        assert!(!pixel.antialias && pixel.pixel_perfect && marker.antialias);
        for tool in [ToolKind::Pencil, ToolKind::Eraser, ToolKind::PixelEraser] {
            let got = adopt_preset(tool, &pixel, marker.clone());
            assert!(!got.antialias && got.pixel_perfect, "{tool:?} kept its pixel switch");
            assert_eq!((got.tip.as_str(), got.size), (marker.tip.as_str(), marker.size), "and took the preset");
        }
        // The Brush takes a preset whole, and a soft pencil stays soft.
        assert!(adopt_preset(ToolKind::Brush, &pixel, marker.clone()).antialias);
        assert!(adopt_preset(ToolKind::Pencil, &marker, marker.clone()).antialias);
        // A preset can still turn the switch off.
        let got = adopt_preset(ToolKind::Pencil, &marker, pixel.clone());
        assert!(!got.antialias && got.pixel_perfect);
    }
}
