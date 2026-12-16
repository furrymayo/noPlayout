//! R19 test-harness paint binding; no output-clock equivalence is asserted.
use super::number;
use serde_json::{Value, json};

pub(super) fn same_paint(fill: &Value, key: &Value) -> Result<bool, String> {
    for field in ["inc", "paintSeq", "paintedAt"] {
        if number(fill, field)? != number(key, field)? {
            return Ok(false);
        }
    }
    Ok(true)
}
pub(super) fn nearest(fill: &Value, keys: &[Value]) -> Result<Option<Value>, String> {
    let k = number(fill, "k")?;
    let mut best: Option<(u64, u64, Value)> = None;
    for key in keys {
        let other = number(key, "k")?;
        if same_paint(fill, key)?
            && best
                .as_ref()
                .is_none_or(|b| (k.abs_diff(other), other) < (b.0, b.1))
        {
            best = Some((k.abs_diff(other), other, key.clone()));
        }
    }
    Ok(best.map(|b| b.2))
}
pub(super) fn receipt(fill: &Value, key: &Value, epoch: &Value) -> Result<Value, String> {
    if !same_paint(fill, key)? {
        return Err("different renderer paint cannot form an M5 pair".into());
    }
    for field in ["monoNs", "utc100ns", "rateNum", "rateDen"] {
        number(epoch, field)?;
    }
    if number(epoch, "rateNum")? == 0 || number(epoch, "rateDen")? == 0 {
        return Err("invalid capture epoch rate".into());
    }
    let f = number(fill, "k")?;
    let k = number(key, "k")?;
    let delta = i64::try_from(i128::from(k) - i128::from(f)).map_err(|e| e.to_string())?;
    Ok(
        json!({"policy":"r19-identical-paint","epoch":epoch,"fillSlot":f,"keySlot":k,"slotDelta":delta,"inc":number(fill,"inc")?,"paintSeq":number(fill,"paintSeq")?,"paintedAt":number(fill,"paintedAt")?,"normalizationDomain":"verified shared paint token; original output slots/timecodes retained, not timing qualification"}),
    )
}
pub(super) fn normalization_token(meta: &Value) -> Result<Option<i64>, String> {
    if meta.get("pairing").is_none() {
        return Ok(None);
    }
    let p = &meta["pairing"];
    if receipt(&meta["fill"], &meta["key"], &p["epoch"])? != *p {
        return Err("paint pairing receipt does not bind both raw observations".into());
    }
    // normalize's equality-only join arguments now name this verified paint.
    // This does NOT replace either original output timecode in the receipt.
    Ok(Some(
        i64::try_from(number(p, "paintedAt")?).map_err(|e| e.to_string())?,
    ))
}
