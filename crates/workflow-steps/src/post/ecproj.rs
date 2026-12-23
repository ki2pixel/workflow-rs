//! Lecture et écriture minimales des projets EffectCraft (`.ecproj`).
//!
//! Le post-traitement ne doit jamais réécrire le projet brut : il lit une
//! copie en mémoire, applique éventuellement une décision, puis publie un
//! second projet `_assist.ecproj`. Les fonctions de ce module conservent
//! l'ordre des clés de `serde_json` (`preserve_order`) et la timebase
//! After Effects.

use anyhow::{bail, Context, Result};
use serde::Serialize;
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use workflow_schema::round::round_to;

/// Timebase des projets After Effects / EffectCraft.
pub const TICKS_PER_SECOND: f64 = 254_016_000_000.0;

#[derive(Debug, Clone, Serialize)]
pub struct CompMeta {
    pub id: String,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub duration: f64,
    pub n_layers: usize,
    pub n_segments: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct Keyframe {
    pub t: f64,
    pub v: [f64; 3],
}

#[derive(Debug, Clone)]
pub struct Segment {
    pub name: String,
    pub layer_id: i64,
    pub parent: Option<i64>,
    pub start: f64,
    pub end: f64,
    pub source: Option<String>,
    pub anchor: [f64; 3],
    /// Échelle horizontale (`Scale[0]`), en pourcentage.
    pub scale: f64,
    /// Échelle verticale (`Scale[1]`), en pourcentage.
    pub scale_y: f64,
    pub position: [f64; 3],
    pub position_keys: Vec<Keyframe>,
    pub scale_keys: Vec<Keyframe>,
    pub anchor_keys: Vec<Keyframe>,
    pub comp_x: f64,
    pub parent_dy: f64,
    pub null_parent: bool,
    pub parent_keyframed: bool,
    pub rotated: bool,
}

impl Segment {
    pub fn duration(&self) -> f64 {
        self.end - self.start
    }

    pub fn keyframed(&self) -> bool {
        !self.position_keys.is_empty()
            || !self.scale_keys.is_empty()
            || !self.anchor_keys.is_empty()
    }

    /// Une projection axis-aligned n'est fiable que sans rotation ni parent
    /// animé. Les appelants distinguent ainsi « hors cadre » de « non
    /// calculable ».
    pub fn projectable(&self) -> bool {
        !self.parent_keyframed
            && !self.rotated
            && self.scale.is_finite()
            && self.scale > 0.0
            && self.scale_y.is_finite()
            && self.scale_y > 0.0
    }

    /// Projette une bbox source (pixels, demi-ouverte) dans la composition.
    ///
    /// La formule reprend celle de A1/A5 :
    /// `comp = position + parent_offset + (source - anchor) * scale / 100`.
    /// Un parent animé n'est pas interpolé : on retourne `None` plutôt que de
    /// produire une visibilité fausse.
    pub fn project_bbox(&self, bbox: [f64; 4], time: f64) -> Option<[f64; 4]> {
        if !self.projectable() {
            return None;
        }
        let position = interpolate_keys(&self.position_keys, self.position, time);
        let anchor = interpolate_keys(&self.anchor_keys, self.anchor, time);
        let scales = interpolate_keys(&self.scale_keys, [self.scale, self.scale_y, 0.0], time);
        let scale_x = scales[0] / 100.0;
        let scale_y = scales[1] / 100.0;
        if !scale_x.is_finite() || !scale_y.is_finite() || scale_x <= 0.0 || scale_y <= 0.0 {
            return None;
        }
        let parent_dx = self.comp_x - self.position[0];
        let comp_x = position[0] + parent_dx;
        let comp_y = position[1] + self.parent_dy;
        let points = [
            (bbox[0], bbox[1]),
            (bbox[2], bbox[1]),
            (bbox[2], bbox[3]),
            (bbox[0], bbox[3]),
        ]
        .map(|(x, y)| {
            (
                comp_x + (x - anchor[0]) * scale_x,
                comp_y + (y - anchor[1]) * scale_y,
            )
        });
        let mut x0 = f64::INFINITY;
        let mut y0 = f64::INFINITY;
        let mut x1 = f64::NEG_INFINITY;
        let mut y1 = f64::NEG_INFINITY;
        for (x, y) in points {
            if !x.is_finite() || !y.is_finite() {
                return None;
            }
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x);
            y1 = y1.max(y);
        }
        Some([x0, y0, x1, y1])
    }
}

/// Interpolation linéaire des clés d'une propriété de transformation.
fn interpolate_keys(keys: &[Keyframe], base: [f64; 3], time: f64) -> [f64; 3] {
    if keys.is_empty() {
        return base;
    }
    let mut sorted = keys.to_vec();
    sorted.sort_by(|left, right| left.t.total_cmp(&right.t));
    if time <= sorted[0].t {
        return sorted[0].v;
    }
    if time >= sorted[sorted.len() - 1].t {
        return sorted[sorted.len() - 1].v;
    }
    for pair in sorted.windows(2) {
        let (left, right) = (&pair[0], &pair[1]);
        if time < left.t || time > right.t {
            continue;
        }
        let span = right.t - left.t;
        if span <= 0.0 {
            return right.v;
        }
        let ratio = (time - left.t) / span;
        return [
            left.v[0] + (right.v[0] - left.v[0]) * ratio,
            left.v[1] + (right.v[1] - left.v[1]) * ratio,
            left.v[2] + (right.v[2] - left.v[2]) * ratio,
        ];
    }
    base
}

pub fn load(path: &Path) -> Result<Value> {
    let bytes =
        std::fs::read(path).with_context(|| format!("lecture du projet {}", path.display()))?;
    let value: Value = serde_json::from_slice(&bytes)
        .with_context(|| format!("projet JSON invalide {}", path.display()))?;
    if !value.is_object() {
        bail!("projet invalide (objet JSON attendu): {}", path.display());
    }
    Ok(value)
}

pub fn comp_id(doc: &Value) -> Result<String> {
    let items = doc
        .get("items")
        .and_then(Value::as_object)
        .context("projet sans objet items")?;
    let mut best: Option<(usize, String)> = None;
    for (id, item) in items {
        let Some(kind) = item.get("kind") else {
            continue;
        };
        if kind.get("type").and_then(Value::as_str) != Some("Comp") {
            continue;
        }
        let count = kind
            .get("layers")
            .and_then(Value::as_array)
            .map(|layers| {
                layers
                    .iter()
                    .filter(|layer| {
                        layer_name(layer).is_some_and(|name| name.starts_with("Segment"))
                    })
                    .count()
            })
            .unwrap_or(0);
        if best.as_ref().is_none_or(|(current, _)| count > *current) {
            best = Some((count, id.clone()));
        }
    }
    best.map(|(_, id)| id)
        .context("aucune composition dans le projet")
}

pub fn comp(doc: &Value) -> Result<&Value> {
    let id = comp_id(doc)?;
    doc.get("items")
        .and_then(|items| items.get(&id))
        .and_then(|item| item.get("kind"))
        .context("composition introuvable")
}

pub fn comp_mut(doc: &mut Value) -> Result<&mut Value> {
    let id = comp_id(doc)?;
    doc.get_mut("items")
        .and_then(|items| items.get_mut(&id))
        .and_then(|item| item.get_mut("kind"))
        .context("composition introuvable")
}

pub fn comp_meta(doc: &Value) -> Result<CompMeta> {
    let id = comp_id(doc)?;
    let comp = comp(doc)?;
    let width = comp
        .get("width")
        .and_then(Value::as_u64)
        .context("composition sans largeur")? as u32;
    let height = comp
        .get("height")
        .and_then(Value::as_u64)
        .context("composition sans hauteur")? as u32;
    let fps = comp
        .get("frame_rate")
        .and_then(|rate| {
            let num = rate.get("num").and_then(Value::as_f64)?;
            let den = rate.get("den").and_then(Value::as_f64)?;
            (den != 0.0).then_some(num / den)
        })
        .unwrap_or(0.0);
    let duration = comp
        .get("duration")
        .and_then(Value::as_f64)
        .map(|ticks| ticks / TICKS_PER_SECOND)
        .unwrap_or(0.0);
    let layers = comp
        .get("layers")
        .and_then(Value::as_array)
        .context("composition sans calques")?;
    Ok(CompMeta {
        id,
        width,
        height,
        fps,
        duration,
        n_layers: layers.len(),
        n_segments: layers
            .iter()
            .filter(|layer| layer_name(layer).is_some_and(|name| name.starts_with("Segment")))
            .count(),
    })
}

pub fn segments(doc: &Value) -> Result<Vec<Segment>> {
    let comp = comp(doc)?;
    let items = doc
        .get("items")
        .and_then(Value::as_object)
        .context("projet sans objet items")?;
    let layers = comp
        .get("layers")
        .and_then(Value::as_array)
        .context("composition sans calques")?;
    let mut out = Vec::new();
    for layer in layers {
        let Some(name) = layer_name(layer) else {
            continue;
        };
        if !name.starts_with("Segment") {
            continue;
        }
        let Some(transform) = transform(layer) else {
            continue;
        };
        let anchor = transform_prop(layer, "Anchor Point")
            .and_then(vec3)
            .context("Segment sans Anchor Point")?;
        let position = transform_prop(layer, "Position")
            .and_then(vec3)
            .context("Segment sans Position")?;
        let scale_values = transform_prop(layer, "Scale")
            .and_then(vec3)
            .context("Segment sans Scale")?;
        let scale = scale_values[0];
        let scale_y = scale_values[1];
        let _ = transform;
        let start = layer
            .get("in_point")
            .and_then(Value::as_f64)
            .map(|ticks| ticks / TICKS_PER_SECOND)
            .unwrap_or(0.0);
        let end = layer
            .get("out_point")
            .and_then(Value::as_f64)
            .map(|ticks| ticks / TICKS_PER_SECOND)
            .unwrap_or(0.0);
        let source = layer
            .get("source")
            .and_then(|source| source.get("item"))
            .and_then(as_i64)
            .and_then(|item_id| items.get(&item_id.to_string()))
            .and_then(|item| item.get("name"))
            .and_then(Value::as_str)
            .map(str::to_string);
        let parent = parent_info(comp, layer);
        let position_keys = transform_prop(layer, "Position")
            .map(keys)
            .unwrap_or_default();
        let scale_keys = transform_prop(layer, "Scale").map(keys).unwrap_or_default();
        let anchor_keys = transform_prop(layer, "Anchor Point")
            .map(keys)
            .unwrap_or_default();
        let rotated = transform_prop(layer, "Rotation").is_some_and(rotation_is_active);
        out.push(Segment {
            name: name.to_string(),
            layer_id: layer.get("id").and_then(as_i64).unwrap_or(0),
            parent: layer.get("parent").and_then(as_i64),
            start,
            end,
            source,
            anchor,
            scale,
            scale_y,
            position,
            position_keys,
            scale_keys,
            anchor_keys,
            comp_x: position[0] + parent.dx,
            parent_dy: parent.dy,
            null_parent: parent.null_parent,
            parent_keyframed: parent.keyframed,
            rotated,
        });
    }
    out.sort_by(|a, b| {
        a.start
            .total_cmp(&b.start)
            .then(a.end.total_cmp(&b.end))
            .then(a.name.cmp(&b.name))
    });
    Ok(out)
}

struct ParentInfo {
    dx: f64,
    dy: f64,
    null_parent: bool,
    keyframed: bool,
}

impl Default for ParentInfo {
    fn default() -> Self {
        Self {
            dx: 0.0,
            dy: 0.0,
            null_parent: false,
            keyframed: false,
        }
    }
}

fn parent_info(comp: &Value, layer: &Value) -> ParentInfo {
    let Some(parent_id) = layer.get("parent").and_then(as_i64) else {
        return ParentInfo::default();
    };
    let Some(parent) = comp
        .get("layers")
        .and_then(Value::as_array)
        .and_then(|layers| {
            layers
                .iter()
                .find(|candidate| candidate.get("id").and_then(as_i64) == Some(parent_id))
        })
    else {
        return ParentInfo::default();
    };
    let null_parent = parent
        .get("source")
        .and_then(|source| source.get("type"))
        .and_then(Value::as_str)
        == Some("Null");
    let Some(_) = transform(parent) else {
        return ParentInfo {
            null_parent,
            ..ParentInfo::default()
        };
    };
    let position = transform_prop(parent, "Position")
        .and_then(vec3)
        .unwrap_or([0.0; 3]);
    let anchor = transform_prop(parent, "Anchor Point")
        .and_then(vec3)
        .unwrap_or([0.0; 3]);
    let scale_values = transform_prop(parent, "Scale")
        .and_then(vec3)
        .unwrap_or([100.0, 100.0, 0.0]);
    let scale_x = scale_values[0] / 100.0;
    let scale_y = scale_values[1] / 100.0;
    let mut keyframed = (scale_x - 1.0).abs() > 1e-6
        || (scale_y - 1.0).abs() > 1e-6
        || transform_prop(parent, "Position")
            .map(|prop| !keys(prop).is_empty())
            .unwrap_or(false)
        || transform_prop(parent, "Scale")
            .map(|prop| !keys(prop).is_empty())
            .unwrap_or(false)
        || transform_prop(parent, "Anchor Point")
            .map(|prop| !keys(prop).is_empty())
            .unwrap_or(false);
    if let Some(prop) = transform_prop(parent, "Rotation") {
        keyframed |= rotation_is_active(prop);
    }
    ParentInfo {
        dx: (position[0] - anchor[0]) * scale_x,
        dy: (position[1] - anchor[1]) * scale_y,
        null_parent,
        keyframed,
    }
}

pub fn project_stem(project: &Path, segments: &[Segment]) -> String {
    if let Some(source) = segments
        .iter()
        .find_map(|segment| segment.source.as_deref())
        .filter(|source| !source.is_empty())
    {
        if let Some(stem) = Path::new(source).file_stem().and_then(|stem| stem.to_str()) {
            return stem.to_string();
        }
    }
    let stem = project
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("projet");
    stem.strip_suffix("_9x16").unwrap_or(stem).to_string()
}

pub fn assist_path(project: &Path, suffix: &str) -> Result<PathBuf> {
    if suffix.is_empty() {
        bail!("suffixe de projet assisté vide");
    }
    let stem = project
        .file_stem()
        .and_then(|stem| stem.to_str())
        .context("nom de projet non UTF-8")?;
    if stem.ends_with(suffix) {
        bail!("le projet {} est déjà un projet assisté", project.display());
    }
    let extension = project
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or("ecproj");
    Ok(project.with_file_name(format!("{stem}{suffix}.{extension}")))
}

pub fn save_bytes(doc: &Value) -> Result<Vec<u8>> {
    serde_json::to_vec(doc).context("sérialisation du projet")
}

pub fn transform(layer: &Value) -> Option<&Value> {
    layer
        .get("props")?
        .get("children")?
        .as_array()?
        .iter()
        .find(|child| child.get("name").and_then(Value::as_str) == Some("Transform"))
}

pub fn transform_mut(layer: &mut Value) -> Option<&mut Value> {
    layer
        .get_mut("props")?
        .get_mut("children")?
        .as_array_mut()?
        .iter_mut()
        .find(|child| child.get("name").and_then(Value::as_str) == Some("Transform"))
}

pub fn transform_prop<'a>(layer: &'a Value, name: &str) -> Option<&'a Value> {
    transform(layer)?
        .get("children")?
        .as_array()?
        .iter()
        .find(|child| child.get("name").and_then(Value::as_str) == Some(name))
}

pub fn transform_prop_mut<'a>(layer: &'a mut Value, name: &str) -> Option<&'a mut Value> {
    transform_mut(layer)?
        .get_mut("children")?
        .as_array_mut()?
        .iter_mut()
        .find(|child| child.get("name").and_then(Value::as_str) == Some(name))
}

pub fn set_transform(
    layer: &mut Value,
    anchor: [f64; 3],
    position: [f64; 3],
    scale: f64,
) -> Result<()> {
    set_prop_vec(layer, "Anchor Point", anchor)?;
    set_prop_vec(layer, "Position", position)?;
    set_prop_vec(layer, "Scale", [scale, scale, 0.0])?;
    Ok(())
}

pub fn set_position_y(layer: &mut Value, y: f64) -> Result<()> {
    let prop = transform_prop_mut(layer, "Position").context("calque sans Position")?;
    let value = prop.get_mut("value").context("Position sans valeur")?;
    let vector = value
        .get_mut("v")
        .and_then(Value::as_array_mut)
        .context("Position sans vecteur")?;
    if vector.len() < 2 {
        bail!("Position invalide");
    }
    vector[1] = json!(y);
    Ok(())
}

pub fn set_scale(layer: &mut Value, scale: f64) -> Result<()> {
    set_prop_vec(layer, "Scale", [scale, scale, 0.0])
}

fn set_prop_vec(layer: &mut Value, name: &str, vector: [f64; 3]) -> Result<()> {
    let prop =
        transform_prop_mut(layer, name).with_context(|| format!("calque sans propriété {name}"))?;
    let value = prop
        .get_mut("value")
        .with_context(|| format!("{name} sans valeur"))?;
    value["v"] = json!([vector[0], vector[1], vector[2]]);
    Ok(())
}

pub fn keys(prop: &Value) -> Vec<Keyframe> {
    prop.get("keys")
        .and_then(Value::as_array)
        .map(|keys| {
            keys.iter()
                .filter_map(|key| {
                    let t = key.get("time").and_then(Value::as_f64)? / TICKS_PER_SECOND;
                    let v = read_vec3(key.get("value")?.get("v")?)?;
                    Some(Keyframe { t, v })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Une rotation AE est un scalaire, pas un vecteur : elle doit être lue
/// avant `vec3` pour ne pas être confondue avec une rotation nulle.
fn rotation_is_active(prop: &Value) -> bool {
    if prop
        .get("keys")
        .and_then(Value::as_array)
        .is_some_and(|keys| !keys.is_empty())
    {
        return true;
    }
    let Some(vector) = prop.get("value").and_then(|value| value.get("v")) else {
        return false;
    };
    if let Some(scalar) = vector.as_f64() {
        return scalar.abs() > 1e-6;
    }
    vector
        .as_array()
        .and_then(|array| array.first())
        .and_then(Value::as_f64)
        .is_some_and(|angle| angle.abs() > 1e-6)
}

/// Lit un vecteur AE à 2 ou 3 composantes ; une propriété 2D `[x, y]` est
/// complétée avec `z = 0`. Les keyframes 2D ne doivent pas être ignorées.
fn read_vec3(value: &Value) -> Option<[f64; 3]> {
    let vector = value.as_array()?;
    if vector.len() < 2 {
        return None;
    }
    let x = vector[0].as_f64()?;
    let y = vector[1].as_f64()?;
    let z = match vector.get(2) {
        Some(value) => value.as_f64()?,
        None => 0.0,
    };
    Some([x, y, z])
}

pub fn vec3(prop: &Value) -> Option<[f64; 3]> {
    read_vec3(prop.get("value")?.get("v")?)
}

pub fn layer_name(layer: &Value) -> Option<&str> {
    layer.get("name").and_then(Value::as_str)
}

pub fn layer_by_id(comp: &Value, id: i64) -> Option<&Value> {
    comp.get("layers")
        .and_then(Value::as_array)?
        .iter()
        .find(|layer| layer.get("id").and_then(as_i64) == Some(id))
}

pub fn max_layer_id(comp: &Value) -> i64 {
    comp.get("layers")
        .and_then(Value::as_array)
        .map(|layers| {
            layers
                .iter()
                .filter_map(|layer| layer.get("id").and_then(as_i64))
                .max()
                .unwrap_or(0)
        })
        .unwrap_or(0)
}

pub fn max_uid(value: &Value) -> i64 {
    fn walk(value: &Value, max: &mut i64) {
        match value {
            Value::Object(map) => {
                if let Some(uid) = map.get("uid").and_then(as_i64) {
                    *max = (*max).max(uid);
                }
                for child in map.values() {
                    walk(child, max);
                }
            }
            Value::Array(array) => {
                for child in array {
                    walk(child, max);
                }
            }
            _ => {}
        }
    }
    let mut max = 0;
    walk(value, &mut max);
    max
}

pub fn offset_uids(value: &mut Value, offset: i64) {
    match value {
        Value::Object(map) => {
            if let Some(uid) = map.get("uid").and_then(as_i64) {
                map.insert("uid".into(), json!(uid + offset));
            }
            for child in map.values_mut() {
                offset_uids(child, offset);
            }
        }
        Value::Array(array) => {
            for child in array {
                offset_uids(child, offset);
            }
        }
        _ => {}
    }
}

pub fn find_item_by_name<'a>(
    doc: &'a Value,
    name: &str,
    kind_type: &str,
) -> Option<(i64, &'a Value)> {
    let items = doc.get("items")?.as_object()?;
    for (id, item) in items {
        if item.get("name").and_then(Value::as_str) != Some(name) {
            continue;
        }
        if item
            .get("kind")
            .and_then(|kind| kind.get("type"))
            .and_then(Value::as_str)
            != Some(kind_type)
        {
            continue;
        }
        if let Ok(id) = id.parse::<i64>() {
            return Some((id, item));
        }
    }
    None
}

pub fn duration_ticks(meta: &CompMeta) -> i64 {
    round_to(meta.duration * TICKS_PER_SECOND, 0) as i64
}

pub fn as_i64(value: &Value) -> Option<i64> {
    value
        .as_i64()
        .or_else(|| value.as_u64().and_then(|value| i64::try_from(value).ok()))
}

pub fn map_get_f64(map: &Map<String, Value>, key: &str) -> Option<f64> {
    map.get(key).and_then(Value::as_f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project() -> Value {
        json!({
            "items": {
                "1": {"name": "clip.mp4", "kind": {"type": "Footage", "width": 1920, "height": 1080}},
                "2": {
                    "name": "Comp",
                    "kind": {
                        "type": "Comp",
                        "width": 1080,
                        "height": 1920,
                        "frame_rate": {"num": 25, "den": 1},
                        "duration": 2540160000000_i64,
                        "layers": [
                            {
                                "id": 10,
                                "name": "Null Segments",
                                "source": {"type": "Null"},
                                "props": {"children": [{"name": "Transform", "children": [
                                    {"name": "Anchor Point", "value": {"v": [50.0, 50.0, 0.0]}},
                                    {"name": "Position", "value": {"v": [540.0, 0.0, 0.0]}},
                                    {"name": "Scale", "value": {"v": [100.0, 100.0, 100.0]}}
                                ]}]}
                            },
                            {
                                "id": 11,
                                "name": "Segment 1",
                                "parent": 10,
                                "in_point": 0,
                                "out_point": 2540160000000_i64,
                                "source": {"type": "Footage", "item": 1},
                                "props": {"children": [{"name": "Transform", "children": [
                                    {"name": "Anchor Point", "value": {"v": [960.0, 0.0, 0.0]}},
                                    {"name": "Position", "value": {"v": [540.0, 0.0, 0.0]}},
                                    {"name": "Scale", "value": {"v": [180.0, 180.0, 0.0]}}
                                ]}]}
                            }
                        ]
                    }
                }
            }
        })
    }

    #[test]
    fn parses_comp_segments_and_parent_offset() {
        let doc = project();
        let meta = comp_meta(&doc).unwrap();
        assert_eq!((meta.width, meta.height), (1080, 1920));
        assert_eq!(meta.n_segments, 1);
        let segments = segments(&doc).unwrap();
        assert_eq!(segments.len(), 1);
        assert_eq!(segments[0].source.as_deref(), Some("clip.mp4"));
        assert!(segments[0].null_parent);
        assert_eq!(segments[0].comp_x, 1030.0);
        assert_eq!(segments[0].parent_dy, -50.0);
    }

    #[test]
    fn project_bbox_uses_parent_offset_and_scale() {
        let doc = project();
        let segments = segments(&doc).unwrap();
        let bbox = segments[0]
            .project_bbox([900.0, 0.0, 1020.0, 100.0], 0.0)
            .unwrap();
        assert!((bbox[0] - 922.0).abs() < 1e-9);
        assert!((bbox[1] + 50.0).abs() < 1e-9);
        assert!((bbox[2] - 1138.0).abs() < 1e-9);
        assert!((bbox[3] - 130.0).abs() < 1e-9);
    }

    #[test]
    fn project_bbox_interpolates_position_keys() {
        let doc = project();
        let mut segment = segments(&doc).unwrap().remove(0);
        segment.position_keys = vec![
            Keyframe {
                t: 0.0,
                v: [540.0, 0.0, 0.0],
            },
            Keyframe {
                t: 10.0,
                v: [900.0, 0.0, 0.0],
            },
        ];
        let middle = segment.project_bbox([960.0, 0.0, 960.0, 1.0], 5.0).unwrap();
        assert!((middle[0] - 1210.0).abs() < 1e-9);
        let end = segment
            .project_bbox([960.0, 0.0, 960.0, 1.0], 10.0)
            .unwrap();
        assert!((end[0] - 1390.0).abs() < 1e-9);
    }

    #[test]
    fn project_bbox_refuses_an_animated_parent() {
        let doc = project();
        let mut segment = segments(&doc).unwrap().remove(0);
        segment.parent_keyframed = true;
        assert!(segment
            .project_bbox([0.0, 0.0, 100.0, 100.0], 0.0)
            .is_none());
    }

    #[test]
    fn scalar_rotation_is_detected_and_refused() {
        let mut doc = project();
        let layers = doc["items"]["2"]["kind"]["layers"].as_array_mut().unwrap();
        let segment = layers
            .iter_mut()
            .find(|layer| {
                layer["name"]
                    .as_str()
                    .is_some_and(|name| name.starts_with("Segment"))
            })
            .unwrap();
        for child in segment["props"]["children"].as_array_mut().unwrap() {
            if child["name"] == "Transform" {
                child["children"].as_array_mut().unwrap().push(json!({
                    "name": "Rotation",
                    "value": {"t": "Scalar", "v": 45.0}
                }));
            }
        }
        let segment = segments(&doc).unwrap().remove(0);
        assert!(segment.rotated);
        assert!(segment
            .project_bbox([0.0, 0.0, 100.0, 100.0], 0.0)
            .is_none());
    }

    #[test]
    fn assist_name_appends_suffix_before_extension() {
        let path = Path::new("/tmp/Voisins_9x16.ecproj");
        let assist = assist_path(path, "_assist").unwrap();
        assert_eq!(assist, Path::new("/tmp/Voisins_9x16_assist.ecproj"));
        assert!(assist_path(Path::new("/tmp/Voisins_9x16_assist.ecproj"), "_assist").is_err());
    }

    #[test]
    fn project_stem_prefers_segment_source() {
        let doc = project();
        let segments = segments(&doc).unwrap();
        assert_eq!(
            project_stem(Path::new("/tmp/autre_9x16.ecproj"), &segments),
            "clip"
        );
        assert_eq!(
            project_stem(Path::new("/tmp/autre_9x16.ecproj"), &[]),
            "autre"
        );
    }

    #[test]
    fn parses_2d_properties_and_keyframes() {
        let mut doc = project();
        let layers = doc["items"]["2"]["kind"]["layers"].as_array_mut().unwrap();
        let segment = layers
            .iter_mut()
            .find(|layer| layer["name"] == "Segment 1")
            .unwrap();
        for child in segment["props"]["children"].as_array_mut().unwrap() {
            if child["name"] != "Transform" {
                continue;
            }
            for prop in child["children"].as_array_mut().unwrap() {
                match prop["name"].as_str() {
                    Some("Anchor Point") => prop["value"]["v"] = json!([960.0, 0.0]),
                    Some("Position") => {
                        prop["value"]["v"] = json!([540.0, 0.0]);
                        prop["keys"] = json!([
                            {"time": 0, "value": {"v": [540.0, 0.0]}},
                            {"time": 2540160000000_i64, "value": {"v": [900.0, 0.0]}}
                        ]);
                    }
                    Some("Scale") => prop["value"]["v"] = json!([180.0, 120.0]),
                    _ => {}
                }
            }
        }
        let segment = segments(&doc).unwrap().remove(0);
        assert_eq!(segment.anchor, [960.0, 0.0, 0.0]);
        assert_eq!(segment.position, [540.0, 0.0, 0.0]);
        assert_eq!(segment.scale, 180.0);
        assert_eq!(segment.scale_y, 120.0);
        assert_eq!(segment.position_keys.len(), 2);
        assert_eq!(segment.position_keys[1].v, [900.0, 0.0, 0.0]);
    }

    #[test]
    fn project_bbox_uses_distinct_scale_y() {
        let mut doc = project();
        let layers = doc["items"]["2"]["kind"]["layers"].as_array_mut().unwrap();
        let segment = layers
            .iter_mut()
            .find(|layer| layer["name"] == "Segment 1")
            .unwrap();
        for child in segment["props"]["children"].as_array_mut().unwrap() {
            if child["name"] != "Transform" {
                continue;
            }
            for prop in child["children"].as_array_mut().unwrap() {
                if prop["name"] == "Scale" {
                    prop["value"]["v"] = json!([180.0, 100.0]);
                }
            }
        }
        let segment = segments(&doc).unwrap().remove(0);
        assert_eq!(segment.scale_y, 100.0);
        let bbox = segment
            .project_bbox([900.0, 0.0, 1020.0, 100.0], 0.0)
            .unwrap();
        assert!((bbox[0] - 922.0).abs() < 1e-9);
        assert!((bbox[2] - 1138.0).abs() < 1e-9);
        assert!((bbox[1] + 50.0).abs() < 1e-9);
        assert!((bbox[3] - 50.0).abs() < 1e-9);
    }

    #[test]
    fn parent_without_transform_keeps_actual_null_flag() {
        let mut doc = project();
        let layers = doc["items"]["2"]["kind"]["layers"].as_array_mut().unwrap();
        layers[0]["props"]["children"] = json!([]);
        let segment = segments(&doc).unwrap().remove(0);
        assert!(segment.null_parent);
        assert_eq!(segment.parent_dy, 0.0);

        let mut footage_doc = project();
        let layers = footage_doc["items"]["2"]["kind"]["layers"]
            .as_array_mut()
            .unwrap();
        layers[0]["source"]["type"] = json!("Footage");
        layers[0]["props"]["children"] = json!([]);
        let segment = segments(&footage_doc).unwrap().remove(0);
        assert!(!segment.null_parent);
    }

    #[test]
    fn vec3_accepts_two_component_vectors() {
        let prop = json!({"value": {"v": [12.5, -3.0]}});
        assert_eq!(vec3(&prop), Some([12.5, -3.0, 0.0]));
        let prop = json!({"value": {"v": [12.5, -3.0, 4.0]}});
        assert_eq!(vec3(&prop), Some([12.5, -3.0, 4.0]));
    }

    #[test]
    fn set_transform_preserves_other_properties() {
        let mut doc = project();
        let comp = comp_mut(&mut doc).unwrap();
        let layer = comp["layers"].as_array_mut().unwrap().get_mut(1).unwrap();
        set_transform(layer, [960.0, 0.0, 0.0], [540.0, 171.0, 0.0], 84.0).unwrap();
        assert_eq!(
            transform_prop(layer, "Scale").and_then(vec3).unwrap()[0],
            84.0
        );
        assert_eq!(
            transform_prop(layer, "Position").and_then(vec3).unwrap()[1],
            171.0
        );
    }
}
