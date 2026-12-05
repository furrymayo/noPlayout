//! Serialized channel lifecycle (M4-C0, ADR 0113).

use crate::channelspec::{ChannelSpec, DEFAULT_LAYERS};
use noplayout_proto::{MonitorConfig, NdiConfig, NdiLayout, OutputConfig};

/// Dev/test startup until the settings actor supplies the running specs (TODO(M4-A), STATUS.md).
pub fn specs_from_env() -> Vec<ChannelSpec> {
    specs_with_env(|k| std::env::var(k).ok())
}

fn specs_with_env(env: impl Fn(&str) -> Option<String>) -> Vec<ChannelSpec> {
    let count = match env("NOPLAYOUT_CHANNELS") {
        None => 1,
        Some(v) => match v.parse::<usize>() {
            Ok(n @ 1..=4) => n,
            _ => {
                tracing::warn!("ignoring a bad NOPLAYOUT_CHANNELS={v}; using 1");
                1
            }
        },
    };
    let format = crate::program::format_with_env(&env);
    (1..=count)
        .map(|n| ChannelSpec {
            id: n.to_string(),
            name: if n == 1 {
                "Main".into()
            } else {
                format!("Channel {n}")
            },
            format,
            layers: DEFAULT_LAYERS,
            output: if n == 1 {
                crate::outputs::output_config("1", &env)
            } else {
                OutputConfig {
                    ndi: Some(NdiConfig {
                        name: format!("NOPLAYOUT Channel {n}"),
                        layout: NdiLayout::FillAlpha,
                        fill_type: NdiLayout::FillAlpha.default_fill_type(),
                    }),
                    monitor: MonitorConfig::default(),
                }
            },
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{channelspec::*, outputs::*};
    use noplayout_proto::{FillType, Format, MonitorConfig, NdiLayout};

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let pairs: Vec<(String, String)> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        move |k| {
            pairs
                .iter()
                .find(|(key, _)| key == k)
                .map(|(_, v)| v.clone())
        }
    }

    #[test]
    fn specs_default_is_m2_and_counts_are_bounded() {
        let specs = specs_with_env(env(&[]));
        assert_eq!(specs.len(), 1);
        assert_eq!(specs[0].id, "1");
        assert_eq!(specs[0].name, "Main");
        assert_eq!(specs[0].format, Format::HD1080P5994);
        assert_eq!(specs[0].layers, DEFAULT_LAYERS);
        assert_eq!(specs[0].output, output_config("1", |_| None));
        for value in ["1", "2", "3", "4"] {
            let specs = specs_with_env(env(&[("NOPLAYOUT_CHANNELS", value)]));
            assert_eq!(specs.len(), value.parse::<usize>().unwrap());
            for (i, s) in specs.iter().enumerate().skip(1) {
                assert_eq!(s.id, (i + 1).to_string());
                assert_eq!(s.name, format!("Channel {}", i + 1));
                let ndi = s.output.ndi.as_ref().unwrap();
                assert_eq!(ndi.name, format!("NOPLAYOUT Channel {}", i + 1));
                assert_eq!(
                    (ndi.layout, ndi.fill_type),
                    (NdiLayout::FillAlpha, FillType::Unshaped)
                );
            }
        }
        for value in ["", "0", "5", "-1", "junk", " 2 "] {
            assert_eq!(
                specs_with_env(env(&[("NOPLAYOUT_CHANNELS", value)])).len(),
                1
            );
        }
    }

    #[test]
    fn specs_preserve_every_m2_env_override_only_for_channel_one() {
        let pairs = [
            ("NOPLAYOUT_CHANNELS", "2"),
            (ENV_NDI_NAME, " Studio A "),
            (ENV_NDI_LAYOUT, "fill-key"),
            (ENV_NDI_FILL, "unshaped"),
            ("NOPLAYOUT_RATE", "50"),
        ];
        let specs = specs_with_env(env(&pairs));
        assert_eq!(specs[0].output, output_config("1", env(&pairs)));
        assert_eq!(
            (specs[0].format.rate_num, specs[0].format.rate_den),
            (50, 1)
        );
        assert_eq!(specs[1].format, specs[0].format);
        assert_eq!(specs[0].output.monitor, MonitorConfig::default());
        for pairs in [
            vec![(ENV_NDI, "0")],
            vec![(ENV_NDI_LAYOUT, "fill_key")],
            vec![(ENV_NDI_LAYOUT, "fillkey")],
            vec![(ENV_NDI_LAYOUT, "fill_alpha")],
            vec![(ENV_NDI_LAYOUT, "fillalpha")],
            vec![(ENV_NDI_FILL, "shaped")],
            vec![(ENV_NDI_NAME, " ")],
            vec![(ENV_NDI_LAYOUT, "junk"), (ENV_NDI_FILL, "junk")],
        ] {
            assert_eq!(
                specs_with_env(env(&pairs))[0].output,
                output_config("1", env(&pairs))
            );
        }
        for (value, n, d) in [
            ("30000/1001", 30000, 1001),
            ("25", 25, 1),
            ("0", 60000, 1001),
            ("50/0", 60000, 1001),
            ("junk", 60000, 1001),
            (" 50", 60000, 1001),
        ] {
            let s = specs_with_env(env(&[("NOPLAYOUT_RATE", value)]));
            assert_eq!((s[0].format.rate_num, s[0].format.rate_den), (n, d));
        }
        let s = specs_with_env(env(&[("NOPLAYOUT_CHANNELS", "2"), (ENV_NDI, "0")]));
        assert!(s[0].output.ndi.is_none());
        assert!(s[1].output.ndi.is_some());
    }
}
