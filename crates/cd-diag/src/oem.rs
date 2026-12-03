use crate::{recipe, Result};
use cd_db::overlay::{self, Did, Overlay, Recipe, Signal};
use std::path::Path;

pub fn load_overlay(selector: &str, sim: bool) -> Result<Overlay> {
    let overlay = if overlay::bundled().iter().any(|item| item.id == selector) {
        Overlay::load_bundled(selector)?
    } else {
        Overlay::load(Path::new(selector))?
    };
    if overlay.simulator_only && !sim {
        return Err(
            "unverified simulator-only overlay: use simulator mode; not approved for real hardware"
                .into(),
        );
    }
    Ok(overlay)
}

pub fn read_target<'a>(
    overlay: &'a Overlay,
    ecu: &str,
    did: u16,
    sim: bool,
) -> Result<(cd_adapter::UdsTarget, &'a Did)> {
    let ecu = overlay.ecu(ecu).ok_or("ECU not found in overlay")?;
    let definition = ecu.did(did).ok_or("DID not found for this overlay ECU")?;
    if !sim && (!overlay.verified || !definition.verified) {
        return Err("unverified overlay/DID: use simulator mode or verified definitions".into());
    }
    Ok((recipe::target(ecu), definition))
}

pub fn select_recipe<'a>(overlay: &'a Overlay, name: &str, sim: bool) -> Result<&'a Recipe> {
    let recipe = overlay.recipe(name).ok_or("recipe not found in overlay")?;
    if !sim
        && (!overlay.verified
            || recipe.watches.iter().any(|watch| {
                matches!(watch.signal, Signal::Did { id } if
            !overlay.ecu(&watch.ecu).and_then(|ecu| ecu.did(id)).is_some_and(|did| did.verified))
            }))
    {
        return Err("unverified overlay/DID: use simulator mode or verified definitions".into());
    }
    Ok(recipe)
}
