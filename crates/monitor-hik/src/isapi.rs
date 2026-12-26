use std::collections::BTreeMap;

use monitor_core::HikChannelInfo;
use regex::Regex;

pub fn parse_ezviz_verification_code(xml: &str) -> String {
    let Ok(re) = Regex::new(r"(?i)<verificationCode>([^<]+)</verificationCode>") else {
        return String::new();
    };
    re.captures(xml)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().trim().to_string())
        .unwrap_or_default()
}

pub struct ParsedChannels {
    pub active_analog: Vec<u32>,
    pub active_ip: Vec<u32>,
    pub channels: Vec<HikChannelInfo>,
    pub summary: String,
}

pub fn parse_channels_xml(analog_xml: Option<&str>, proxy_xml: Option<&str>) -> ParsedChannels {
    let mut active_analog = Vec::new();
    let mut active_ip = Vec::new();
    let mut by_id: BTreeMap<u32, HikChannelInfo> = BTreeMap::new();

    let id_re = Regex::new(r"(?i)<id>(\d+)</id>").unwrap();
    let name_re = Regex::new(r"(?i)<name>([^<]*)</name>").unwrap();

    let mut has_analog_info = false;
    if let Some(xml) = analog_xml {
        let block_re =
            Regex::new(r"(?is)<VideoInputChannel[^>]*>(.*?)</VideoInputChannel>").unwrap();
        let enabled_re =
            Regex::new(r"(?i)<videoInputEnabled>([^<]+)</videoInputEnabled>").unwrap();
        let res_re = Regex::new(r"(?i)<resDesc>([^<]+)</resDesc>").unwrap();

        for cap in block_re.captures_iter(xml) {
            has_analog_info = true;
            let body = &cap[1];
            let Some(ch_id) = id_re
                .captures(body)
                .and_then(|c| c[1].parse::<u32>().ok())
            else {
                continue;
            };
            let enabled = enabled_re
                .captures(body)
                .map(|c| !c[1].trim().eq_ignore_ascii_case("false"))
                .unwrap_or(true);
            let no_video = res_re
                .captures(body)
                .map(|c| c[1].trim().eq_ignore_ascii_case("NO VIDEO"))
                .unwrap_or(false);
            if enabled && !no_video {
                if !active_analog.contains(&ch_id) {
                    active_analog.push(ch_id);
                }
                let raw_name = name_re
                    .captures(body)
                    .map(|c| c[1].trim().to_string())
                    .unwrap_or_default();
                let name = if raw_name.is_empty() {
                    format!("Câmera {ch_id}")
                } else {
                    raw_name
                };
                by_id.insert(
                    ch_id,
                    HikChannelInfo {
                        id: ch_id,
                        name,
                        kind: "analog".to_string(),
                    },
                );
            }
        }
        active_analog.sort_unstable();
    }

    let mut has_ip_info = false;
    if let Some(xml) = proxy_xml {
        let block_re =
            Regex::new(r"(?is)<InputProxyChannel[^>]*>(.*?)</InputProxyChannel>").unwrap();
        let ip_re = Regex::new(r"(?i)<ipAddress>([^<]*)</ipAddress>").unwrap();

        for cap in block_re.captures_iter(xml) {
            has_ip_info = true;
            let body = &cap[1];
            let Some(ch_id) = id_re
                .captures(body)
                .and_then(|c| c[1].parse::<u32>().ok())
            else {
                continue;
            };
            if !active_ip.contains(&ch_id) {
                active_ip.push(ch_id);
            }
            by_id.entry(ch_id).or_insert_with(|| {
                let raw_name = name_re
                    .captures(body)
                    .map(|c| c[1].trim().to_string())
                    .unwrap_or_default();
                let ip_addr = ip_re
                    .captures(body)
                    .map(|c| c[1].trim().to_string())
                    .unwrap_or_default();
                let name = if !raw_name.is_empty() {
                    raw_name
                } else if !ip_addr.is_empty() {
                    format!("IP {ip_addr}")
                } else {
                    format!("Câmera IP {ch_id}")
                };
                HikChannelInfo {
                    id: ch_id,
                    name,
                    kind: "ip".to_string(),
                }
            });
        }
        active_ip.sort_unstable();
    }

    let mut summary = String::new();
    if has_analog_info || has_ip_info {
        let mut parts = Vec::new();
        if !active_analog.is_empty() {
            parts.push(format!(
                "Analógicos {}",
                format_channel_list(&active_analog)
            ));
        }
        if !active_ip.is_empty() {
            let mut ip_part = format!("IP {}", format_channel_list(&active_ip));
            if has_analog_info && active_analog.is_empty() {
                ip_part.push_str(" (analógicos desativados)");
            }
            parts.push(ip_part);
        } else if has_analog_info && active_analog.is_empty() {
            parts.push("nenhum canal ativo detectado".to_string());
        }
        if !parts.is_empty() {
            summary = format!(" | Canais ativos: {}", parts.join(" | "));
        }
    }

    ParsedChannels {
        active_analog,
        active_ip,
        channels: by_id.into_values().collect(),
        summary,
    }
}

pub fn format_channel_list(ids: &[u32]) -> String {
    if ids.is_empty() {
        return String::new();
    }
    if ids.len() <= 6 {
        return ids
            .iter()
            .map(|id| id.to_string())
            .collect::<Vec<_>>()
            .join(", ");
    }
    let mut ranges = Vec::new();
    let mut start = ids[0];
    let mut prev = ids[0];
    for &cur in &ids[1..] {
        if cur == prev + 1 {
            prev = cur;
            continue;
        }
        if start == prev {
            ranges.push(start.to_string());
        } else {
            ranges.push(format!("{start}-{prev}"));
        }
        start = cur;
        prev = cur;
    }
    if start == prev {
        ranges.push(start.to_string());
    } else {
        ranges.push(format!("{start}-{prev}"));
    }
    ranges.join(", ")
}
