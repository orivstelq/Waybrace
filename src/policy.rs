//! One deterministic ordering for live requests, traces and offline simulation.
use crate::config::{AliasConfig, Route, ValidatedConfig, identifier};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

pub(crate) struct Snapshot {
    pub(crate) revision: String,
    pub(crate) models: BTreeMap<String, AliasConfig>,
}

pub(crate) fn plan<'a>(
    alias: &'a AliasConfig,
    name: &str,
    key: &str,
) -> (Option<u32>, Vec<&'a Route>) {
    if !alias.routes.iter().any(|r| r.weight_bps.is_some()) {
        return (None, alias.routes.iter().collect());
    }
    // Identifiers cannot contain NUL. Revisions are deliberately excluded
    // so an unrelated config edit cannot move the key to a different bucket.
    let hash = Sha256::digest(format!("waybrace/cohort/1\0{name}\0{key}"));
    let bytes = [hash[0], hash[1], hash[2], hash[3]];
    let bucket = u32::from_be_bytes(bytes) % 10_000;
    let mut end = 0;
    let primary = alias.routes.iter().find(|r| {
        end += u32::from(r.weight_bps.unwrap_or(0));
        bucket < end
    });
    let fallbacks = alias.routes.iter().filter(|r| r.weight_bps.is_none());
    (Some(bucket), primary.into_iter().chain(fallbacks).collect())
}

pub(crate) fn simulate(
    config: &ValidatedConfig,
    alias: &str,
    key: &str,
) -> Result<Value, &'static str> {
    let gateway = config
        .gateway
        .as_ref()
        .ok_or("Gateway configuration required.")?;
    let model = gateway.models.get(alias).ok_or("Unknown alias.")?;
    if !identifier(key, 64) {
        return Err("Invalid key ID.");
    }
    let (bucket, order) = plan(model, alias, key);
    let routes:Vec<_>=order.iter().map(|route|{
        let target=&gateway.targets[route.target.0];
        json!({"target":target.name,"provider":target.kind.code(),"model":route.model,"weight_bps":route.weight_bps,"attempt_cap":target.attempts})
    }).collect();
    Ok(
        json!({"revision":config.revision,"alias":alias,"bucket":bucket,
        "reason":if bucket.is_some() {"stable_key_bucket"} else {"configured_order"},
        "primary":routes.first(),"fallbacks":&routes[1..],
        "deadline_ms":model.deadline.as_millis(),"max_cost_micro":model.max_cost_micro,
        "local_only":model.local_only,"buffered_only":model.buffered_only,
        "assumes":"authorized key, compatible request, healthy targets and sufficient budget"}),
    )
}

pub(crate) fn diff(old: &ValidatedConfig, new: &ValidatedConfig) -> Result<Value, &'static str> {
    let a = &old
        .gateway
        .as_ref()
        .ok_or("Gateway configuration required.")?
        .models;
    let b = &new
        .gateway
        .as_ref()
        .ok_or("Gateway configuration required.")?
        .models;
    let changed: Vec<_> = a
        .keys()
        .chain(b.keys().filter(|k| !a.contains_key(*k)))
        .filter(|k| a.get(*k) != b.get(*k))
        .collect();
    let fixed_changed = old.fixed != new.fixed;
    let aliases_changed = !a.keys().eq(b.keys());
    Ok(
        json!({"from":old.revision,"to":new.revision,"changed_aliases":changed,
        "restart_required":fixed_changed || aliases_changed,
        "fixed_settings_changed":fixed_changed,"alias_set_changed":aliases_changed}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::TargetId;
    use std::time::Duration;

    #[test]
    fn canary_cohorts_are_stable_and_never_become_implicit_fallbacks() {
        let route = |id, weight| Route {
            weight_bps: weight,
            target: TargetId(id),
            model: format!("model-{id}"),
        };
        let model = AliasConfig {
            routes: vec![route(0, Some(9500)), route(1, Some(500)), route(2, None)],
            deadline: Duration::from_secs(1),
            max_cost_micro: None,
            buffered_only: false,
            local_only: false,
            max_input_bytes: 10,
            max_messages: 2,
            max_output_tokens: 10,
        };
        let mut canaries = 0;
        for n in 0..10000 {
            let key = format!("key-{n}");
            let (bucket, order) = plan(&model, "text", &key);
            assert_eq!(bucket, plan(&model, "text", &key).0);
            assert_eq!(order.len(), 2);
            let canary = bucket.unwrap() >= 9500;
            assert_eq!(order[0].target.0, usize::from(canary));
            assert_eq!(order[1].target.0, 2);
            canaries += usize::from(canary);
        }
        assert!((400..600).contains(&canaries));
    }
}
