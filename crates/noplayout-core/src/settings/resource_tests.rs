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
            Step::RossTalk(_)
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
