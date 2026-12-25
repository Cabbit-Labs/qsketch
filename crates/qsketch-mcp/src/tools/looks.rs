//! What changes how a layer looks and leaves its pixels be: layer masks, layer effects and adjustment layers. The
//! compositor draws them, so `render` and `export` show them, and a `.qsk` keeps them.

use qsketch_core::Filter;

use super::*;

/// Refuses to change a layer that is locked, by itself or by its group.
fn unlocked(s: &Session, i: usize) -> Result<()> {
    let d = s.state();
    let l = &d.layers[i];
    let group = d.ancestors(i).iter().filter_map(|g| d.layer_by_id(*g)).find(|g| g.locked());
    if let Some(by) = group.or(l.locked().then_some(l)) {
        bail!("{:?} is locked: set_layer with \"locked\": false unlocks it", by.name());
    }
    Ok(())
}

// ---- adjustment layers

/// What `add_layer` and `set_layer` take as "adjustment".
pub(super) fn adjustment_prop(what: &str) -> Value {
    json!({"description": what, "type": "object", "properties": {
        "filter": {"type": "string", "enum": filters::adjustment_ids()},
        "settings": {"type": "object", "description": "As apply_filter takes them: {\"hue\": 40}."},
    }})
}

/// The filter an "adjustment" argument asks for; `now` is the one the layer holds, which settings alone change.
pub(super) fn adjustment(s: &mut Session, v: &Value, now: Option<&Filter>) -> Result<Filter> {
    let bad =
        || anyhow!("\"adjustment\" is {{\"filter\": \"hue_saturation\", \"settings\": {{\"hue\": 40}}}}, not {v}");
    let map = v.as_object().filter(|m| !m.is_empty()).ok_or_else(bad)?;
    let known = ["filter", "settings"];
    if let Some(k) = map.keys().find(|k| !known.contains(&k.as_str())) {
        bail!("an adjustment has no {k:?}{}", crate::session::meant(k, &known));
    }
    let empty = serde_json::Map::new();
    let settings = match map.get("settings") {
        None => &empty,
        Some(v) => v.as_object().ok_or_else(bad)?,
    };
    let id = match map.get("filter") {
        None => now.map(Filter::id).ok_or_else(bad)?.to_string(),
        Some(v) => v.as_str().ok_or_else(bad)?.to_lowercase(),
    };
    let ids = filters::adjustment_ids();
    if !ids.contains(&id.as_str()) {
        bail!(
            "an adjustment layer cannot hold {id:?}{}; apply_filter runs the others on pixels",
            crate::session::meant(&id, &ids)
        );
    }
    if let Some(now) = now.filter(|f| f.id() == id) {
        return filters::changed(s, now, settings);
    }
    match filters::choose(s, &id, settings)? {
        Chosen::Core(f) => Ok(f),
        _ => bail!("an adjustment layer cannot hold {id:?}"),
    }
}

/// Makes the new, empty layer `i` an adjustment layer. As in the app it has a mask to keep the adjustment off parts
/// with: what is selected when something is, else everything.
pub(super) fn make_adjustment(d: &mut DocState, i: usize, filter: Filter) {
    let mask = d.selection.clone().unwrap_or_else(|| Arc::new(Mask::full(d.width, d.height)));
    let l = &mut d.layers[i];
    l.props.kind = LayerKind::Adjustment;
    l.props.adjustment = Some(filter);
    l.mask = Some(mask);
}

/// `set_layer`'s "adjustment" on layer `i`.
pub(super) fn set_adjustment(s: &mut Session, i: usize, v: &Value) -> Result<()> {
    let l = &s.state().layers[i];
    let Some(now) = l.props.adjustment.clone().filter(|_| l.is_adjustment()) else {
        bail!("{:?} is not an adjustment layer: add_layer with \"adjustment\" makes one", l.name());
    };
    let new = adjustment(s, v, Some(&now))?;
    s.doc.state_mut().layers[i].props.adjustment = Some(new);
    Ok(())
}

/// Refuses `set_layer`'s "adjustment" and "effects" on a locked layer, unless the same call unlocks it.
pub(super) fn may_restyle(s: &Session, a: &Args, i: usize) -> Result<()> {
    if (a.get("adjustment").is_some() || a.get("effects").is_some()) && a.flag("locked")? != Some(false) {
        unlocked(s, i)?;
    }
    Ok(())
}

// ---- masks

pub(super) const MASKS: [&str; 8] = ["add", "paint", "show", "invert", "off", "on", "apply", "remove"];
pub(super) const FROMS: [&str; 4] = ["show_all", "hide_all", "selection", "lightness"];

/// What may not run with a mask standing in for the layers: what works on the document rather than on a picture.
const NOT_ON_A_MASK: [&str; 8] =
    ["add_layer", "set_layer", "arrange_layers", "canvas", "frames", "set_palette", "select", "mask"];

/// What a pixel counts as on a mask: how light it is, as far as it is there.
fn lightness(c: Rgba8) -> u8 {
    let l = (299 * c.r as u32 + 587 * c.g as u32 + 114 * c.b as u32 + 500) / 1000;
    ((l * c.a as u32 + 127) / 255) as u8
}

fn mask_said(m: &Mask) -> String {
    let (mut shown, mut hidden, mut partly) = (0, 0, 0);
    for &v in m.data() {
        match v {
            255 => shown += 1,
            0 => hidden += 1,
            _ => partly += 1,
        }
    }
    let of = |n: usize, what: &str| (n > 0).then(|| format!("{} {what}", count(n, "pixel")));
    let parts = [of(shown, "shown"), of(hidden, "hidden"), of(partly, "partly")];
    parts.into_iter().flatten().collect::<Vec<_>>().join(", ")
}

/// The document as the drawing tools see a mask: one layer, of the masked one's name, holding the mask in grays.
fn stand_in(d: &DocState, i: usize, m: &Mask) -> DocState {
    let mut grays = Vec::with_capacity(m.data().len() * 4);
    m.data().iter().for_each(|&v| grays.extend_from_slice(&[v, v, v, 255]));
    let mut layer = Layer::new(d.layers[i].id(), d.layers[i].name(), d.width, d.height);
    layer.raster = Raster::from_rgba(d.width, d.height, &grays);
    let mut only = d.clone();
    only.layers = vec![layer];
    only.active = 0;
    // (a locked palette would make its own colors of the grays)
    only.palette_lock = false;
    only
}

/// Runs drawing calls on the mask of layer `i`, and takes what they leave as the mask.
fn paint_mask(s: &mut Session, a: &Args, i: usize, m: &Mask) -> Result<Reply> {
    let bad = || {
        anyhow!("paint needs \"calls\", drawing calls as batch takes them: [{{\"tool\": \"fill\", \"arguments\": {{\"color\": \"black\"}}}}]")
    };
    let calls = a.need("calls")?.as_array().filter(|c| !c.is_empty()).ok_or_else(bad)?;
    let before = s.state().clone();
    let name = before.layers[i].name().to_string();
    *s.doc.state_mut() = stand_in(&before, i, m);
    let mut reply = Reply::default();
    let mut lines = Vec::new();
    for (k, call) in calls.iter().enumerate() {
        let tool = call.get("tool").and_then(Value::as_str).ok_or_else(bad)?;
        if NOT_IN_BATCH.contains(&tool) || NOT_ON_A_MASK.contains(&tool) {
            bail!("call {}: {tool} does not work on a mask; draw with fill, draw_shape, draw_pixels, apply_filter and the like", k + 1);
        }
        let arguments = call.get("arguments").cloned().unwrap_or_else(|| json!({}));
        let one = s
            .run_tool(tool, &arguments)
            .with_context(|| format!("call {} of {} ({tool}) on the mask of {name:?} failed", k + 1, calls.len()))?;
        // (what the call says of "its layer" would be of the grays)
        lines.push(format!("{}. {tool}: {}", k + 1, one.text.lines().next().unwrap_or("")));
        reply.images.extend(one.images);
    }
    let painted = &s.state().layers[0].raster;
    let mut grays = Vec::with_capacity(m.data().len());
    grays.extend(painted.to_rgba().chunks_exact(4).map(|p| lightness(Rgba8::new(p[0], p[1], p[2], p[3]))));
    let new = Mask::from_gray(before.width, before.height, grays);
    let changed = new.data() != m.data();
    let said = mask_said(&new);
    *s.doc.state_mut() = before;
    if changed {
        s.doc.state_mut().layers[i].mask = Some(Arc::new(new));
        reply.step = Some("Paint Layer Mask".into());
    }
    let done = if changed { "Painted the mask" } else { "Nothing changed on the mask" };
    reply.text = format!("{done} of {name:?}: {said}.\n{}", lines.join("\n"));
    Ok(reply)
}

pub(super) fn mask(s: &mut Session, a: &Args) -> Result<Reply> {
    a.need("action")?;
    let action = a.word("action", &MASKS)?;
    let i = s.layer(a, "layer")?;
    if action != "add" && (a.get("from").is_some() || a.get("source").is_some()) {
        bail!("\"from\" and \"source\" go with \"action\": \"add\"");
    }
    if action != "paint" && a.get("calls").is_some() {
        bail!("\"calls\" goes with \"action\": \"paint\"");
    }
    let l = &s.state().layers[i];
    let (name, has, on) = (l.name().to_string(), l.mask.clone(), l.props.mask_enabled);
    if action != "show" {
        unlocked(s, i)?;
    }
    if action == "add" {
        return add_mask(s, a, i);
    }
    let Some(m) = has else { bail!("{name:?} has no mask: \"action\": \"add\" gives it one") };
    let step = |what: &str, text: String| Ok(Reply::edit(format!("{what} Layer Mask"), text));
    match action {
        "paint" => {
            if !on {
                s.notes.push("the mask is off, so render does not show this: \"action\": \"on\"".into());
            }
            paint_mask(s, a, i, &m)
        }
        "show" => {
            let before = s.state().clone();
            *s.doc.state_mut() = stand_in(&before, i, &m);
            let seen = s.run_tool("render", &json!({}));
            *s.doc.state_mut() = before;
            let off = if on { "" } else { ", off for now" };
            let text = format!("The mask of {name:?}{off} (white shows, black hides): {}", mask_said(&m));
            Ok(Reply { text, images: seen?.images, step: None })
        }
        "invert" => {
            let new = m.invert();
            let text = format!("Inverted the mask of {name:?}: {}.", mask_said(&new));
            s.doc.state_mut().layers[i].mask = Some(Arc::new(new));
            step("Invert", text)
        }
        "off" | "on" => {
            let enable = action == "on";
            if on == enable {
                bail!("the mask of {name:?} is {action} already");
            }
            s.doc.state_mut().layers[i].props.mask_enabled = enable;
            step(if enable { "Enable" } else { "Disable" }, format!("The mask of {name:?} is {action}."))
        }
        "apply" => {
            if !on {
                bail!("the mask of {name:?} is off: \"on\" first, to apply it, or \"remove\" to be rid of it");
            }
            s.paintable(i)?;
            let frames: Vec<usize> = (0..s.state().frame_count()).collect();
            s.each_cel(&[i], &frames, |d, i| {
                d.layers[i].raster = d.layers[i].masked_raster();
                Ok(())
            })?;
            s.doc.state_mut().layers[i].mask = None;
            step("Apply", format!("Applied the mask to the pixels and removed it.\n{}", s.describe(i)))
        }
        _ => {
            let l = &mut s.doc.state_mut().layers[i];
            l.mask = None;
            l.props.mask_enabled = true;
            step("Remove", format!("Removed the mask of {name:?}."))
        }
    }
}

fn add_mask(s: &mut Session, a: &Args, i: usize) -> Result<Reply> {
    let d = s.state();
    let l = &d.layers[i];
    let name = l.name().to_string();
    if l.is_group() && l.blend() == BlendMode::PassThrough {
        bail!(
            "{name:?} is a pass-through group, where a mask does nothing: set_layer with \"blend\": \"normal\" first"
        );
    }
    let (w, h) = (d.width, d.height);
    let from = match (a.get("from"), a.get("source"), &d.selection) {
        (None, Some(_), _) => "lightness",
        (None, None, Some(_)) => "selection",
        _ => a.word("from", &FROMS)?,
    };
    if a.get("source").is_some() && from != "lightness" {
        bail!("\"source\" is the layer whose lightness becomes the mask: leave it out with \"from\": {from:?}");
    }
    let (new, of) = match from {
        "show_all" => (Mask::full(w, h), "showing all".to_string()),
        "hide_all" => (Mask::new(w, h), "hiding all".to_string()),
        "selection" => {
            let m = d.selection.as_deref().ok_or_else(|| anyhow!("nothing is selected to make a mask of"))?;
            (m.clone(), "from the selection".to_string())
        }
        _ => {
            let k = match a.get("source") {
                Some(_) => s.layer(a, "source")?,
                None => i,
            };
            let source = &d.layers[k];
            if !source.owns_pixels() {
                bail!("{:?} has no pixels to take a lightness from: name one that has as \"source\"", source.name());
            }
            let grays = source.raster.to_rgba();
            let grays = grays.chunks_exact(4).map(|p| lightness(Rgba8::new(p[0], p[1], p[2], p[3]))).collect();
            (Mask::from_gray(w, h, grays), format!("from the lightness of {:?}", source.name()))
        }
    };
    if l.mask.as_ref().is_some_and(|m| !m.is_full()) {
        s.notes.push("it takes the place of the mask the layer had".into());
    }
    let text = format!("Gave {name:?} a mask {of}: {}.", mask_said(&new));
    let l = &mut s.doc.state_mut().layers[i];
    l.mask = Some(Arc::new(new));
    l.props.mask_enabled = true;
    Ok(Reply::edit("Add Layer Mask", text))
}
