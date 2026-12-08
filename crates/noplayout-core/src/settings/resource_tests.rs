use super::*;
use std::collections::BTreeMap;
#[test]
fn plan_uses_running_not_saved_and_classifies_channel_changes() {
    let doc = Settings::default();
    let mut running = RunningResources::from_settings(&doc);
    assert!(plan(&running, &doc).is_empty());
    let mut candidate = doc.clone();
    candidate.server.port += 1;
    candidate.channels[0].format = crate::channelspec::FORMATS[1].1.into();
    let mut second = candidate.channels[0].clone();
    second.id = "2".into();
    second.name = "Other".into();
    candidate.channels.push(second);
    candidate.rosstalk.enabled = true;
    let steps = plan(&running, &candidate);
    assert!(matches!(
        &steps[..],
        [
            Step::Listener(_),
            Step::ChannelRestart(_),
            Step::ChannelAdd(_),
            Step::RossTalk(..)
        ]
    ));
    running.channels.remove("1");
    assert!(matches!(
        plan(&running, &doc).as_slice(),
        [Step::ChannelAdd(_)]
    ));
    running.channels = BTreeMap::from_iter(
        to_channel_specs(&doc)
            .into_iter()
            .map(|s| (s.id.clone(), s)),
    );
    candidate = doc.clone();
    candidate.channels[0].ndi.fill_type = Some(NdiFillType::Shaped);
    assert!(matches!(
        plan(&running, &candidate).as_slice(),
        [Step::ChannelReconfigure(_)]
    ));
    candidate = doc;
    candidate.channels[0].name = "Display".into();
    candidate.channels[0].ndi.source_name = Some("NOPLAYOUT Main".into());
    assert!(plan(&running, &candidate).is_empty());
    running
        .channels
        .insert("2".into(), running.channels["1"].clone());
    assert!(
        matches!(plan(&running, &candidate).as_slice(), [Step::ChannelRemove(id)] if id == "2")
    );
}

/// R1-7: removes come first, unless they would leave no channel running before the adds; then
/// the adds go first (slot ids are "1"–"4", so the union never exceeds four).
#[test]
fn plan_orders_adds_before_removes_when_removes_alone_would_empty_the_running_set() {
    let doc = Settings::default();
    let running = RunningResources::from_settings(&doc);
    // Swap the only channel 1 → 2.
    let mut swapped = doc.clone();
    swapped.channels[0].id = "2".into();
    assert!(matches!(
        plan(&running, &swapped).as_slice(),
        [Step::ChannelAdd(c), Step::ChannelRemove(id)] if c.id == "2" && id == "1"
    ));
    // Two running, one removed: the usual removes-first order.
    let mut two = running.clone();
    two.channels
        .insert("2".into(), running.channels["1"].clone());
    let mut keep_one = doc.clone();
    keep_one.channels[0].id = "3".into();
    let steps = plan(&two, &keep_one);
    assert!(
        matches!(
            steps.as_slice(),
            [Step::ChannelRemove(a), Step::ChannelRemove(b), Step::ChannelAdd(c)]
                if a == "1" && b == "2" && c.id == "3"
        ) || matches!(
            steps.as_slice(),
            [Step::ChannelAdd(c), Step::ChannelRemove(a), Step::ChannelRemove(b)]
                if a == "1" && b == "2" && c.id == "3"
        ),
        "every running channel removed: adds first"
    );
    let mut keep_two = doc.clone();
    keep_two.channels[0].id = "2".into();
    assert!(matches!(
        plan(&two, &keep_two).as_slice(),
        [Step::ChannelRemove(id)] if id == "1"
    ));
    let mut partial = two.clone();
    partial
        .channels
        .insert("3".into(), running.channels["1"].clone());
    assert!(matches!(
        plan(&partial, &keep_one).as_slice(),
        [Step::ChannelRemove(a), Step::ChannelRemove(b)] if a == "1" && b == "2"
    ));
}
