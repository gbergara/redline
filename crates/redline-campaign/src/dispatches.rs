//! Illustrated campaign dispatches: dated staff/cabinet dispatches generated for the active
//! player country, simulated-news dispatches forwarded by the UI mirror, read/resolve state,
//! the archive and national modifier effects of resolved choices.

use crate::defs::Definitions;
use crate::state::{CampaignModifiers, CampaignState, CmdError};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

const EVENT_TICKS: [i64; 4] = [6, 18, 34, 52];
const MAX_EVENTS: usize = 40;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DispatchChoice {
    pub id: String,
    pub label_key: String,
    #[serde(default)]
    pub effect_key: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DispatchRec {
    pub id: String,
    pub tick: i64,
    pub kind: String,
    pub title_key: String,
    pub body_key: String,
    #[serde(default)]
    pub tag: Option<String>,
    #[serde(default)]
    pub character_id: Option<String>,
    #[serde(default)]
    pub country_id: Option<i64>,
    #[serde(default)]
    pub x: Option<i64>,
    #[serde(default)]
    pub y: Option<i64>,
    #[serde(default)]
    pub choices: Vec<DispatchChoice>,
    #[serde(default)]
    pub resolved_choice: Option<String>,
    #[serde(default)]
    pub read: bool,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub news_key: Option<String>,
    #[serde(default)]
    pub label_key: Option<String>,
    #[serde(default)]
    pub country_tag: Option<String>,
    #[serde(default)]
    pub vars: BTreeMap<String, Value>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DispatchState {
    #[serde(default)]
    pub events: Vec<DispatchRec>,
}

fn push_event(state: &mut CampaignState, ev: DispatchRec) {
    state.dispatches.events.push(ev);
    if state.dispatches.events.len() > MAX_EVENTS {
        let drop = state.dispatches.events.len() - MAX_EVENTS;
        state.dispatches.events.drain(0..drop);
    }
}

fn choice(id: &str, label_key: &str, effect_key: Option<&str>) -> DispatchChoice {
    DispatchChoice {
        id: id.to_string(),
        label_key: label_key.to_string(),
        effect_key: effect_key.map(str::to_string),
    }
}

/// Generate any dated campaign dispatches due for the active player country up to `tick`.
pub fn ensure_campaign_dispatches(state: &mut CampaignState, tick: i64) {
    let tag = state.map.active_tag.clone();
    if tag.is_empty() {
        return;
    }
    let metas: [(&str, &str, &str, &str, [DispatchChoice; 2]); 4] = [
        (
            "decision",
            "event.review.title",
            "event.review.body",
            "defence",
            [
                choice(
                    "expand",
                    "event.choice.expandReadiness",
                    Some("event.effect.expandReadiness"),
                ),
                choice(
                    "hold",
                    "event.choice.holdBudget",
                    Some("event.effect.holdBudget"),
                ),
            ],
        ),
        (
            "diplomatic",
            "event.cable.title",
            "event.cable.body",
            "foreign",
            [
                choice(
                    "backchannel",
                    "event.choice.backchannel",
                    Some("event.effect.backchannel"),
                ),
                choice(
                    "statement",
                    "event.choice.statement",
                    Some("event.effect.statement"),
                ),
            ],
        ),
        (
            "decision",
            "event.industrial.title",
            "event.industrial.body",
            "finance",
            [
                choice(
                    "subsidies",
                    "event.choice.subsidies",
                    Some("event.effect.subsidies"),
                ),
                choice(
                    "balanced",
                    "event.choice.balanced",
                    Some("event.effect.balanced"),
                ),
            ],
        ),
        (
            "military",
            "event.staff.title",
            "event.staff.body",
            "general",
            [
                choice(
                    "forward",
                    "event.choice.forwardPosture",
                    Some("event.effect.forwardPosture"),
                ),
                choice(
                    "defensive",
                    "event.choice.defensivePosture",
                    Some("event.effect.defensivePosture"),
                ),
            ],
        ),
    ];
    for (idx, meta) in metas.iter().enumerate() {
        let threshold = EVENT_TICKS[idx];
        if tick < threshold {
            continue;
        }
        let id = format!("evt-campaign-{tag}-{}", idx + 1);
        if state.dispatches.events.iter().any(|e| e.id == id) {
            continue;
        }
        let (kind, title_key, body_key, role, choices) = meta;
        let character_id = state
            .appointments
            .get(&tag)
            .and_then(|a| a.get(role))
            .map(str::to_string)
            .unwrap_or_else(|| format!("{tag}-{role}"));
        let capital = crate::mapforces::capital_mpx(&tag).unwrap_or([1_024_000, 512_000]);
        let slot = crate::mapforces::slot_for_tag(&tag);
        let ev = DispatchRec {
            id,
            tick,
            kind: (*kind).to_string(),
            title_key: (*title_key).to_string(),
            body_key: (*body_key).to_string(),
            tag: Some(tag.clone()),
            character_id: Some(character_id),
            country_id: slot,
            // Design px (capital + (2, -1)) in milli-pixels.
            x: Some(capital[0] + 2_000),
            y: Some(capital[1] - 1_000),
            choices: choices.to_vec(),
            resolved_choice: None,
            read: false,
            source: Some("campaign".to_string()),
            news_key: None,
            label_key: None,
            country_tag: None,
            vars: BTreeMap::new(),
        };
        push_event(state, ev);
    }
}

/// `ingest_news` — convert a simulated world-news entry into an illustrated dispatch.
/// The UI mirror forwards matching entries; duplicates are ignored so ingestion is idempotent.
pub fn ingest_news(state: &mut CampaignState, args: &Value) -> Result<Value, CmdError> {
    let news_id = crate::engine::arg_i(args, "newsId")?;
    let tick = crate::engine::arg_i(args, "tick")?;
    let key = crate::engine::arg_s(args, "key")?.to_string();
    let label_key = crate::engine::opt_s(args, "labelKey");
    let country_tag = crate::engine::opt_s(args, "countryTag");
    let is_crisis = key == "news.crisis.fired" || key == "news.crisis.alt";
    let is_template = key == "news.template";
    let is_un = key.starts_with("news.un.");
    let is_occupied = key == "news.occupied";
    if !is_crisis && !is_template && !is_un && !is_occupied {
        return Ok(json!({ "ok": true, "ignored": true }));
    }
    let id = format!("news-{news_id}-{key}");
    if state.dispatches.events.iter().any(|e| e.id == id) {
        return Ok(json!({ "ok": true, "duplicate": true }));
    }
    let kind = if is_occupied || is_crisis {
        "decision"
    } else if is_un {
        "diplomatic"
    } else {
        "national"
    };
    let title_key = if is_crisis {
        "event.sim.crisis.title"
    } else if is_template {
        "event.sim.template.title"
    } else if is_un {
        "event.sim.un.title"
    } else {
        "event.sim.occupied.title"
    };
    let choices = if is_crisis || is_template {
        vec![
            choice(
                "austerity",
                "event.choice.austerity",
                Some("event.effect.austerity"),
            ),
            choice(
                "stimulus",
                "event.choice.stimulus",
                Some("event.effect.stimulus"),
            ),
            choice("acknowledge", "event.choice.acknowledge", None),
        ]
    } else {
        vec![choice("acknowledge", "event.choice.acknowledge", None)]
    };
    let tag = country_tag.clone().or_else(|| {
        if state.map.active_tag.is_empty() {
            None
        } else {
            Some(state.map.active_tag.clone())
        }
    });
    let character_id = country_tag
        .as_ref()
        .map(|ct| format!("{ct}-{}", if is_occupied { "general" } else { "finance" }));
    let mut vars = BTreeMap::new();
    if let Some(v) = args.get("vars").and_then(Value::as_object) {
        for (k, val) in v {
            vars.insert(k.clone(), val.clone());
        }
    }
    let ev = DispatchRec {
        id,
        tick,
        kind: kind.to_string(),
        title_key: title_key.to_string(),
        body_key: key.clone(),
        tag,
        character_id,
        country_id: None,
        x: None,
        y: None,
        choices,
        resolved_choice: None,
        read: false,
        source: Some("sim".to_string()),
        news_key: Some(key),
        label_key,
        country_tag,
        vars,
    };
    push_event(state, ev);
    Ok(json!({ "ok": true }))
}

/// `mark_dispatch_read` — flag a dispatch as read in the archive.
pub fn mark_read(state: &mut CampaignState, args: &Value) -> Result<Value, CmdError> {
    let id = crate::engine::arg_s(args, "event")?;
    let mut changed = false;
    if let Some(ev) = state.dispatches.events.iter_mut().find(|e| e.id == id) {
        if !ev.read {
            ev.read = true;
            changed = true;
        }
    }
    Ok(json!({ "ok": true, "changed": changed }))
}

/// `resolve_dispatch` — record a dispatch choice and apply its national modifier effects.
pub fn resolve(state: &mut CampaignState, args: &Value) -> Result<Value, CmdError> {
    let id = crate::engine::arg_s(args, "event")?.to_string();
    let choice_id = crate::engine::arg_s(args, "choice")?.to_string();
    let Some(ev) = state.dispatches.events.iter().find(|e| e.id == id).cloned() else {
        return Err(CmdError::new("dispatch.unknown_event", &id));
    };
    if ev.resolved_choice.is_some() {
        return Ok(json!({ "ok": true, "changed": false }));
    }
    if !ev.choices.iter().any(|c| c.id == choice_id) {
        return Err(CmdError::new("dispatch.unknown_choice", &choice_id));
    }
    let mut mods: CampaignModifiers = state.modifiers.clone();
    if ev.id.starts_with("evt-campaign-") {
        if ev.id.ends_with("-1") {
            if choice_id == "expand" {
                mods.readiness_bonus += 6;
                mods.construction_speed_bonus -= 4;
            } else {
                mods.construction_speed_bonus += 5;
            }
        } else if ev.id.ends_with("-2") {
            if choice_id == "backchannel" {
                mods.diplomacy_bonus += 8;
                mods.influence_bonus += 5;
            } else {
                mods.diplomacy_bonus += 3;
                mods.readiness_bonus += 2;
            }
        } else if ev.id.ends_with("-3") {
            if choice_id == "subsidies" {
                mods.construction_speed_bonus += 12;
            } else {
                mods.construction_speed_bonus -= 3;
                mods.readiness_bonus += 3;
            }
        } else if ev.id.ends_with("-4") {
            if choice_id == "forward" {
                mods.readiness_bonus += 8;
                mods.diplomacy_bonus -= 4;
            } else {
                mods.readiness_bonus += 3;
                mods.construction_speed_bonus += 3;
            }
        }
    } else if ev.source.as_deref() == Some("sim") {
        if choice_id == "austerity" {
            mods.construction_speed_bonus += 8;
            mods.readiness_bonus -= 4;
        } else if choice_id == "stimulus" {
            mods.readiness_bonus += 4;
            mods.construction_speed_bonus -= 6;
        } else {
            mods.diplomacy_bonus += 1;
        }
    }
    state.modifiers = mods;
    if let Some(rec) = state.dispatches.events.iter_mut().find(|e| e.id == id) {
        rec.resolved_choice = Some(choice_id);
        rec.read = true;
    }
    Ok(json!({ "ok": true, "changed": true }))
}

/// Daily step: generate due campaign dispatches for the active country.
pub fn step_day(state: &mut CampaignState, _defs: &Definitions, tick: i64) {
    ensure_campaign_dispatches(state, tick);
}

fn px(v: i64) -> f64 {
    v as f64 / 1_000.0
}

fn dispatch_json(d: &DispatchRec) -> Value {
    let choices: Vec<Value> = d
        .choices
        .iter()
        .map(|c| {
            json!({
                "id": c.id,
                "labelKey": c.label_key,
                "effectKey": c.effect_key,
            })
        })
        .collect();
    let mut obj = Map::new();
    obj.insert("id".into(), Value::String(d.id.clone()));
    obj.insert("tick".into(), json!(d.tick));
    obj.insert("kind".into(), Value::String(d.kind.clone()));
    obj.insert("titleKey".into(), Value::String(d.title_key.clone()));
    obj.insert("bodyKey".into(), Value::String(d.body_key.clone()));
    if let Some(tag) = &d.tag {
        obj.insert("tag".into(), Value::String(tag.clone()));
    }
    if let Some(c) = &d.character_id {
        obj.insert("characterId".into(), Value::String(c.clone()));
    }
    if let Some(cid) = d.country_id {
        obj.insert("countryId".into(), json!(cid));
    }
    if let (Some(x), Some(y)) = (d.x, d.y) {
        obj.insert("x".into(), json!(px(x)));
        obj.insert("y".into(), json!(px(y)));
    }
    obj.insert("choices".into(), Value::Array(choices));
    if let Some(rc) = &d.resolved_choice {
        obj.insert("resolvedChoice".into(), Value::String(rc.clone()));
    }
    obj.insert("read".into(), Value::Bool(d.read));
    if let Some(s) = &d.source {
        obj.insert("source".into(), Value::String(s.clone()));
    }
    if let Some(nk) = &d.news_key {
        obj.insert("newsKey".into(), Value::String(nk.clone()));
    }
    if let Some(lk) = &d.label_key {
        obj.insert("labelKey".into(), Value::String(lk.clone()));
    }
    if let Some(ct) = &d.country_tag {
        obj.insert("countryTag".into(), Value::String(ct.clone()));
    }
    if !d.vars.is_empty() {
        let mut vars = Map::new();
        for (k, v) in &d.vars {
            vars.insert(k.clone(), v.clone());
        }
        obj.insert("vars".into(), Value::Object(vars));
    }
    Value::Object(obj)
}

pub fn projection(state: &CampaignState) -> Value {
    Value::Array(state.dispatches.events.iter().map(dispatch_json).collect())
}
