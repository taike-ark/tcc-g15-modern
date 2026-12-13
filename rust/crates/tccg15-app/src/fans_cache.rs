//! `fans.json`: cached fan topology, validated with a handful of reads at boot.

use std::path::Path;

use tccg15_core::json;
use tccg15_core::model::FanDescriptor;

pub fn load(path: &Path) -> Vec<(u32, Vec<u32>)> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let Ok(root) = json::parse(&text) else {
        return Vec::new();
    };
    let Some(fans) = root.get("fans").and_then(|v| v.as_arr()) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for fan in fans {
        let Some(id) = fan.get("fanId").and_then(|v| v.as_i64()) else {
            continue;
        };
        let sensors = fan
            .get("sensors")
            .and_then(|v| v.as_arr())
            .map(|items| {
                items
                    .iter()
                    .filter_map(|s| s.as_i64())
                    .filter(|s| *s > 0)
                    .map(|s| s as u32)
                    .collect::<Vec<u32>>()
            })
            .unwrap_or_default();
        if id > 0 {
            out.push((id as u32, sensors));
        }
    }
    out
}

pub fn save(path: &Path, fans: &[FanDescriptor]) -> std::io::Result<()> {
    let mut text = String::from("{\n  \"version\": 1,\n  \"fans\": [");
    for (i, fan) in fans.iter().enumerate() {
        if i > 0 {
            text.push(',');
        }
        text.push_str(&format!("\n    {{\"fanId\": {}, \"sensors\": [", fan.fan_id));
        for (j, s) in fan.sensor_ids.iter().enumerate() {
            if j > 0 {
                text.push_str(", ");
            }
            text.push_str(&s.to_string());
        }
        text.push_str("]}");
    }
    text.push_str("\n  ]\n}\n");
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-tmp")
            .join(format!("tccg15-fans-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("fans.json");
        let fans = vec![FanDescriptor {
            index: 0,
            fan_id: 50,
            name: "CPU".into(),
            role: tccg15_core::model::FanRole::Cpu,
            role_source: tccg15_core::model::FanRoleSource::Sensor,
            sensor_ids: vec![1],
        }];
        save(&path, &fans).unwrap();
        let loaded = load(&path);
        assert_eq!(loaded, vec![(50, vec![1])]);
        let _ = std::fs::remove_dir_all(dir);
    }
}
