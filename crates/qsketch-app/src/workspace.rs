//! Dockable workspace built on egui_dock: document tabs in the center, tool
//! and property panels around them, all draggable/floatable and persisted.

use egui::{Ui, WidgetText};
use egui_dock::widgets::tab_viewer::OnCloseResponse;
use egui_dock::{DockArea, DockState, NodeIndex, NodePath, SurfaceIndex, TabPath, TabViewer};
use serde::{Deserialize, Serialize};

use crate::panels;
use crate::settings::LayoutPreset;
use crate::state::{AppState, DocId};
use crate::ui::icons;
use crate::ui::theme::Section;

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PanelKind {
    Home,
    Document(DocId),
    Tools,
    Layers,
    History,
    Color,
    Swatches,
    Palette,
    Navigator,
    Brushes,
    BrushSettings,
    Info,
    Reference,
    Model,
    Tileset,
    Timeline,
    /// Bone tool controls: animations, key track, IK, meshes.
    Rig,
    /// What holds the canvas area open while neither Home nor a document is in
    /// it: a drawn pattern, no tab. See [`Workspace::keep_center`].
    Backdrop,
}

impl PanelKind {
    #[allow(dead_code)]
    pub const PANELS: [PanelKind; 15] = [
        PanelKind::Tools,
        PanelKind::Layers,
        PanelKind::History,
        PanelKind::Color,
        PanelKind::Swatches,
        PanelKind::Palette,
        PanelKind::Navigator,
        PanelKind::Brushes,
        PanelKind::BrushSettings,
        PanelKind::Info,
        PanelKind::Reference,
        PanelKind::Model,
        PanelKind::Tileset,
        PanelKind::Timeline,
        PanelKind::Rig,
    ];

    pub fn static_title(&self) -> &'static str {
        match self {
            PanelKind::Home => "Home",
            PanelKind::Document(_) => "Document",
            PanelKind::Tools => "Tools",
            PanelKind::Layers => "Layers",
            PanelKind::History => "History",
            PanelKind::Color => "Color",
            PanelKind::Swatches => "Swatches",
            PanelKind::Palette => "Palette",
            PanelKind::Navigator => "Navigator",
            PanelKind::Brushes => "Brushes",
            PanelKind::BrushSettings => "Brush Settings",
            PanelKind::Info => "Info",
            PanelKind::Reference => "Reference",
            PanelKind::Model => "Model",
            PanelKind::Tileset => "Tileset",
            PanelKind::Timeline => "Timeline",
            PanelKind::Rig => "Rig",
            PanelKind::Backdrop => "Canvas",
        }
    }

    /// Home and the documents: the tabs of the canvas area.
    pub fn is_center(&self) -> bool {
        matches!(self, PanelKind::Home | PanelKind::Document(_))
    }

    /// Color-coding family of the panel (`None` for documents / Home).
    pub fn section(&self) -> Option<Section> {
        match self {
            PanelKind::Home | PanelKind::Document(_) | PanelKind::Backdrop => None,
            PanelKind::Tools => Some(Section::Tools),
            PanelKind::Layers | PanelKind::History | PanelKind::Timeline | PanelKind::Rig => Some(Section::Layers),
            PanelKind::Color | PanelKind::Swatches | PanelKind::Palette | PanelKind::Tileset => Some(Section::Color),
            PanelKind::Navigator | PanelKind::Info | PanelKind::Reference | PanelKind::Model => Some(Section::View),
            PanelKind::Brushes | PanelKind::BrushSettings => Some(Section::Brush),
        }
    }

    pub fn icon(&self) -> &'static str {
        match self {
            PanelKind::Home => icons::HOUSE,
            PanelKind::Document(_) => icons::IMAGE,
            PanelKind::Tools => icons::WRENCH,
            PanelKind::Layers => icons::STACK,
            PanelKind::History => icons::CLOCK_COUNTER_CLOCKWISE,
            PanelKind::Color => icons::PALETTE,
            PanelKind::Swatches => icons::SWATCHES,
            PanelKind::Palette => icons::GRID_FOUR,
            PanelKind::Navigator => icons::COMPASS,
            PanelKind::Brushes => icons::PAINT_BRUSH_HOUSEHOLD,
            PanelKind::BrushSettings => icons::SLIDERS_HORIZONTAL,
            PanelKind::Info => icons::INFO,
            PanelKind::Reference => icons::IMAGES,
            PanelKind::Model => icons::CUBE,
            PanelKind::Tileset => icons::SQUARES_FOUR,
            PanelKind::Timeline => icons::FILM_STRIP,
            PanelKind::Rig => icons::BONE,
            PanelKind::Backdrop => icons::IMAGE,
        }
    }
}

pub struct Workspace {
    pub dock: DockState<PanelKind>,
}

/// How [`Workspace::arrange_documents`] lays the documents out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arrange {
    Tabs,
    SideBySide,
    Stacked,
    Grid,
}

impl Workspace {
    /// The arrangement for `preset`.
    pub fn layout(preset: LayoutPreset) -> DockState<PanelKind> {
        match preset {
            LayoutPreset::Qsketch => Self::default_layout(),
            LayoutPreset::Sai2 => Self::sai2_layout(),
            LayoutPreset::Photoshop => Self::photoshop_layout(),
            LayoutPreset::Aseprite => Self::aseprite_layout(),
        }
    }

    /// PaintTool SAI's two left-hand columns: navigator over layers, then
    /// color over tools over the current tool's settings; the canvas gets
    /// everything to their right.
    fn sai2_layout() -> DockState<PanelKind> {
        let mut dock = DockState::new(vec![PanelKind::Home]);
        let tree = dock.main_surface_mut();
        let [rest, col1] = tree.split_left(NodeIndex::root(), 0.095, vec![PanelKind::Navigator]);
        let [_nav, _layers] = tree.split_below(col1, 0.22, vec![PanelKind::Layers, PanelKind::History]);
        let [_canvas, col2] =
            tree.split_left(rest, 0.155, vec![PanelKind::Color, PanelKind::Swatches, PanelKind::Palette]);
        let [_color, tools] = tree.split_below(col2, 0.34, vec![PanelKind::Tools]);
        let [_tools, _settings] =
            tree.split_below(tools, 0.36, vec![PanelKind::BrushSettings, PanelKind::Brushes, PanelKind::Info]);
        dock
    }

    /// Photoshop's Essentials: a tools strip on the left; on the right a
    /// narrow column of secondary panels beside the main one (color and
    /// swatches, then navigator and brushes, then a tall layers panel).
    fn photoshop_layout() -> DockState<PanelKind> {
        let mut dock = DockState::new(vec![PanelKind::Home]);
        let tree = dock.main_surface_mut();
        let [center, _tools] = tree.split_left(NodeIndex::root(), 0.04, vec![PanelKind::Tools]);
        let [_canvas, right] =
            tree.split_right(center, 0.72, vec![PanelKind::Color, PanelKind::Swatches, PanelKind::Palette]);
        let [right, _narrow] = tree.split_left(right, 0.36, vec![PanelKind::History, PanelKind::Info]);
        let [_color, mid] = tree.split_below(right, 0.3, vec![PanelKind::Navigator, PanelKind::Brushes]);
        let [_mid, _layers] = tree.split_below(mid, 0.38, vec![PanelKind::Layers]);
        dock
    }

    /// Aseprite: the palette and color picker down the left, the tools on
    /// the right edge, and the timeline (with layers) under the canvas.
    fn aseprite_layout() -> DockState<PanelKind> {
        let mut dock = DockState::new(vec![PanelKind::Home]);
        let tree = dock.main_surface_mut();
        let [center, left] = tree.split_left(NodeIndex::root(), 0.13, vec![PanelKind::Palette, PanelKind::Swatches]);
        let [_palette, _color] = tree.split_below(left, 0.6, vec![PanelKind::Color]);
        let [center, _tools] = tree.split_right(center, 0.955, vec![PanelKind::Tools]);
        let [_canvas, _timeline] = tree.split_below(center, 0.7, vec![PanelKind::Timeline, PanelKind::Layers]);
        dock
    }

    pub fn default_layout() -> DockState<PanelKind> {
        let mut dock = DockState::new(vec![PanelKind::Home]);
        let root = NodeIndex::root();
        let tree = dock.main_surface_mut();
        // Tools strip on the left.
        let [center, _tools] = tree.split_left(root, 0.05, vec![PanelKind::Tools]);
        // Right column.
        let [_center, right_top] =
            tree.split_right(center, 0.78, vec![PanelKind::Color, PanelKind::Swatches, PanelKind::Palette]);
        let [_right_top, right_mid] =
            tree.split_below(right_top, 0.32, vec![PanelKind::Navigator, PanelKind::Brushes, PanelKind::Info]);
        let [_right_mid, _right_bottom] = tree.split_below(right_mid, 0.4, vec![PanelKind::Layers, PanelKind::History]);
        dock
    }

    pub fn new(preset: LayoutPreset) -> Self {
        Self { dock: Self::layout(preset) }
    }

    pub fn from_json(json: &str) -> Option<Self> {
        let json = numbers_for_nulls(json);
        let mut dock: DockState<PanelKind> = serde_json::from_str(&json).ok()?;
        // Documents never survive a restart.
        strip_documents(&mut dock);
        // A layout saved by an older version can be structurally broken
        // (egui_dock's `retain_tabs` rebalanced in hash order and could
        // orphan a subtree); such a tree panics when split, so start over.
        if !dock.iter_surfaces().all(|s| s.node_tree().is_none_or(tree_is_consistent)) {
            log::warn!("saved workspace layout is inconsistent; using the default layout");
            return None;
        }
        // Home may have been closed; the canvas area then holds the backdrop.
        if !dock.iter_all_tabs().any(|(_, t)| matches!(t, PanelKind::Home | PanelKind::Backdrop)) {
            dock.push_to_first_leaf(PanelKind::Home);
        }
        Some(Self { dock })
    }

    pub fn to_json(&self) -> Option<String> {
        let mut dock = self.dock.clone();
        strip_documents(&mut dock);
        serde_json::to_string(&dock).ok().map(|j| numbers_for_nulls(&j))
    }

    pub fn reset(&mut self, docs: &[DocId], preset: LayoutPreset) {
        self.dock = Self::layout(preset);
        for &d in docs {
            self.add_document(d);
        }
    }

    fn find(&self, kind: &PanelKind) -> Option<TabPath> {
        self.dock.find_tab(kind)
    }

    /// The leaf of the canvas area: the empty one waiting for a document, or
    /// the one that holds the first document, or Home.
    fn center_leaf(&self) -> Option<NodePath> {
        let find = |want: fn(&PanelKind) -> bool| self.dock.iter_all_tabs().find(|(_, t)| want(t));
        find(|t| *t == PanelKind::Backdrop)
            .or_else(|| find(|t| matches!(t, PanelKind::Document(_))))
            .or_else(|| find(|t| *t == PanelKind::Home))
            .map(|(p, _)| p.node_path())
    }

    /// Keep the canvas area open whatever tabs are in it. When the last of
    /// them has gone out of the main window (Home closed, a document dragged
    /// into a window of its own), the dock gives its space to the panels
    /// around it; `before`, the main window's tree from ahead of that, is put
    /// back with the backdrop in the tab's place. Once there is a tab in the
    /// area again the backdrop goes.
    fn keep_center(&mut self, before: Option<egui_dock::Tree<PanelKind>>) {
        if main_center_tabs(&self.dock) > 0 {
            if let Some(path) = self.find(&PanelKind::Backdrop) {
                self.dock.remove_tab(path);
            }
        } else if self.find(&PanelKind::Backdrop).is_none() {
            if let Some(mut tree) = before {
                for node in tree.iter_mut() {
                    if let Some(tab) = node.tabs_mut().and_then(|t| t.iter_mut().find(|t| t.is_center())) {
                        *tab = PanelKind::Backdrop;
                    }
                }
                *self.dock.main_surface_mut() = tree;
            }
        }
    }

    /// The Home or document tab `steps` along from the one in front, in the
    /// order the tabs are shown, wrapping around. Brings it to the front and
    /// returns it; `None` when there is nothing to step to.
    pub fn step_tab(&mut self, steps: isize, active: Option<DocId>) -> Option<PanelKind> {
        let focused = self.dock.find_active_focused().map(|(_, t)| t.clone()).filter(|t| t.is_center());
        let tabs: Vec<(PanelKind, bool)> = self
            .dock
            .iter_all_tabs()
            .filter(|(_, t)| t.is_center())
            .map(|(p, t)| {
                let front = self.dock[p.surface][p.node].get_leaf().is_some_and(|l| l.active == p.tab);
                (t.clone(), front)
            })
            .collect();
        // With the focus on a side panel: the active document if its tab is
        // in front, or whatever is.
        let at = tabs
            .iter()
            .position(|(t, _)| Some(t) == focused.as_ref())
            .or_else(|| {
                tabs.iter().position(|(t, front)| *front && active.map(PanelKind::Document).as_ref() == Some(t))
            })
            .or_else(|| tabs.iter().position(|(_, front)| *front))?;
        let to = (at as isize + steps).rem_euclid(tabs.len() as isize) as usize;
        if to == at {
            return None;
        }
        let kind = tabs[to].0.clone();
        let path = self.find(&kind)?;
        self.dock.set_focused_node_and_surface(path.node_path());
        let _ = self.dock.set_active_tab(path);
        Some(kind)
    }

    /// Open a document tab next to the other documents (or the Home tab).
    pub fn add_document(&mut self, id: DocId) {
        let kind = PanelKind::Document(id);
        if let Some(path) = self.find(&kind) {
            let _ = self.dock.set_active_tab(path);
            return;
        }
        match self.center_leaf() {
            Some(np) => {
                self.dock.set_focused_node_and_surface(np);
                self.dock.push_to_focused_leaf(kind);
            }
            None => self.dock.push_to_first_leaf(kind),
        }
        self.keep_center(None);
    }

    /// Take a document's tab out. Closing the tab in front moves to a
    /// document, never to Home (egui_dock falls back to the tab on the left,
    /// which is Home when the first document closes): the right neighbor
    /// first, then the left, then `fallback` or any document in the layout.
    pub fn remove_document(&mut self, id: DocId, fallback: Option<DocId>) {
        let Some(path) = self.find(&PanelKind::Document(id)) else { return };
        let at = path.tab.0;
        let (was_active, mut near) = match self.dock[path.surface][path.node].get_leaf() {
            Some(leaf) => {
                let near: Vec<(usize, DocId)> = leaf
                    .tabs()
                    .iter()
                    .enumerate()
                    .filter_map(|(i, t)| if let PanelKind::Document(d) = t { Some((i, *d)) } else { None })
                    .filter(|(_, d)| *d != id)
                    .collect();
                (leaf.active.0 == at, near)
            }
            None => (false, Vec::new()),
        };
        near.sort_by_key(|(i, _)| (i.abs_diff(at), *i < at));
        take_center_tab(&mut self.dock, path);
        prune_empty_surfaces(&mut self.dock);
        if !was_active || matches!(self.dock.find_active_focused(), Some((_, PanelKind::Document(_)))) {
            return;
        }
        let target = near
            .into_iter()
            .map(|(_, d)| d)
            .chain(fallback)
            .chain(
                self.dock
                    .iter_all_tabs()
                    .filter_map(|(_, t)| if let PanelKind::Document(d) = t { Some(*d) } else { None }),
            )
            .find(|d| *d != id && self.find(&PanelKind::Document(*d)).is_some());
        if let Some(d) = target {
            self.focus_document(d);
        }
    }

    pub fn focus_document(&mut self, id: DocId) {
        if let Some(path) = self.find(&PanelKind::Document(id)) {
            self.dock.set_focused_node_and_surface(path.node_path());
            let _ = self.dock.set_active_tab(path);
        }
    }

    /// Lay every open document out at once: all in one tab strip, side by
    /// side, stacked, or in a grid (rows of two). The documents are pulled
    /// out of wherever they sit (other leaves, floating windows) into the
    /// leaf that held the first document (or Home), which is then split
    /// evenly. `active` ends up as the focused document.
    pub fn arrange_documents(&mut self, docs: &[DocId], active: Option<DocId>, mode: Arrange) {
        if docs.is_empty() {
            return;
        }
        // Gather the tabs (they are all the same kind, so nothing is lost).
        for &d in docs {
            if let Some(path) = self.find(&PanelKind::Document(d)) {
                take_center_tab(&mut self.dock, path);
            }
        }
        prune_empty_surfaces(&mut self.dock);
        // The leaf that will hold the first document: Home's on the main
        // surface, or the one the last document left empty.
        let anchor = self
            .dock
            .main_surface()
            .iter()
            .enumerate()
            .find(|(_, n)| {
                n.tabs().is_some_and(|t| t.iter().any(|t| matches!(t, PanelKind::Home | PanelKind::Backdrop)))
            })
            .or_else(|| self.dock.main_surface().iter().enumerate().find(|(_, n)| n.is_leaf()))
            .map(|(i, _)| NodeIndex(i));
        let Some(anchor) = anchor else {
            for &d in docs {
                self.dock.push_to_first_leaf(PanelKind::Document(d));
            }
            return;
        };
        let tree = self.dock.main_surface_mut();
        tree[anchor].append_tab(PanelKind::Document(docs[0]));
        let rest = &docs[1..];
        match mode {
            Arrange::Tabs => {
                for &d in rest {
                    tree[anchor].append_tab(PanelKind::Document(d));
                }
            }
            Arrange::SideBySide | Arrange::Stacked => {
                // `fraction` is the share the old (left / top) leaf keeps; the
                // leaf being split spans `remaining + 1` shares, so keeping one
                // leaves the rest even.
                let mut last = anchor;
                for (i, &d) in rest.iter().enumerate() {
                    let remaining = (rest.len() - i) as f32;
                    let fraction = 1.0 / (remaining + 1.0);
                    let [_, new] = if mode == Arrange::SideBySide {
                        tree.split_right(last, fraction, vec![PanelKind::Document(d)])
                    } else {
                        tree.split_below(last, fraction, vec![PanelKind::Document(d)])
                    };
                    last = new;
                }
            }
            Arrange::Grid => {
                // Rows of two: split rows below (a split moves the old leaf
                // to a new index, which the return value reports), then each
                // row in half.
                let rows = docs.len().div_ceil(2);
                let mut row_leaves = Vec::with_capacity(rows);
                let mut cur = anchor;
                for r in 1..rows {
                    let remaining = (rows - r) as f32;
                    let [old, new] =
                        tree.split_below(cur, 1.0 / (remaining + 1.0), vec![PanelKind::Document(docs[r * 2])]);
                    row_leaves.push(old);
                    cur = new;
                }
                row_leaves.push(cur);
                for (r, &leaf) in row_leaves.iter().enumerate() {
                    if let Some(&d) = docs.get(r * 2 + 1) {
                        tree.split_right(leaf, 0.5, vec![PanelKind::Document(d)]);
                    }
                }
            }
        }
        self.keep_center(None);
        // Make each document the active tab of its leaf, then focus `active`.
        for &d in docs {
            if let Some(path) = self.find(&PanelKind::Document(d)) {
                let _ = self.dock.set_active_tab(path);
            }
        }
        if let Some(id) = active.filter(|id| docs.contains(id)).or(docs.first().copied()) {
            self.focus_document(id);
        }
    }

    /// Show a panel, re-adding it next to a sensible neighbour if it was closed.
    pub fn show_panel(&mut self, kind: PanelKind) {
        if let Some(path) = self.find(&kind) {
            let _ = self.dock.set_active_tab(path);
            return;
        }
        // Home goes back in front of the documents.
        if kind == PanelKind::Home {
            if let Some(np) = self.center_leaf() {
                if let Some(leaf) = self.dock[np.surface][np.node].get_leaf_mut() {
                    leaf.insert_tab(egui_dock::TabIndex(0), kind);
                }
                self.dock.set_focused_node_and_surface(np);
            } else {
                self.dock.push_to_first_leaf(kind);
            }
            self.keep_center(None);
            return;
        }
        // The Timeline and Rig panels share one tabbed area under the canvas:
        // whichever opens second joins the first.
        if kind == PanelKind::Rig || kind == PanelKind::Timeline {
            let other = if kind == PanelKind::Rig { PanelKind::Timeline } else { PanelKind::Rig };
            let sibling = self
                .dock
                .iter_all_tabs()
                .find(|(_, t)| **t == other)
                .map(|(p, _)| NodePath { surface: p.surface, node: p.node });
            if let Some(np) = sibling {
                self.dock.set_focused_node_and_surface(np);
                self.dock.push_to_focused_leaf(kind);
                return;
            }
        }
        // The Model panel sits beside the canvas: its point is seeing paint land on the model while painting, which a
        // floating window over the canvas hides.
        if kind == PanelKind::Model {
            if let Some(np) = self.center_leaf() {
                let [_, right] = self.dock[np.surface].split_right(np.node, 0.5, vec![kind]);
                self.dock.set_focused_node_and_surface(NodePath { surface: np.surface, node: right });
                return;
            }
        }
        // The Timeline and Rig panels run under the canvas, Aseprite style.
        if kind == PanelKind::Timeline || kind == PanelKind::Rig {
            if let Some(np) = self.center_leaf() {
                // The Rig panel is sized to its content (header, key track, one row).
                let ratio = if kind == PanelKind::Rig { 0.70 } else { 0.72 };
                let [_, below] = self.dock[np.surface].split_below(np.node, ratio, vec![kind]);
                self.dock.set_focused_node_and_surface(NodePath { surface: np.surface, node: below });
                return;
            }
        }
        let neighbour = match kind {
            PanelKind::Layers => PanelKind::History,
            PanelKind::History => PanelKind::Layers,
            PanelKind::Color => PanelKind::Swatches,
            PanelKind::Swatches => PanelKind::Color,
            PanelKind::Palette | PanelKind::Tileset => PanelKind::Swatches,
            PanelKind::Navigator | PanelKind::Brushes | PanelKind::Info | PanelKind::Reference => PanelKind::Layers,
            PanelKind::BrushSettings => PanelKind::Brushes,
            _ => PanelKind::Home,
        };
        // Brush Settings is a large editor: open it floating rather than squeezing it into a column.
        if kind != PanelKind::Tools && kind != PanelKind::BrushSettings && kind != PanelKind::Model {
            let found = self
                .dock
                .iter_all_tabs()
                .find(|(_, t)| **t == neighbour)
                .map(|(p, _)| NodePath { surface: p.surface, node: p.node });
            if let Some(np) = found {
                self.dock.set_focused_node_and_surface(np);
                self.dock.push_to_focused_leaf(kind);
                return;
            }
        }
        // Fall back to a floating window.
        let size = match kind {
            PanelKind::BrushSettings => egui::vec2(640.0, 560.0),
            // A view large enough to judge paint by.
            PanelKind::Model => egui::vec2(440.0, 560.0),
            _ => egui::vec2(260.0, 360.0),
        };
        let rect = egui::Rect::from_min_size(egui::pos2(120.0, 120.0), size);
        let surface = self.dock.add_window(vec![kind]);
        if let Some(ws) = self.dock.get_window_state_mut(surface) {
            ws.set_position(rect.min);
            ws.set_size(rect.size());
        }
    }

    /// Close a panel only when it lives on a floating window; a docked tab is
    /// part of the layout and stays put.
    /// Close a panel wherever it is docked.
    pub fn close_panel(&mut self, kind: &PanelKind) {
        if let Some(path) = self.find(kind) {
            self.dock.remove_tab(path);
            prune_empty_surfaces(&mut self.dock);
        }
    }

    pub fn close_if_floating(&mut self, kind: &PanelKind) {
        if let Some(path) = self.find(kind) {
            if !path.surface.is_main() {
                self.dock.remove_tab(path);
            }
        }
    }

    pub fn is_panel_open(&self, kind: &PanelKind) -> bool {
        self.find(kind).is_some()
    }

    /// Keep the Tools strip a fixed pixel width instead of a fraction of the
    /// window, so it doesn't balloon on wide displays. The width is what two
    /// columns of tool buttons need (the strip never holds more) plus the
    /// panel's own margins, so there is no dead space either side of them.
    fn pin_tools_width(&mut self) {
        const TOOLS_WIDTH: f32 = 66.0;
        let Some(path) = self.find(&PanelKind::Tools) else { return };
        if path.surface != SurfaceIndex::main() {
            return;
        }
        let tree = self.dock.main_surface_mut();
        let node = path.node;
        let Some(parent) = node.parent() else { return };
        let Some(egui_dock::Node::Horizontal(split)) = tree.iter_mut().nth(parent.0) else { return };
        let width = split.rect.width();
        if width <= TOOLS_WIDTH * 2.0 {
            return;
        }
        let want = if node.is_left() { TOOLS_WIDTH / width } else { 1.0 - TOOLS_WIDTH / width };
        if (split.fraction - want).abs() > 0.0005 {
            split.fraction = want;
        }
    }

    pub fn show(&mut self, ui: &mut Ui, state: &mut AppState) {
        self.pin_tools_width();
        let style = crate::ui::theme::dock_style(ui.ctx(), &state.settings.ui.palette());
        let tab_bar_height = style.tab_bar.height;
        // Only the last tab of the canvas area can leave it empty.
        let before = (main_center_tabs(&self.dock) == 1).then(|| self.dock.main_surface().clone());
        let backdrop_alone = self
            .find(&PanelKind::Backdrop)
            .is_some_and(|p| self.dock[p.surface][p.node].get_leaf().is_some_and(|l| l.tabs.len() == 1));
        let mut viewer =
            Viewer { state, tab_rects: Vec::new(), backdrop_bar: backdrop_alone.then_some(tab_bar_height) };
        DockArea::new(&mut self.dock)
            .id(egui::Id::new("qsketch_dock"))
            .style(style)
            .show_add_buttons(false)
            .show_close_buttons(true)
            .show_leaf_close_all_buttons(false)
            .show_leaf_collapse_buttons(false)
            .draggable_tabs(true)
            .show_tab_name_on_hover(false)
            .show_inside(ui, &mut viewer);
        let tab_rects = std::mem::take(&mut viewer.tab_rects);
        self.keep_center(before);
        self.new_doc_on_tab_bar_double_click(ui.ctx(), state, tab_bar_height, &tab_rects);
        // A canvas that was pressed or drawn on wins over the dock's own
        // notion of focus (which only follows clicks on tabs and plain
        // clicks in a leaf, never a drag): move the focus to that
        // document's leaf so the panels and the tab highlight agree.
        if let Some(id) = state.focus_doc_request.take() {
            if state.doc(id).is_some() {
                if let Some(path) = self.find(&PanelKind::Document(id)) {
                    self.dock.set_focused_node_and_surface(path.node_path());
                    let _ = self.dock.set_active_tab(path);
                }
                state.active_doc = Some(id);
            }
        } else if let Some((_, PanelKind::Document(id))) = self.dock.find_active_focused() {
            let id = *id;
            if state.doc(id).is_some() {
                state.active_doc = Some(id);
            }
        }
        self.snap_windows(ui.ctx(), state);
    }

    /// A double-click on the empty part of a document strip's tab bar (past
    /// the last tab) opens File > New, as in browsers and Photoshop.
    fn new_doc_on_tab_bar_double_click(
        &self,
        ctx: &egui::Context,
        state: &mut AppState,
        tab_bar_height: f32,
        tab_rects: &[egui::Rect],
    ) {
        let Some(pos) = ctx.input(|i| {
            i.pointer.button_double_clicked(egui::PointerButton::Primary).then(|| i.pointer.interact_pos()).flatten()
        }) else {
            return;
        };
        if tab_rects.iter().any(|r| r.contains(pos)) {
            return;
        }
        // A menu or popup drawn over the dock owns the click. (Floating dock
        // windows are Middle, and may hold documents themselves.)
        if ctx.layer_id_at(pos).is_some_and(|l| l.order > egui::Order::Middle) {
            return;
        }
        let hit = self.dock.iter_leaves().any(|(_, leaf)| {
            let bar = egui::Rect::from_min_size(leaf.rect.min, egui::vec2(leaf.rect.width(), tab_bar_height));
            bar.contains(pos) && leaf.tabs.iter().any(|t| matches!(t, PanelKind::Document(_)))
        });
        if hit {
            state.pending.push(crate::actions::Action::NewDocument);
        }
    }

    /// Snap floating panel windows to the screen edges after they are dropped.
    fn snap_windows(&mut self, ctx: &egui::Context, state: &AppState) {
        if !state.settings.ui.snap_windows {
            return;
        }
        let screen = ctx.content_rect();
        let d = state.settings.ui.snap_distance;
        let count = self.dock.surfaces_count();
        for i in 0..count {
            let surface = SurfaceIndex(i);
            if surface == SurfaceIndex::main() {
                continue;
            }
            let Some(ws) = self.dock.get_window_state_mut(surface) else { continue };
            if ws.dragged() {
                continue;
            }
            let r = ws.rect();
            let mut pos = r.min;
            let mut snapped = false;
            if (r.min.x - screen.min.x).abs() < d {
                pos.x = screen.min.x;
                snapped = true;
            } else if (r.max.x - screen.max.x).abs() < d {
                pos.x = screen.max.x - r.width();
                snapped = true;
            }
            if (r.min.y - screen.min.y).abs() < d {
                pos.y = screen.min.y;
                snapped = true;
            } else if (r.max.y - screen.max.y).abs() < d {
                pos.y = screen.max.y - r.height();
                snapped = true;
            }
            if snapped && (pos - r.min).length() > 0.01 {
                ws.set_position(pos);
            }
        }
    }
}

struct Viewer<'a> {
    state: &'a mut AppState,
    /// Every tab button drawn this frame, so a double-click can tell a tab
    /// from the empty tab-bar space past it.
    tab_rects: Vec<egui::Rect>,
    /// The tab bar's height while the backdrop has a leaf to itself: it draws
    /// over the bar, whose one tab stands for nothing.
    backdrop_bar: Option<f32>,
}

impl TabViewer for Viewer<'_> {
    type Tab = PanelKind;

    fn id(&mut self, tab: &mut Self::Tab) -> egui::Id {
        egui::Id::new(("qsketch_tab", tab.clone()))
    }

    fn title(&mut self, tab: &mut Self::Tab) -> WidgetText {
        match tab {
            // The Tools strip title carries a lock: click it to allow or
            // prevent rearranging tools by drag.
            PanelKind::Tools => {
                let p = self.state.settings.ui.palette();
                let locked = self.state.settings.ui.tools_locked;
                let mut job = egui::text::LayoutJob::default();
                job.append(
                    if locked { icons::LOCK_SIMPLE } else { icons::LOCK_SIMPLE_OPEN },
                    0.0,
                    egui::TextFormat {
                        font_id: egui::FontId::new(13.0, crate::ui::iconset::family()),
                        color: if locked { p.text_dim } else { p.accent },
                        ..Default::default()
                    },
                );
                job.append(
                    "Tools",
                    4.0,
                    egui::TextFormat { font_id: egui::FontId::proportional(12.5), color: p.text, ..Default::default() },
                );
                job.into()
            }
            PanelKind::Document(id) => match self.state.doc(*id) {
                // A shared canvas wears a status dot: green while others are
                // active, grey when idle, none while Leyline is not connected.
                Some(d) if d.share.as_ref().is_some_and(|s| crate::share::status_color(self.state, s).is_some()) => {
                    let p = self.state.settings.ui.palette();
                    let s = d.share.as_ref().unwrap();
                    let color = crate::share::status_color(self.state, s).unwrap();
                    let mut job = egui::text::LayoutJob::default();
                    job.append(
                        icons::CIRCLE,
                        0.0,
                        egui::TextFormat {
                            font_id: egui::FontId::new(
                                8.0,
                                egui::FontFamily::Name(crate::ui::theme::ICON_FONT_FILL.into()),
                            ),
                            color,
                            ..Default::default()
                        },
                    );
                    job.append(
                        &format!("{} {}", icons::IMAGE, d.doc.display_title()),
                        4.0,
                        egui::TextFormat {
                            font_id: egui::FontId::proportional(12.5),
                            color: p.text,
                            ..Default::default()
                        },
                    );
                    job.into()
                }
                Some(d) => format!("{} {}", icons::IMAGE, d.doc.display_title()).into(),
                None => "(closed)".into(),
            },
            other => {
                let Some(_sec) = other.section() else {
                    return format!("{} {}", other.icon(), other.static_title()).into();
                };
                // Section-colored icon, plain title text.
                let p = self.state.settings.ui.palette();
                let mut job = egui::text::LayoutJob::default();
                job.append(
                    other.icon(),
                    0.0,
                    egui::TextFormat {
                        font_id: egui::FontId::new(13.0, crate::ui::iconset::family()),
                        color: p.text_dim,
                        ..Default::default()
                    },
                );
                job.append(
                    other.static_title(),
                    4.0,
                    egui::TextFormat { font_id: egui::FontId::proportional(12.5), color: p.text, ..Default::default() },
                );
                job.into()
            }
        }
    }

    fn ui(&mut self, ui: &mut Ui, tab: &mut Self::Tab) {
        if self.state.settings.ui.texture.enabled() && !matches!(tab, PanelKind::Document(_) | PanelKind::Backdrop) {
            let p = self.state.settings.ui.palette();
            crate::ui::chrome::paint_ui(ui, &p, &self.state.settings.ui.texture);
        }
        match tab {
            PanelKind::Home => panels::home::ui(ui, self.state),
            PanelKind::Document(id) => {
                if self.state.doc(*id).is_some() {
                    crate::canvas::show(ui, self.state, *id);
                } else {
                    ui.label("This document has been closed.");
                }
            }
            PanelKind::Tools => panels::tools_panel::ui(ui, self.state),
            PanelKind::Layers => panels::layers::ui(ui, self.state),
            PanelKind::History => panels::history::ui(ui, self.state),
            PanelKind::Color => panels::color::ui(ui, self.state),
            PanelKind::Swatches => panels::swatches::ui(ui, self.state),
            PanelKind::Palette => panels::palette::ui(ui, self.state),
            PanelKind::Navigator => panels::navigator::ui(ui, self.state),
            PanelKind::Brushes => panels::brushes::ui(ui, self.state),
            PanelKind::BrushSettings => panels::brush_settings::ui(ui, self.state),
            PanelKind::Info => panels::info::ui(ui, self.state),
            PanelKind::Reference => panels::reference::ui(ui, self.state),
            PanelKind::Model => panels::model::ui(ui, self.state),
            PanelKind::Tileset => panels::tileset::ui(ui, self.state),
            PanelKind::Timeline => panels::timeline::ui(ui, self.state),
            PanelKind::Rig => panels::rig::ui(ui, self.state),
            PanelKind::Backdrop => {
                let mut rect = ui.max_rect();
                rect.min.y -= self.backdrop_bar.unwrap_or(0.0);
                ui.set_clip_rect(rect);
                // Above the tab in the hit test too, so nothing can grab it.
                ui.interact(rect, ui.id().with("backdrop"), egui::Sense::click_and_drag());
                crate::ui::backdrop::paint(ui, rect, &self.state.settings.ui.palette());
            }
        }
    }

    fn tab_style_override(&self, tab: &Self::Tab, global: &egui_dock::TabStyle) -> Option<egui_dock::TabStyle> {
        (*tab == PanelKind::Backdrop).then(|| {
            let mut s = global.clone();
            s.tab_body.inner_margin = egui::Margin::ZERO;
            s.tab_body.stroke = egui::Stroke::NONE;
            s
        })
    }

    fn on_tab_button(&mut self, tab: &mut Self::Tab, response: &egui::Response) {
        self.tab_rects.push(response.rect);
        if *tab == PanelKind::Tools {
            let locked = self.state.settings.ui.tools_locked;
            response.clone().on_hover_text(if locked {
                "Tools are locked in place. Click to unlock and drag tools to rearrange them."
            } else {
                "Tools can be dragged to rearrange. Click to lock them in place."
            });
            if response.clicked() {
                self.state.settings.ui.tools_locked = !locked;
            }
        }
        if let PanelKind::Document(id) = tab {
            if response.clicked() || response.middle_clicked() {
                self.state.active_doc = Some(*id);
                // Also move the dock's focus there: clicking the tab that is
                // already active in an unfocused leaf otherwise leaves the
                // focus (and the panels) on another document.
                self.state.focus_doc_request = Some(*id);
            }
            if response.middle_clicked() {
                self.state.close_doc_requests.push(*id);
            }
        }
    }

    fn is_closeable(&self, tab: &Self::Tab) -> bool {
        // Tools shows only a lock glyph; a close button next to it would be
        // too easy to hit. Hide it via Window > Tools instead.
        !matches!(tab, PanelKind::Backdrop | PanelKind::Tools)
    }

    fn on_close(&mut self, tab: &mut Self::Tab) -> OnCloseResponse {
        match tab {
            PanelKind::Document(id) => {
                // Route through the app so unsaved changes are confirmed.
                self.state.close_doc_requests.push(*id);
                OnCloseResponse::Ignore
            }
            PanelKind::Backdrop => OnCloseResponse::Ignore,
            _ => {
                self.state.remember_closed(crate::state::Closed::Panel(tab.clone()));
                OnCloseResponse::Close
            }
        }
    }

    fn allowed_in_windows(&self, tab: &mut Self::Tab) -> bool {
        *tab != PanelKind::Backdrop
    }

    fn clear_background(&self, tab: &Self::Tab) -> bool {
        !matches!(tab, PanelKind::Document(_))
    }

    fn scroll_bars(&self, tab: &Self::Tab) -> [bool; 2] {
        match tab {
            // History runs its own scroll area; a second one from the dock
            // put the footer behind a second scroll bar.
            PanelKind::Document(_)
            | PanelKind::Home
            | PanelKind::Backdrop
            | PanelKind::Tools
            | PanelKind::BrushSettings
            | PanelKind::History
            // Layers runs its own list scroll area too; a horizontal dock
            // scroll let the header overflow and pushed the list's scroll
            // bar off-screen.
            | PanelKind::Layers => [false, false],
            _ => [false, true],
        }
    }

    fn context_menu(&mut self, ui: &mut Ui, tab: &mut Self::Tab, _path: egui_dock::NodePath) {
        if let PanelKind::Document(id) = tab {
            let id = *id;
            if ui.button("Close").clicked() {
                self.state.close_doc_requests.push(id);
                ui.close();
            }
            if ui.button("Close Others").clicked() {
                let others: Vec<DocId> = self.state.docs.iter().map(|d| d.id).filter(|d| *d != id).collect();
                self.state.close_doc_requests.extend(others);
                ui.close();
            }
        }
    }
}

/// A leaf that was never shown (created and closed within one session)
/// carries a non-finite rect, which serde_json writes as `null` and cannot
/// read back; the rects are recomputed on the first frame, so any number will
/// do. The focus is the one thing that really is `null` when there is none.
fn numbers_for_nulls(json: &str) -> String {
    let mut json = json.replace(":null", ":0.0");
    for key in ["focused_node", "focused_surface"] {
        json = json.replace(&format!("\"{key}\":0.0"), &format!("\"{key}\":null"));
    }
    json
}

/// How many Home and document tabs the main window holds.
fn main_center_tabs(dock: &DockState<PanelKind>) -> usize {
    dock.iter_all_tabs().filter(|(p, t)| p.surface.is_main() && t.is_center()).count()
}

/// Take a Home or document tab out of the layout. The last one in the main
/// window leaves the backdrop in its place, so the canvas area stays.
fn take_center_tab(dock: &mut DockState<PanelKind>, path: TabPath) {
    let empty = dock.iter_all_tabs().any(|(_, t)| *t == PanelKind::Backdrop);
    if path.surface.is_main() && !empty && main_center_tabs(dock) == 1 {
        if let Some(tab) = dock[path.surface][path.node].tabs_mut().and_then(|t| t.get_mut(path.tab.0)) {
            *tab = PanelKind::Backdrop;
            return;
        }
    }
    dock.remove_tab(path);
}

/// Drop floating windows that hold no tabs any more. egui_dock's
/// `retain_tabs` only removes a window surface whose tree has no nodes;
/// one whose single leaf lost its tabs (a document tab floated on its own,
/// which never survives a restart) keeps the empty node, and drawing that
/// window panics inside egui_dock at the next launch.
fn prune_empty_surfaces(dock: &mut DockState<PanelKind>) {
    let populated: std::collections::HashSet<SurfaceIndex> = dock.iter_all_tabs().map(|(p, _)| p.surface).collect();
    for i in (1..dock.surfaces_count()).rev() {
        let idx = SurfaceIndex(i);
        let live = dock.get_surface(idx).is_some_and(|s| !matches!(s, egui_dock::Surface::Empty));
        if live && !populated.contains(&idx) {
            let _ = dock.remove_surface(idx);
        }
    }
}

/// Take every document tab out of the layout (documents never survive a
/// restart) one tab at a time, through `remove_tab`, which moves subtrees
/// correctly when a leaf goes; `retain_tabs` rebalances emptied leaves in
/// hash order and can leave a parent with empty children and an orphaned
/// subtree behind. Floating windows left without tabs are dropped too.
fn strip_documents(dock: &mut DockState<PanelKind>) {
    loop {
        let next = dock.iter_all_tabs().find(|(_, t)| matches!(t, PanelKind::Document(_))).map(|(p, _)| p);
        match next {
            Some(path) => take_center_tab(dock, path),
            None => break,
        }
    }
    prune_empty_surfaces(dock);
}

/// Every non-empty node other than the root has a parent that is a split,
/// and every split has two non-empty children.
fn tree_is_consistent(tree: &egui_dock::Tree<PanelKind>) -> bool {
    let nodes: Vec<&egui_dock::Node<PanelKind>> = tree.iter().collect();
    for (i, node) in nodes.iter().enumerate() {
        let idx = NodeIndex(i);
        if node.is_empty() {
            continue;
        }
        if let Some(parent) = idx.parent() {
            if !nodes.get(parent.0).is_some_and(|p| p.is_parent()) {
                return false;
            }
        }
        if node.is_parent() {
            let ok = |c: NodeIndex| nodes.get(c.0).is_some_and(|n| !n.is_empty());
            if !ok(idx.left()) || !ok(idx.right()) {
                return false;
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn docs(ws: &Workspace) -> Vec<DocId> {
        ws.dock
            .iter_all_tabs()
            .filter_map(|(_, t)| if let PanelKind::Document(d) = t { Some(*d) } else { None })
            .collect()
    }

    #[test]
    fn arrangements_keep_every_document_and_a_consistent_tree() {
        for mode in [Arrange::Tabs, Arrange::SideBySide, Arrange::Stacked, Arrange::Grid] {
            for n in 1..=5u64 {
                let mut ws = Workspace::new(LayoutPreset::default());
                let ids: Vec<DocId> = (1..=n).collect();
                for &d in &ids {
                    ws.add_document(d);
                }
                ws.arrange_documents(&ids, Some(n), mode);
                let mut got = docs(&ws);
                got.sort_unstable();
                assert_eq!(got, ids, "{mode:?} with {n} documents");
                assert!(tree_is_consistent(ws.dock.main_surface()), "{mode:?} with {n} documents");
                // Arranging again from that state must work too.
                ws.arrange_documents(&ids, Some(1), Arrange::Grid);
                assert!(tree_is_consistent(ws.dock.main_surface()), "re-arrange {mode:?} with {n}");
            }
        }
    }

    #[test]
    fn every_layout_preset_is_whole_and_takes_documents() {
        for preset in LayoutPreset::ALL {
            let mut ws = Workspace::new(preset);
            assert!(tree_is_consistent(ws.dock.main_surface()), "{preset:?}");
            for k in [PanelKind::Home, PanelKind::Tools, PanelKind::Layers, PanelKind::Color] {
                assert!(ws.dock.find_tab(&k).is_some(), "{preset:?} has {k:?}");
            }
            let ids: Vec<DocId> = (1..=3).collect();
            for &d in &ids {
                ws.add_document(d);
            }
            ws.arrange_documents(&ids, Some(1), Arrange::SideBySide);
            assert!(tree_is_consistent(ws.dock.main_surface()), "{preset:?} arranged");
            // Documents land with Home, not inside a side panel.
            let home = ws.dock.find_tab(&PanelKind::Home).unwrap();
            let doc = ws.dock.find_tab(&PanelKind::Document(1)).unwrap();
            assert_eq!(home.surface, doc.surface, "{preset:?}");
            let json = ws.to_json().unwrap();
            assert!(Workspace::from_json(&json).is_some(), "{preset:?} reloads");
        }
    }

    fn active_tab(ws: &mut Workspace) -> Option<PanelKind> {
        ws.dock.find_active_focused().map(|(_, t)| t.clone())
    }

    #[test]
    fn closing_the_front_tab_lands_on_a_document_not_home() {
        let mut ws = Workspace::new(LayoutPreset::default());
        for d in 1..=3 {
            ws.add_document(d);
        }
        // Home, 1, 2, 3: closing 1 would fall back to Home on its left.
        ws.focus_document(1);
        ws.remove_document(1, None);
        assert_eq!(active_tab(&mut ws), Some(PanelKind::Document(2)), "right neighbor");
        // The last tab has no right neighbor: the left one.
        ws.focus_document(3);
        ws.remove_document(3, None);
        assert_eq!(active_tab(&mut ws), Some(PanelKind::Document(2)), "left neighbor");
        // Nothing else open: Home is all there is.
        ws.remove_document(2, None);
        assert_eq!(active_tab(&mut ws), Some(PanelKind::Home));
    }

    /// Close Home the way the dock does when its tab's X is clicked.
    fn close_home(ws: &mut Workspace) {
        let before = (main_center_tabs(&ws.dock) == 1).then(|| ws.dock.main_surface().clone());
        let home = ws.dock.find_tab(&PanelKind::Home).unwrap();
        ws.dock.remove_tab(home);
        ws.keep_center(before);
    }

    #[test]
    fn closing_home_keeps_the_canvas_area_open() {
        for preset in LayoutPreset::ALL {
            let mut ws = Workspace::new(preset);
            let leaves = ws.dock.main_surface().iter().filter(|n| n.is_leaf()).count();
            let count = |ws: &Workspace| ws.dock.main_surface().iter().filter(|n| n.is_leaf()).count();
            close_home(&mut ws);
            assert!(ws.is_panel_open(&PanelKind::Backdrop), "{preset:?}");
            assert_eq!(count(&ws), leaves, "{preset:?}: no leaf was given away");
            // It survives a restart, with Home still closed.
            let mut ws = Workspace::from_json(&ws.to_json().unwrap()).unwrap();
            assert!(!ws.is_panel_open(&PanelKind::Home) && ws.is_panel_open(&PanelKind::Backdrop));
            // A document takes the backdrop's place, and leaves it on closing.
            ws.add_document(1);
            ws.add_document(2);
            assert!(!ws.is_panel_open(&PanelKind::Backdrop));
            assert_eq!(count(&ws), leaves);
            ws.arrange_documents(&[1, 2], Some(1), Arrange::SideBySide);
            assert_eq!(count(&ws), leaves + 1, "{preset:?}: side by side in the canvas area");
            assert!(!ws.is_panel_open(&PanelKind::Backdrop));
            // Saved with documents open: the canvas area is still there next time.
            assert!(Workspace::from_json(&ws.to_json().unwrap()).unwrap().is_panel_open(&PanelKind::Backdrop));
            ws.remove_document(1, None);
            ws.remove_document(2, None);
            assert!(ws.is_panel_open(&PanelKind::Backdrop));
            assert_eq!(count(&ws), leaves);
            // Window > Home brings Home back into it.
            ws.show_panel(PanelKind::Home);
            assert!(ws.is_panel_open(&PanelKind::Home) && !ws.is_panel_open(&PanelKind::Backdrop));
            assert_eq!(count(&ws), leaves);
            assert!(tree_is_consistent(ws.dock.main_surface()));
        }
    }

    #[test]
    fn dragging_the_last_document_out_leaves_the_canvas_area() {
        let mut ws = Workspace::new(LayoutPreset::default());
        ws.add_document(1);
        close_home(&mut ws);
        assert!(!ws.is_panel_open(&PanelKind::Backdrop), "a document is still there");
        let before = Some(ws.dock.main_surface().clone());
        let path = ws.dock.find_tab(&PanelKind::Document(1)).unwrap();
        ws.dock.remove_tab(path);
        ws.dock.add_window(vec![PanelKind::Document(1)]);
        ws.keep_center(before);
        assert!(ws.is_panel_open(&PanelKind::Backdrop));
        assert_eq!(docs(&ws), [1]);
        assert!(tree_is_consistent(ws.dock.main_surface()));
    }

    #[test]
    fn stepping_through_tabs_takes_in_home_and_wraps() {
        let mut ws = Workspace::new(LayoutPreset::default());
        assert_eq!(ws.step_tab(1, None), None, "one tab: nowhere to go");
        ws.add_document(1);
        ws.add_document(2);
        ws.focus_document(1);
        assert_eq!(ws.step_tab(1, Some(1)), Some(PanelKind::Document(2)));
        assert_eq!(ws.step_tab(1, Some(2)), Some(PanelKind::Home));
        assert_eq!(ws.step_tab(1, Some(2)), Some(PanelKind::Document(1)));
        assert_eq!(ws.step_tab(-1, Some(1)), Some(PanelKind::Home));
        // The focus on a side panel: from the document in front.
        ws.focus_document(1);
        let layers = ws.dock.find_tab(&PanelKind::Layers).unwrap();
        ws.dock.set_focused_node_and_surface(layers.node_path());
        assert_eq!(ws.step_tab(1, Some(1)), Some(PanelKind::Document(2)));
        // Home closed: only the documents.
        close_home(&mut ws);
        assert_eq!(ws.step_tab(1, Some(2)), Some(PanelKind::Document(1)));
        assert_eq!(ws.step_tab(1, Some(1)), Some(PanelKind::Document(2)));
    }

    #[test]
    fn closing_a_background_tab_leaves_the_front_tab_alone() {
        let mut ws = Workspace::new(LayoutPreset::default());
        for d in 1..=2 {
            ws.add_document(d);
        }
        let home = ws.dock.find_tab(&PanelKind::Home).unwrap();
        ws.dock.set_active_tab(home).unwrap();
        ws.remove_document(2, None);
        assert_eq!(active_tab(&mut ws), Some(PanelKind::Home), "the user was looking at Home");
        ws.focus_document(1);
        ws.add_document(3);
        ws.focus_document(1);
        ws.remove_document(3, None);
        assert_eq!(active_tab(&mut ws), Some(PanelKind::Document(1)));
    }

    #[test]
    fn closing_the_only_tab_in_a_strip_focuses_a_document_elsewhere() {
        let mut ws = Workspace::new(LayoutPreset::default());
        let ids: Vec<DocId> = (1..=2).collect();
        for &d in &ids {
            ws.add_document(d);
        }
        ws.arrange_documents(&ids, Some(1), Arrange::SideBySide);
        ws.focus_document(2);
        ws.remove_document(2, Some(1));
        assert_eq!(active_tab(&mut ws), Some(PanelKind::Document(1)));
    }

    #[test]
    fn stripping_documents_leaves_a_layout_that_reloads() {
        let mut ws = Workspace::new(LayoutPreset::default());
        let ids: Vec<DocId> = (1..=4).collect();
        for &d in &ids {
            ws.add_document(d);
        }
        ws.arrange_documents(&ids, Some(1), Arrange::Grid);
        let json = ws.to_json().unwrap();
        let reloaded = Workspace::from_json(&json).expect("layout reloads");
        assert!(docs(&reloaded).is_empty());
        assert!(tree_is_consistent(reloaded.dock.main_surface()));
        assert!(reloaded.dock.iter_all_tabs().any(|(_, t)| *t == PanelKind::Home));
        // Every panel of the default layout is still there.
        for k in [PanelKind::Tools, PanelKind::Layers, PanelKind::Color, PanelKind::Navigator] {
            assert!(reloaded.dock.find_tab(&k).is_some(), "{k:?} survived");
        }
    }
}
