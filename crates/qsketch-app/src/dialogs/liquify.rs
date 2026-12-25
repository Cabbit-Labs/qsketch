//! Filter ▸ Liquify: push, twirl, pinch and bloat the picture with a brush,
//! previewed live in the working state (like the other filter dialogs), and
//! committed as one "Liquify" step on OK.
//!
//! A session can be many minutes of work, so nothing throws it away for good:
//! Reset and Cancel can be undone. An edit that leaves pixels alone goes `beneath` it and
//! the session stays open. Any other edit `land`s it first as a step of its
//! own, and Undo then goes back into the session (see [`Aside`]).

use egui::{Context, RichText};
use qsketch_core::filter::liquify::Field;
use qsketch_core::{IRect, LayerId, Pt, Raster};

use crate::state::{AppState, DocId};
use crate::tools::{CanvasEvent, CanvasInput};
use crate::ui::toasts::Level;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, Default)]
pub enum LiquifyTool {
    #[default]
    Push,
    TwirlCw,
    TwirlCcw,
    Pinch,
    Bloat,
    Reconstruct,
}

impl LiquifyTool {
    pub const ALL: [LiquifyTool; 6] = [
        LiquifyTool::Push,
        LiquifyTool::TwirlCw,
        LiquifyTool::TwirlCcw,
        LiquifyTool::Pinch,
        LiquifyTool::Bloat,
        LiquifyTool::Reconstruct,
    ];
    pub fn label(self) -> &'static str {
        match self {
            LiquifyTool::Push => "Push",
            LiquifyTool::TwirlCw => "Twirl ↻",
            LiquifyTool::TwirlCcw => "Twirl ↺",
            LiquifyTool::Pinch => "Pinch",
            LiquifyTool::Bloat => "Bloat",
            LiquifyTool::Reconstruct => "Reconstruct",
        }
    }
    pub fn describe(self) -> &'static str {
        match self {
            LiquifyTool::Push => "Drag to push pixels along with the pointer",
            LiquifyTool::TwirlCw => "Hold or drag to rotate clockwise",
            LiquifyTool::TwirlCcw => "Hold or drag to rotate counter-clockwise",
            LiquifyTool::Pinch => "Hold or drag to pull pixels toward the center",
            LiquifyTool::Bloat => "Hold or drag to push pixels away from the center",
            LiquifyTool::Reconstruct => "Paint to bring the original back",
        }
    }
}

const SIZE_MIN: f32 = 5.0;
const SIZE_MAX: f32 = 600.0;

pub struct LiquifyDialog {
    pub doc: DocId,
    /// Target layers with their untouched pixels.
    bases: Vec<(LayerId, Raster)>,
    field: Field,
    pub tool: LiquifyTool,
    pub size: f32,
    pub strength: f32,
    /// History entry the preview sits on; a commit underneath ends the session.
    base: u64,
    last: Option<Pt>,
    /// The field differs from the picture on screen.
    stale: Option<IRect>,
    /// The animation frame the bases are from.
    frame: usize,
    /// Renamed each time the picture changes, for autosave to tell.
    stamp: u64,
    /// The warped layers, while the canvas shows the untouched ones.
    hidden: Option<Vec<(LayerId, Raster)>>,
    /// Undo reopened this session, which had ended this way: Redo leads out of
    /// it again while its strokes number this many and none is new.
    way_out: Option<(usize, Ended)>,
    /// Undo took back a Cancel, and nothing was drawn since: the next Cancel
    /// is final, or Undo could never get past it.
    uncanceled: bool,
}

/// How a session ended without OK.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Ended {
    /// Another edit landed it, as the history step with this id.
    Landed(u64),
    /// Something was committed over the preview, or the history moved away
    /// from under it.
    Covered,
    /// Cancel. Undo takes it back until another edit follows: the id of the
    /// newest history step then.
    Canceled(u64),
}

/// The last session that ended without OK, for Undo to go back into.
pub struct Aside {
    dialog: LiquifyDialog,
    ended: Ended,
}

pub fn open(state: &mut AppState) {
    if state.dialogs.liquify.as_ref().is_some_and(|d| state.active_doc == Some(d.doc)) {
        return;
    }
    state.settle();
    let Some(entry) = state.active() else { return };
    let ids = entry.target_layer_ids();
    let s = entry.doc.state();
    let bases: Vec<(LayerId, Raster)> = ids
        .iter()
        .filter_map(|id| s.layer_by_id(*id).filter(|l| !l.is_group()).map(|l| (*id, l.raster.clone())))
        .collect();
    if bases.is_empty() {
        state.toasts.push(Level::Info, "Liquify needs a raster layer.");
        return;
    }
    let size = state.tool_opts.liquify_size;
    let strength = state.tool_opts.liquify_strength;
    state.dialogs.liquify = Some(LiquifyDialog {
        doc: entry.id,
        bases,
        field: Field::new(s.width, s.height),
        tool: state.tool_opts.liquify_tool,
        size,
        strength,
        base: entry.doc.history.current_id(),
        last: None,
        stale: None,
        frame: entry.doc.frame(),
        stamp: 0,
        hidden: None,
        way_out: None,
        uncanceled: false,
    });
}

/// End the session because of another edit: its work becomes a "Liquify" step,
/// the way a floating paste lands, and Undo goes back into the session.
pub fn land(state: &mut AppState) {
    let Some(mut d) = close(state) else { return };
    let Some(e) = state.doc_mut(d.doc) else { return };
    let ended = if e.doc.history.current_id() != d.base {
        Ended::Covered
    } else if d.field.is_identity() {
        e.doc.revert_working();
        if !has_work(&d) {
            return;
        }
        // Reset: nothing to land, but its strokes can still come back.
        Ended::Covered
    } else {
        e.doc.commit("Liquify");
        Ended::Landed(e.doc.history.current_id())
    };
    d.uncanceled = false;
    state.dialogs.liquify_aside = Some(Aside { dialog: d, ended });
    if ended != Ended::Covered {
        state.toasts.push(Level::Info, "Liquify was applied. Undo goes back into it.");
    }
}

/// [`land`] the session when it is on `doc_id`.
pub fn land_on(state: &mut AppState, doc_id: DocId) {
    if is_on(state, doc_id) {
        land(state);
    }
}

/// Whether there is anything Undo could go back into the session for.
fn has_work(d: &LiquifyDialog) -> bool {
    !d.field.is_identity() || d.field.can_undo()
}

/// The document with strokes in it that no history step holds yet, and a
/// number that changes with them. Autosave goes by it.
pub fn at_work(state: &AppState) -> Option<(DocId, u64)> {
    state.dialogs.liquify.as_ref().filter(|d| d.field.can_undo()).map(|d| (d.doc, d.stamp))
}

/// Put the untouched layers on the canvas, or the warped ones back.
pub fn show_original(state: &mut AppState, on: bool) {
    let Some(d) = state.dialogs.liquify.as_mut().filter(|d| d.hidden.is_some() != on) else { return };
    let Some(e) = state.docs.iter_mut().find(|e| e.id == d.doc) else { return };
    let s = e.doc.state_mut();
    if let Some(warped) = d.hidden.take() {
        for (id, raster) in warped {
            if let Some(i) = s.index_of(id) {
                s.layers[i].raster = raster;
            }
        }
    } else {
        let mut warped = Vec::new();
        for (id, base) in &d.bases {
            if let Some(i) = s.index_of(*id) {
                warped.push((*id, std::mem::replace(&mut s.layers[i].raster, base.clone())));
            }
        }
        d.hidden = Some(warped);
    }
    e.doc.mark_all_dirty();
}

pub fn shows_original(state: &AppState) -> bool {
    state.dialogs.liquify.as_ref().is_some_and(|d| d.hidden.is_some())
}

/// The brush size keys and the wheel, which mean Liquify's own brush while it
/// is open. False when it isn't.
pub fn resize_brush(state: &mut AppState, up: bool) -> bool {
    let active = state.active_doc;
    let Some(d) = state.dialogs.liquify.as_mut().filter(|d| active == Some(d.doc)) else { return false };
    let step = crate::tools::brush_size_step(d.size);
    d.size = (if up { d.size + step } else { d.size - step }).clamp(SIZE_MIN, SIZE_MAX);
    true
}

pub fn is_on(state: &AppState, doc_id: DocId) -> bool {
    state.dialogs.liquify.as_ref().is_some_and(|d| d.doc == doc_id)
}

/// End the session before the History panel moves to another step. With steps
/// ahead to redo, landing would drop them (one may be where the user is going),
/// so the session is put aside at its base instead.
pub fn make_way(state: &mut AppState, doc_id: DocId) {
    if !is_on(state, doc_id) {
        return;
    }
    if !state.doc(doc_id).is_some_and(|e| e.doc.can_redo()) {
        return land(state);
    }
    let Some(d) = close(state) else { return };
    if let Some(e) = state.doc_mut(doc_id) {
        e.doc.revert_working();
    }
    if has_work(&d) {
        let label = "Liquify was put aside. Going back to this step in the history reopens it.";
        state.dialogs.liquify_aside = Some(Aside { dialog: d, ended: Ended::Covered });
        state.toasts.push(Level::Info, label);
    }
}

/// Take the dialog down, with any drag in it finished.
fn close(state: &mut AppState) -> Option<LiquifyDialog> {
    if state
        .dialogs
        .liquify
        .as_ref()
        .is_some_and(|d| state.doc(d.doc).is_some_and(|e| e.doc.history.current_id() == d.base))
    {
        show_original(state, false);
    }
    let mut d = state.dialogs.liquify.take()?;
    d.hidden = None;
    d.last = None;
    d.field.end_stroke();
    if matches!(state.session, Some(crate::tools::ToolSession::Liquify)) {
        state.cancel_session();
    }
    Some(d)
}

/// Run `f`, an edit of `doc_id` that changes no pixels (a layer's opacity or
/// name, the selection), without ending the session: the step it commits holds
/// the layers as they were before the warp, and the preview goes back on.
pub fn beneath(state: &mut AppState, doc_id: DocId, f: impl FnOnce(&mut AppState)) {
    if !is_on(state, doc_id) {
        return f(state);
    }
    let Some(mut d) = state.dialogs.liquify.take() else { return };
    let mut warped: Vec<(LayerId, Raster)> = Vec::new();
    if let Some(e) = state.doc_mut(doc_id) {
        for (id, base) in &d.bases {
            if let Some(l) = e.doc.state_mut().layers.iter_mut().find(|l| l.props.id == *id) {
                warped.push((*id, std::mem::replace(&mut l.raster, base.clone())));
            }
        }
    }
    f(state);
    let Some(e) = state.doc_mut(doc_id) else { return };
    let s = e.doc.state_mut();
    let kept = d.bases.iter().all(|(id, base)| s.layer_by_id(*id).is_some_and(|l| same_tiles(&l.raster, base)));
    if !kept {
        // It did change pixels: the preview no longer fits them.
        state.dialogs.liquify_aside = Some(Aside { dialog: d, ended: Ended::Covered });
        return;
    }
    for (id, raster) in warped {
        if let Some(i) = s.index_of(id) {
            s.layers[i].raster = raster;
        }
    }
    let now = e.doc.history.current_id();
    if now != d.base {
        d.base = now;
        // (the steps Redo would have led to are gone)
        d.way_out = None;
    }
    state.dialogs.liquify = Some(d);
}

fn same_tiles(a: &Raster, b: &Raster) -> bool {
    (a.width(), a.height(), a.tile_count()) == (b.width(), b.height(), b.tile_count())
        && (0..a.tile_count()).all(|i| a.tile_ptr_eq(b, i))
}

/// After Undo: back at the step where another edit ended a session, the
/// session goes on.
pub fn resume(state: &mut AppState) {
    let Some(a) = state.dialogs.liquify_aside.as_ref() else { return };
    let (doc, base, ended) = (a.dialog.doc, a.dialog.base, a.ended);
    if state.active_doc != Some(doc) || state.dialogs.liquify.is_some() {
        return;
    }
    let Some(e) = state.doc_mut(doc) else { return };
    let at = e.doc.history.current_id();
    match ended {
        Ended::Canceled(_) => return,
        // The step it landed as is the session's picture: go on to its base.
        Ended::Landed(step) if at == step => {
            e.doc.undo();
        }
        _ => {}
    }
    reopen(state, base);
}

/// After a jump in the History panel: a session that was put aside goes on at
/// its base. (One that landed is a step of its own there, to look at.)
pub fn resume_after_jump(state: &mut AppState) {
    if state.dialogs.liquify_aside.as_ref().is_some_and(|a| a.ended == Ended::Covered) {
        resume(state);
    }
}

/// Undo right after Cancel. True when it brought the session back.
pub fn uncancel(state: &mut AppState) -> bool {
    if !can_uncancel(state) {
        return false;
    }
    let Some(base) = state.dialogs.liquify_aside.as_ref().map(|a| a.dialog.base) else { return false };
    reopen(state, base)
}

fn can_uncancel(state: &AppState) -> bool {
    let Some(Aside { dialog: d, ended: Ended::Canceled(newest) }) = state.dialogs.liquify_aside.as_ref() else {
        return false;
    };
    state.dialogs.liquify.is_none()
        && state.active_doc == Some(d.doc)
        && state.doc(d.doc).is_some_and(|e| {
            let h = &e.doc.history;
            h.current_id() == d.base && h.entries().last().is_some_and(|x| x.id == *newest)
        })
}

/// Put the session that was put aside back up, if the document is at its base.
fn reopen(state: &mut AppState, base: u64) -> bool {
    let Some(a) = state.dialogs.liquify_aside.take() else { return false };
    let Some(e) = state.doc_mut(a.dialog.doc).filter(|e| e.doc.history.current_id() == base) else {
        state.dialogs.liquify_aside = Some(a);
        return false;
    };
    let mut d = a.dialog;
    e.doc.set_frame(d.frame);
    e.sel_outline = None;
    d.uncanceled = matches!(a.ended, Ended::Canceled(_));
    d.way_out = (!d.uncanceled && e.doc.can_redo()).then(|| (d.field.undo_steps(), a.ended));
    state.dialogs.liquify = Some(d);
    render_all(state);
    true
}

/// Forget the session put aside once the history no longer has its place.
fn forget_lost(state: &mut AppState) {
    let Some(a) = state.dialogs.liquify_aside.as_ref() else { return };
    let has = |id: u64| state.doc(a.dialog.doc).is_some_and(|e| e.doc.history.entries().iter().any(|x| x.id == id));
    let kept = has(a.dialog.base)
        && match a.ended {
            Ended::Landed(step) => has(step),
            Ended::Covered => true,
            Ended::Canceled(newest) => {
                state.doc(a.dialog.doc).is_some_and(|e| e.doc.history.entries().last().is_some_and(|x| x.id == newest))
            }
        };
    if !kept {
        state.dialogs.liquify_aside = None;
    }
}

/// Canvas input while the dialog is open: brush edits to the field.
pub fn handle(state: &mut AppState, doc_id: DocId, ev: CanvasEvent) {
    let Some(d) = state.dialogs.liquify.as_mut() else { return };
    if d.doc != doc_id {
        return;
    }
    let sel = state.docs.iter().find(|e| e.id == doc_id).and_then(|e| e.doc.state().selection.clone());
    let radius = d.size / 2.0;
    let apply = |d: &mut LiquifyDialog, inp: &CanvasInput, delta: Pt| {
        let s = d.strength * inp.pressure.max(0.2);
        let m = sel.as_deref();
        let rect = match d.tool {
            LiquifyTool::Push => d.field.push(inp.doc, delta, radius, s, m),
            LiquifyTool::TwirlCw => d.field.twirl(inp.doc, radius, 0.06 * s, m),
            LiquifyTool::TwirlCcw => d.field.twirl(inp.doc, radius, -0.06 * s, m),
            LiquifyTool::Pinch => d.field.pinch(inp.doc, radius, 0.04 * s, m),
            LiquifyTool::Bloat => d.field.pinch(inp.doc, radius, -0.04 * s, m),
            LiquifyTool::Reconstruct => d.field.reconstruct(inp.doc, radius, 0.25 * s, m),
        };
        d.stale = Some(match d.stale {
            Some(r) => r.union(&rect),
            None => rect,
        });
    };
    match ev {
        CanvasEvent::Press(inp) if inp.button == egui::PointerButton::Primary => {
            d.last = Some(inp.doc);
            d.way_out = None;
            d.uncanceled = false;
            d.field.begin_stroke();
            if d.tool != LiquifyTool::Push {
                apply(d, &inp, Pt::new(0.0, 0.0));
            }
            // Capture the pointer so the drag keeps coming to us.
            if state.session.is_none() {
                state.session = Some(crate::tools::ToolSession::Liquify);
                state.session_doc = Some(doc_id);
            }
        }
        CanvasEvent::Drag(inp) => {
            let Some(last) = d.last else { return };
            let delta = Pt::new(inp.doc.x - last.x, inp.doc.y - last.y);
            d.last = Some(inp.doc);
            if d.tool == LiquifyTool::Push {
                if delta.x == 0.0 && delta.y == 0.0 {
                    return;
                }
                // Walk the drag in brush-sized steps so a fast move still warps
                // the whole path.
                let dist = delta.x.hypot(delta.y);
                let steps = (dist / (radius * 0.5).max(1.0)).ceil().max(1.0) as usize;
                for k in 1..=steps {
                    let t = k as f32 / steps as f32;
                    let p = Pt::new(last.x + delta.x * t, last.y + delta.y * t);
                    let step = Pt::new(delta.x / steps as f32, delta.y / steps as f32);
                    apply(d, &CanvasInput { doc: p, ..inp }, step);
                }
            } else {
                apply(d, &inp, delta);
            }
        }
        CanvasEvent::Release(_) | CanvasEvent::Cancel => {
            d.last = None;
            d.field.end_stroke();
            if matches!(state.session, Some(crate::tools::ToolSession::Liquify)) {
                state.session = None;
                state.session_doc = None;
            }
        }
        _ => {}
    }
    render(state, doc_id);
}

/// Edit ▸ Undo / Redo while the dialog is open: the last stroke, not the whole
/// session (which Cancel is for); Reset counts as a stroke. Right after Cancel, Undo is there
/// to take it back. `None` when neither is so.
pub fn undo_state(state: &AppState) -> Option<(bool, bool)> {
    if can_uncancel(state) {
        return Some((true, state.active().is_some_and(|e| e.doc.can_redo())));
    }
    let d = state.dialogs.liquify.as_ref().filter(|d| state.active_doc == Some(d.doc))?;
    Some((d.field.can_undo(), d.field.can_redo() || leads_out(d)))
}

/// Whether Redo leaves the session, for the edit that Undo came back from.
fn leads_out(d: &LiquifyDialog) -> bool {
    d.last.is_none() && d.way_out.is_some_and(|(strokes, _)| strokes == d.field.undo_steps())
}

/// Ctrl+Z with the dialog open. True when the dialog took it (even with
/// nothing left to take back: the document's own history must not move under
/// the preview).
pub fn undo(state: &mut AppState) -> bool {
    step(state, Field::undo)
}

/// Ctrl+Shift+Z / Ctrl+Y with the dialog open; see `undo`.
pub fn redo(state: &mut AppState) -> bool {
    if !state.dialogs.liquify.as_ref().is_some_and(|d| state.active_doc == Some(d.doc) && leads_out(d)) {
        return step(state, Field::redo);
    }
    let Some(d) = close(state) else { return true };
    let Some(e) = state.doc_mut(d.doc) else { return true };
    // Past the step it landed as, to the edit it landed for.
    let ended = d.way_out.map_or(Ended::Covered, |(_, ended)| ended);
    e.doc.redo();
    if matches!(ended, Ended::Landed(_)) {
        e.doc.redo();
    }
    e.sel_outline = None;
    state.dialogs.liquify_aside = Some(Aside { dialog: d, ended });
    true
}

fn step(state: &mut AppState, f: fn(&mut Field) -> Option<IRect>) -> bool {
    let active = state.active_doc;
    let Some(d) = state.dialogs.liquify.as_mut().filter(|d| active == Some(d.doc)) else { return false };
    // Mid-drag: the stroke is not a step yet.
    if d.last.is_none() {
        if let Some(rect) = f(&mut d.field) {
            d.stale = Some(d.stale.map_or(rect, |r| r.union(&rect)));
            let doc = d.doc;
            render(state, doc);
        }
    }
    true
}

/// Never the same twice, so that no two sessions look alike to autosave.
fn next_stamp() -> u64 {
    static LAST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    LAST.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1
}

/// Re-render the stale part of the preview into the working layers.
fn render(state: &mut AppState, doc_id: DocId) {
    if state.dialogs.liquify.as_ref().is_some_and(|d| d.stale.is_some()) {
        show_original(state, false);
    }
    let Some(d) = state.dialogs.liquify.as_mut() else { return };
    let Some(rect) = d.stale.take() else { return };
    d.stamp = next_stamp();
    // Output pixels sample up to the largest offset away, so widen the box.
    let reach = d.field.max_offset(rect).ceil() as i32 + 2;
    let rect = rect.expand(reach);
    let Some(entry) = state.docs.iter_mut().find(|e| e.id == doc_id) else { return };
    let s = entry.doc.state_mut();
    for (id, base) in &d.bases {
        if let Some(li) = s.index_of(*id) {
            d.field.apply_rect(base, &mut s.layers[li].raster, rect);
        }
    }
    entry.doc.mark_dirty_rect(rect);
}

fn render_all(state: &mut AppState) {
    if let Some(d) = state.dialogs.liquify.as_mut() {
        let (w, h) = d.bases.first().map(|(_, r)| (r.width(), r.height())).unwrap_or((0, 0));
        d.stale = Some(IRect::new(0, 0, w as i32, h as i32));
        let doc = d.doc;
        render(state, doc);
    }
}

/// Reset: back to the untouched picture, as a step like a stroke.
fn reset_all(state: &mut AppState) {
    let Some(d) = state.dialogs.liquify.as_mut() else { return };
    if d.field.reset() {
        d.way_out = None;
        d.uncanceled = false;
        render_all(state);
    }
}

/// Cancel: take the preview off. The work is kept aside, so that Undo brings it
/// back if Cancel was a slip.
fn cancel(state: &mut AppState) {
    let Some(d) = close(state) else { return };
    let Some(e) = state.doc_mut(d.doc) else { return };
    e.doc.revert_working();
    let newest = e.doc.history.entries().last().map_or(d.base, |x| x.id);
    if has_work(&d) && !d.uncanceled {
        state.dialogs.liquify_aside = Some(Aside { dialog: d, ended: Ended::Canceled(newest) });
        state.toasts.push(Level::Info, "Liquify canceled. Undo brings it back.");
    }
}

/// The brush circle at the pointer while the dialog is open.
pub fn draw_overlay(state: &AppState, doc_id: DocId, painter: &egui::Painter) {
    let Some(d) = state.dialogs.liquify.as_ref() else { return };
    if d.doc != doc_id {
        return;
    }
    let Some(entry) = state.doc(doc_id) else { return };
    let Some(pos) = state.hover_screen_pos else { return };
    let r = d.size / 2.0 * entry.view.zoom;
    painter.circle_stroke(pos, r, egui::Stroke::new(2.0, egui::Color32::from_black_alpha(140)));
    painter.circle_stroke(pos, r, egui::Stroke::new(1.0, egui::Color32::from_white_alpha(220)));
}

pub fn show(ctx: &Context, state: &mut AppState) {
    forget_lost(state);
    let Some(d) = state.dialogs.liquify.as_mut() else { return };
    // Something else was committed over the preview, which is in that step now:
    // the session ends, and undoing the step goes back into it.
    let now_base = state.docs.iter().find(|e| e.id == d.doc).map(|e| e.doc.history.current_id());
    if now_base != Some(d.base) {
        if let Some(d) = close(state).filter(|_| now_base.is_some()) {
            state.dialogs.liquify_aside = Some(Aside { dialog: d, ended: Ended::Covered });
        }
        return;
    }
    let p = state.settings.ui.palette();
    let (mut ok, mut canceled, mut reset, mut open) = (false, false, false, true);
    let mut original = false;
    let screen = ctx.content_rect();
    let palette = state.settings.ui.palette();
    egui::Window::new("Liquify")
        .id(egui::Id::new("liquify_dialog"))
        .open(&mut open)
        .title_bar(false)
        .collapsible(false)
        .auto_sized()
        .default_pos(egui::pos2(screen.right() - 372.0, screen.top() + 80.0))
        .show(ctx, |ui| {
            ui.set_width(320.0);
            if crate::ui::chrome::window_header(ui, &palette, "Liquify") {
                canceled = true;
            }
            ui.label(
                RichText::new("Drag on the canvas to warp the picture. You can change layer opacity meanwhile.")
                    .weak()
                    .small(),
            );
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                for t in LiquifyTool::ALL {
                    if ui.selectable_label(d.tool == t, t.label()).on_hover_text(t.describe()).clicked() {
                        d.tool = t;
                    }
                }
            });
            ui.add_space(4.0);
            crate::ui::fields::slider_as(
                ui,
                "888.8 px",
                "Brush size",
                egui::Slider::new(&mut d.size, SIZE_MIN..=SIZE_MAX).text("Brush size").suffix(" px").logarithmic(true),
            );
            crate::ui::fields::slider_as(
                ui,
                "8.88",
                "Strength",
                egui::Slider::new(&mut d.strength, 0.05..=1.0).text("Strength").fixed_decimals(2),
            );
            ui.label(RichText::new(d.tool.describe()).weak().small());
            ui.add_space(8.0);
            let scope = match d.bases.len() {
                1 => "Applies to the active layer (within the selection).".to_string(),
                n => format!("Applies to {n} selected layers (within the selection)."),
            };
            ui.label(RichText::new(scope).weak().small());
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if crate::ui::widgets::small_button(ui, "Reset")
                    .on_hover_text("Take off every warp in this session. Ctrl+Z brings them back")
                    .clicked()
                {
                    reset = true;
                }
                original = ui
                    .add_enabled_ui(d.field.can_undo(), |ui| {
                        crate::ui::widgets::small_button(ui, "Show original")
                            .on_hover_text("Hold to see the picture without the warp")
                            .is_pointer_button_down_on()
                    })
                    .inner;
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(egui::Button::new("OK").fill(p.accent)).clicked() {
                        ok = true;
                    }
                    if ui.button("Cancel").clicked() {
                        canceled = true;
                    }
                });
            });
        });
    let (tool, size, strength) = (d.tool, d.size, d.strength);
    state.tool_opts.liquify_tool = tool;
    state.tool_opts.liquify_size = size;
    state.tool_opts.liquify_strength = strength;
    if original != shows_original(state) {
        show_original(state, original);
        ctx.request_repaint();
    }
    if reset {
        reset_all(state);
    }
    if ok {
        let Some(d) = state.dialogs.liquify.take() else { return };
        if let Some(e) = state.docs.iter_mut().find(|x| x.id == d.doc) {
            if d.field.is_identity() {
                e.doc.revert_working();
            } else {
                e.doc.commit("Liquify");
            }
        }
    } else if canceled || !open {
        cancel(state);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use qsketch_core::{Document, Rgba8};

    fn input(x: f32, y: f32) -> CanvasInput {
        CanvasInput {
            doc: Pt::new(x, y),
            screen: egui::pos2(x, y),
            pressure: 1.0,
            mods: egui::Modifiers::NONE,
            button: egui::PointerButton::Primary,
        }
    }

    fn stroke(state: &mut AppState, id: DocId, from: (f32, f32), to: (f32, f32)) {
        handle(state, id, CanvasEvent::Press(input(from.0, from.1)));
        handle(state, id, CanvasEvent::Drag(input(to.0, to.1)));
        handle(state, id, CanvasEvent::Release(input(to.0, to.1)));
    }

    fn pixels(state: &AppState, id: DocId) -> Vec<Rgba8> {
        let r = &state.doc(id).unwrap().doc.state().layers[0].raster;
        (0..80).map(|x| r.get_pixel(x, 40)).collect()
    }

    /// Ctrl+Z in Liquify takes back the last stroke and keeps the dialog (and
    /// the earlier strokes) up; Ctrl+Y brings it back.
    #[test]
    fn undo_steps_one_stroke_and_keeps_the_session() {
        let mut state = AppState::new(crate::settings::Settings::default());
        let mut doc = Document::new(80, 80, Some(Rgba8::WHITE), "t".to_string());
        for x in 20..30 {
            doc.state_mut().layers[0].raster.set_pixel(x, 40, Rgba8::new(255, 0, 0, 255));
        }
        doc.commit("Dot");
        let id = state.add_document(doc);
        let history = state.doc(id).unwrap().doc.history.current_id();
        let original = pixels(&state, id);
        open(&mut state);
        assert!(state.dialogs.liquify.is_some());
        assert_eq!(undo_state(&state), Some((false, false)));

        stroke(&mut state, id, (25.0, 40.0), (45.0, 40.0));
        let one = pixels(&state, id);
        assert_ne!(one, original, "the first stroke warped the picture");
        stroke(&mut state, id, (50.0, 40.0), (70.0, 40.0));
        let two = pixels(&state, id);
        assert_ne!(two, one, "the second stroke did too");
        assert_eq!(undo_state(&state), Some((true, false)));

        assert!(undo(&mut state));
        assert_eq!(pixels(&state, id), one, "only the last stroke went");
        assert!(state.dialogs.liquify.is_some(), "the session goes on");
        assert_eq!(state.doc(id).unwrap().doc.history.current_id(), history, "document history untouched");
        assert!(undo(&mut state));
        assert_eq!(pixels(&state, id), original);
        assert!(undo(&mut state), "the dialog still takes Ctrl+Z with nothing left");
        assert_eq!(pixels(&state, id), original);
        assert!(redo(&mut state));
        assert_eq!(pixels(&state, id), one);
        assert_eq!(undo_state(&state), Some((true, true)));
    }

    #[test]
    fn undo_is_not_ours_without_the_dialog() {
        let mut state = AppState::new(crate::settings::Settings::default());
        state.add_document(Document::new(8, 8, None, "t".to_string()));
        assert!(!undo(&mut state));
        assert!(!redo(&mut state));
    }

    /// A white picture with a red bar, Liquify open on it and two strokes made.
    fn at_work_on_two_strokes() -> (AppState, DocId, Vec<Rgba8>, Vec<Rgba8>) {
        let mut state = AppState::new(crate::settings::Settings::default());
        let mut doc = Document::new(80, 80, Some(Rgba8::WHITE), "t".to_string());
        for x in 20..30 {
            doc.state_mut().layers[0].raster.set_pixel(x, 40, Rgba8::new(255, 0, 0, 255));
        }
        doc.commit("Dot");
        let id = state.add_document(doc);
        let original = pixels(&state, id);
        open(&mut state);
        stroke(&mut state, id, (25.0, 40.0), (45.0, 40.0));
        stroke(&mut state, id, (50.0, 40.0), (70.0, 40.0));
        let warped = pixels(&state, id);
        assert_ne!(warped, original);
        (state, id, original, warped)
    }

    /// Edit ▸ Undo, as the app runs it.
    fn ctrl_z(state: &mut AppState) {
        if undo(state) || uncancel(state) {
            return;
        }
        if state.active_mut().is_some_and(|e| e.doc.undo()) {
            resume(state);
        }
    }

    fn set_opacity(state: &mut AppState, id: DocId, opacity: f32) {
        beneath(state, id, |state| {
            state.settle();
            let e = state.doc_mut(id).unwrap();
            e.doc.state_mut().layers[0].props.opacity = opacity;
            e.doc.commit("Layer Properties");
        });
    }

    fn new_layer(state: &mut AppState, id: DocId) {
        state.settle();
        let e = state.doc_mut(id).unwrap();
        e.doc.state_mut().add_layer("New", None);
        e.doc.commit("New Layer");
    }

    fn labels(state: &AppState, id: DocId) -> Vec<String> {
        state.doc(id).unwrap().doc.history.entries().iter().map(|e| e.label.clone()).collect()
    }

    fn is_open(state: &AppState) -> bool {
        state.dialogs.liquify.is_some()
    }

    #[test]
    fn a_change_of_opacity_keeps_the_session_and_its_work() {
        let (mut state, id, original, warped) = at_work_on_two_strokes();
        set_opacity(&mut state, id, 0.5);
        assert!(is_open(&state) && pixels(&state, id) == warped, "the warp is still up");
        assert_eq!(state.doc(id).unwrap().doc.state().layers[0].props.opacity, 0.5);
        // its undo step holds the picture as it was, not the preview
        let kept = &state.doc(id).unwrap().doc.history.current().layers[0];
        assert_eq!((kept.props.opacity, kept.raster.get_pixel(25, 40)), (0.5, original[25]));
        // it goes on: strokes, their undo, and one step at the end
        stroke(&mut state, id, (25.0, 40.0), (25.0, 60.0));
        assert_ne!(pixels(&state, id), warped);
        ctrl_z(&mut state);
        assert_eq!(pixels(&state, id), warped);
        state.settle();
        assert_eq!(labels(&state, id), ["New", "Dot", "Layer Properties", "Liquify"]);
        assert_eq!(pixels(&state, id), warped);
    }

    #[test]
    fn another_edit_lands_the_work_and_undo_goes_back_into_it() {
        let (mut state, id, original, warped) = at_work_on_two_strokes();
        new_layer(&mut state, id);
        assert!(!is_open(&state));
        assert_eq!(pixels(&state, id), warped, "nothing is lost");
        assert_eq!(labels(&state, id), ["New", "Dot", "Liquify", "New Layer"]);
        assert!(state.doc(id).unwrap().doc.is_modified());

        ctrl_z(&mut state);
        assert!(is_open(&state), "one undo is back in Liquify");
        assert_eq!(state.doc(id).unwrap().doc.state().layers.len(), 1);
        assert_eq!(pixels(&state, id), warped);
        assert_eq!(undo_state(&state), Some((true, true)));
        // strokes back and forth, then out again with Redo
        ctrl_z(&mut state);
        assert_ne!(pixels(&state, id), warped);
        ctrl_z(&mut state);
        assert_eq!(pixels(&state, id), original);
        for _ in 0..2 {
            assert!(redo(&mut state) && is_open(&state));
        }
        assert_eq!(pixels(&state, id), warped);
        assert!(redo(&mut state) && !is_open(&state));
        assert_eq!(state.doc(id).unwrap().doc.state().layers.len(), 2, "the new layer is back");
        ctrl_z(&mut state);
        assert!(is_open(&state) && pixels(&state, id) == warped);
        // a new stroke closes the way out; the steps ahead go when it lands
        stroke(&mut state, id, (25.0, 40.0), (25.0, 60.0));
        assert_eq!(undo_state(&state), Some((true, false)));
        assert!(redo(&mut state) && is_open(&state));
        state.settle();
        assert_eq!(labels(&state, id), ["New", "Dot", "Liquify"]);
    }

    #[test]
    fn undo_takes_back_a_cancel_once() {
        let (mut state, id, original, warped) = at_work_on_two_strokes();
        cancel(&mut state);
        assert!(!is_open(&state) && pixels(&state, id) == original);
        assert_eq!(undo_state(&state), Some((true, false)));
        ctrl_z(&mut state);
        assert!(is_open(&state) && pixels(&state, id) == warped);
        // canceled again with nothing new in it, it is gone, and Undo goes on
        cancel(&mut state);
        assert_eq!(undo_state(&state), None);
        ctrl_z(&mut state);
        assert!(!is_open(&state));
        assert_eq!(state.doc(id).unwrap().doc.history.cursor(), 0);
    }

    #[test]
    fn new_work_after_a_canceled_cancel_can_be_brought_back_too() {
        let (mut state, id, original, _) = at_work_on_two_strokes();
        cancel(&mut state);
        ctrl_z(&mut state);
        stroke(&mut state, id, (25.0, 40.0), (25.0, 60.0));
        let more = pixels(&state, id);
        cancel(&mut state);
        assert_eq!(pixels(&state, id), original);
        ctrl_z(&mut state);
        assert!(is_open(&state) && pixels(&state, id) == more);
    }

    #[test]
    fn an_edit_after_cancel_leaves_undo_to_that_edit() {
        let (mut state, id, original, _) = at_work_on_two_strokes();
        cancel(&mut state);
        new_layer(&mut state, id);
        assert_eq!(undo_state(&state), None);
        ctrl_z(&mut state);
        assert!(!is_open(&state) && pixels(&state, id) == original);
        assert_eq!(state.doc(id).unwrap().doc.state().layers.len(), 1);
    }

    /// A step committed without `settle` has the preview in it. The dialog
    /// goes, and undoing the step brings back the session.
    #[test]
    fn a_commit_over_the_preview_can_be_undone_into_the_session() {
        let (mut state, id, _, warped) = at_work_on_two_strokes();
        state.doc_mut(id).unwrap().doc.commit("Slice");
        let ctx = Context::default();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| show(&ui.ctx().clone(), &mut state));
        out.textures_delta.clear();
        assert!(!is_open(&state) && pixels(&state, id) == warped);
        ctrl_z(&mut state);
        assert!(is_open(&state) && pixels(&state, id) == warped);
        assert!(redo(&mut state) && !is_open(&state));
        assert_eq!(labels(&state, id)[state.doc(id).unwrap().doc.history.cursor()], "Slice");
    }

    #[test]
    fn the_history_panel_loses_neither_the_work_nor_the_steps_ahead() {
        let (mut state, id, original, warped) = at_work_on_two_strokes();
        // nothing ahead: the work is a step of its own
        make_way(&mut state, id);
        assert_eq!(labels(&state, id), ["New", "Dot", "Liquify"]);
        // steps ahead: they stay, and the session waits at its base
        state.doc_mut(id).unwrap().doc.jump_to(1);
        open(&mut state);
        stroke(&mut state, id, (25.0, 40.0), (45.0, 40.0));
        stroke(&mut state, id, (50.0, 40.0), (70.0, 40.0));
        make_way(&mut state, id);
        assert_eq!(labels(&state, id), ["New", "Dot", "Liquify"]);
        assert!(!is_open(&state) && pixels(&state, id) == original);
        state.doc_mut(id).unwrap().doc.jump_to(2);
        resume_after_jump(&mut state);
        assert!(!is_open(&state));
        state.doc_mut(id).unwrap().doc.jump_to(1);
        resume_after_jump(&mut state);
        assert!(is_open(&state) && pixels(&state, id) == warped);
    }

    #[test]
    fn the_session_goes_on_in_its_own_frame() {
        let (mut state, id, original, warped) = at_work_on_two_strokes();
        cancel(&mut state);
        let e = state.doc_mut(id).unwrap();
        e.doc.state_mut().insert_frame(1, qsketch_core::anim::NewFrame::Duplicate(0));
        e.doc.commit("New Frame");
        e.doc.set_frame(0);
        open(&mut state);
        stroke(&mut state, id, (25.0, 40.0), (45.0, 40.0));
        stroke(&mut state, id, (50.0, 40.0), (70.0, 40.0));
        crate::anim::set_frame(&mut state, id, 1, false);
        assert!(!is_open(&state) && pixels(&state, id) == original, "the other frame is as it was");
        ctrl_z(&mut state);
        assert!(is_open(&state) && state.doc(id).unwrap().doc.frame() == 0);
        assert_eq!(pixels(&state, id), warped);
    }

    /// Hold to compare: the picture as it was, with nothing else changed, and
    /// whatever happens meanwhile gets the warp.
    #[test]
    fn showing_the_original_loses_nothing() {
        let (mut state, id, original, warped) = at_work_on_two_strokes();
        show_original(&mut state, true);
        assert!(shows_original(&state) && pixels(&state, id) == original);
        show_original(&mut state, true);
        show_original(&mut state, false);
        assert!(!shows_original(&state) && pixels(&state, id) == warped);
        // an opacity change goes under it
        show_original(&mut state, true);
        set_opacity(&mut state, id, 0.5);
        assert!(shows_original(&state) && pixels(&state, id) == original);
        // undo and redo of a stroke bring the warp back up
        ctrl_z(&mut state);
        assert!(!shows_original(&state));
        show_original(&mut state, true);
        assert!(redo(&mut state) && pixels(&state, id) == warped);
        // and another edit lands the warp, not the original
        show_original(&mut state, true);
        new_layer(&mut state, id);
        assert_eq!(pixels(&state, id), warped);
        ctrl_z(&mut state);
        assert!(is_open(&state) && !shows_original(&state) && pixels(&state, id) == warped);
        show_original(&mut state, true);
        cancel(&mut state);
        assert_eq!(pixels(&state, id), original);
        ctrl_z(&mut state);
        assert_eq!(pixels(&state, id), warped);
    }

    #[test]
    fn the_brush_size_keys_are_its_own_while_it_is_open() {
        let (mut state, id, ..) = at_work_on_two_strokes();
        let size = state.dialogs.liquify.as_ref().unwrap().size;
        assert!(resize_brush(&mut state, true));
        assert!(state.dialogs.liquify.as_ref().unwrap().size > size);
        for _ in 0..200 {
            resize_brush(&mut state, false);
        }
        assert_eq!(state.dialogs.liquify.as_ref().unwrap().size, SIZE_MIN);
        for _ in 0..200 {
            resize_brush(&mut state, true);
        }
        assert_eq!(state.dialogs.liquify.as_ref().unwrap().size, SIZE_MAX);
        let other = state.add_document(Document::new(8, 8, None, "other".to_string()));
        assert!(state.active_doc == Some(other) && !resize_brush(&mut state, true), "another tab has its own brush");
        state.active_doc = Some(id);
        cancel(&mut state);
        assert!(!resize_brush(&mut state, true));
    }

    /// Ctrl+S in the middle of it: the file has the work so far, Liquify stays
    /// open, and the document is not taken for saved when it is canceled.
    #[test]
    fn saving_keeps_the_session_open() {
        let (mut state, id, original, warped) = at_work_on_two_strokes();
        state.settings.general.backups = false;
        let dir = std::env::temp_dir().join(format!("qsk-liquify-save-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.qsk");
        show_original(&mut state, true);
        assert!(crate::files::write_document(&mut state, id, &path));
        assert!(is_open(&state) && pixels(&state, id) == warped);
        let saved = qsketch_core::io::qsk::load(&path).unwrap();
        assert_eq!((0..80).map(|x| saved.layers[0].raster.get_pixel(x, 40)).collect::<Vec<_>>(), warped);
        cancel(&mut state);
        assert_eq!(pixels(&state, id), original);
        assert!(state.doc(id).unwrap().doc.is_modified(), "the file has the warp and the picture does not");
        assert!(crate::files::write_document(&mut state, id, &path));
        assert!(!state.doc(id).unwrap().doc.is_modified());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn undo_takes_back_a_reset() {
        let (mut state, id, original, warped) = at_work_on_two_strokes();
        reset_all(&mut state);
        assert!(is_open(&state) && pixels(&state, id) == original);
        assert_eq!(undo_state(&state), Some((true, false)));
        ctrl_z(&mut state);
        assert_eq!(pixels(&state, id), warped);
        assert!(redo(&mut state) && pixels(&state, id) == original);
        // after a Cancel, or another edit, the strokes are still there to go back to
        cancel(&mut state);
        for _ in 0..2 {
            ctrl_z(&mut state);
        }
        assert!(is_open(&state) && pixels(&state, id) == warped);
        reset_all(&mut state);
        new_layer(&mut state, id);
        assert_eq!(labels(&state, id), ["New", "Dot", "New Layer"], "there was no warp to land");
        for _ in 0..2 {
            ctrl_z(&mut state);
        }
        assert!(is_open(&state) && pixels(&state, id) == warped);
    }

    #[test]
    fn a_session_with_nothing_in_it_leaves_nothing() {
        let (mut state, id, original, _) = at_work_on_two_strokes();
        ctrl_z(&mut state);
        ctrl_z(&mut state);
        new_layer(&mut state, id);
        assert_eq!(labels(&state, id), ["New", "Dot", "New Layer"]);
        assert_eq!(pixels(&state, id), original);
        assert!(state.dialogs.liquify_aside.is_none());
    }

    #[test]
    fn an_edit_in_another_tab_lands_it_and_undo_there_is_its_own() {
        let (mut state, id, _, warped) = at_work_on_two_strokes();
        let other = state.add_document(Document::new(8, 8, None, "other".to_string()));
        new_layer(&mut state, other);
        assert!(!is_open(&state) && pixels(&state, id) == warped);
        ctrl_z(&mut state);
        assert!(!is_open(&state) && state.doc(other).unwrap().doc.state().layers.len() == 1);
        state.active_doc = Some(id);
        ctrl_z(&mut state);
        assert!(is_open(&state) && pixels(&state, id) == warped);
    }
}
