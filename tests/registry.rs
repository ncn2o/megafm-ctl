//! Registry ⇔ parameter-tree consistency (ARCHITECTURE decision 3).
//!
//! Every registry entry must exist as a host parameter with the same range
//! and default, and every automatable host parameter must be in the registry
//! (otherwise a change would never reach the hardware).

use std::collections::BTreeMap;

use megafm_ctl::params::MegafmParams;
use megafm_ctl::registry;
use nih_plug::prelude::*;

#[test]
fn registry_and_params_agree() {
    let params = MegafmParams::default();
    let map: BTreeMap<String, ParamPtr> = params
        .param_map()
        .into_iter()
        .map(|(id, ptr, _group)| (id, ptr))
        .collect();

    for def in registry::patch() {
        let ptr = map
            .get(def.id)
            .unwrap_or_else(|| panic!("registry id {:?} has no host parameter", def.id));
        // SAFETY: `params` outlives `map`; ParamPtr points into it.
        let (steps, default) = unsafe { (ptr.step_count(), ptr.default_plain_value()) };
        assert_eq!(
            steps,
            Some(def.max_plain() as usize),
            "{}: host step count vs registry range",
            def.id
        );
        assert_eq!(
            default as i32, def.default as i32,
            "{}: host default vs registry default",
            def.id
        );
    }

    // Anything automatable that is not in the registry is a bug: the
    // scheduler would never send it.
    let connection = ["channel", "profile", "rate_limit", "min_interval_ms", "follow"];
    for id in map.keys() {
        // `scene` is automatable on purpose: it switches the scene layer
        // (decision 25), and the scheduler sends what the layer changes.
        if registry::by_id(id).is_some() || connection.contains(&id.as_str()) || id == "scene" {
            continue;
        }
        panic!("host parameter {id:?} is neither a patch parameter nor a connection setting");
    }
    for id in connection {
        let ptr = map[id];
        assert!(
            unsafe { ptr.flags() }.contains(ParamFlags::NON_AUTOMATABLE),
            "{id}: connection settings must not be automatable"
        );
    }
}

#[test]
fn nested_ids_follow_the_expected_scheme() {
    let params = MegafmParams::default();
    let ids: Vec<String> = params.param_map().into_iter().map(|(id, _, _)| id).collect();
    for n in 1..=4 {
        assert!(ids.contains(&format!("op_mul_{n}")));
    }
    for n in 1..=3 {
        assert!(ids.contains(&format!("lfo_rate_{n}")));
    }
    assert_eq!(
        ids.len(),
        registry::PATCH_LEN + 5 + 1,
        "74 patch parameters + 5 connection settings + scene"
    );
}
