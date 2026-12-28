//! One-time import of the legacy TypeScript campaign layer (`redline.campaign.v3.*` in
//! localStorage): operations, constructions, dispatches, appointments, modifiers and sequence.
//! Map forces were already Rust-owned in C3a and are never imported from localStorage.
//! Coordinates arrive in milli-pixels (converted by the UI adapter before sending).

use crate::appointments::AppointmentRec;
use crate::constructions::ConstructionRec;
use crate::dispatches::{DispatchRec, DispatchState};
use crate::plans::OperationRec;
use crate::state::{CampaignModifiers, CampaignState, CmdError};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LegacyImport {
    #[serde(default)]
    appointments: Option<BTreeMap<String, AppointmentRec>>,
    #[serde(default)]
    operations: Option<BTreeMap<String, OperationRec>>,
    #[serde(default)]
    constructions: Option<BTreeMap<String, ConstructionRec>>,
    #[serde(default)]
    dispatches: Option<Vec<DispatchRec>>,
    #[serde(default)]
    modifiers: Option<CampaignModifiers>,
    #[serde(default)]
    seq: Option<u64>,
}

/// `import_legacy` — replace the TypeScript-owned campaign slices with imported legacy data.
/// Called once by the UI adapter when it finds the old localStorage key, which it then deletes.
pub fn import_legacy(state: &mut CampaignState, args: &Value) -> Result<Value, CmdError> {
    let payload: LegacyImport = serde_json::from_value(args.clone())
        .map_err(|e| CmdError::new("import.bad_payload", &e.to_string()))?;
    let mut imported = 0i64;
    if let Some(appointments) = payload.appointments {
        if !appointments.is_empty() {
            for (tag, rec) in appointments {
                let entry = state.appointments.entry(tag).or_default();
                for role in crate::appointments::ROLES {
                    if let Some(id) = rec.get(role) {
                        entry.set(role, Some(id.to_string()));
                    }
                }
            }
            imported += 1;
        }
    }
    if let Some(operations) = payload.operations {
        state.operations = operations;
        imported += 1;
    }
    if let Some(constructions) = payload.constructions {
        state.constructions = constructions;
        imported += 1;
    }
    if let Some(mut dispatches) = payload.dispatches {
        if dispatches.len() > 40 {
            let drop = dispatches.len() - 40;
            dispatches.drain(0..drop);
        }
        state.dispatches = DispatchState { events: dispatches };
        imported += 1;
    }
    if let Some(modifiers) = payload.modifiers {
        state.modifiers = modifiers;
        imported += 1;
    }
    if let Some(seq) = payload.seq {
        state.seq = state.seq.max(seq);
    }
    Ok(json!({ "ok": true, "imported": imported }))
}
