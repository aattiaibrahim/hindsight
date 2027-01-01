//! Your aim settings from Siege's own settings file, for the Sensitivity page. Only ever read.

use serde::Serialize;
use std::path::Path;

/// The scopes' names in the file, in the page's order: 1x, 1.5x, 2x, 2.5x, 3x, 4x, 5x, 8x, 12x.
const SCOPES: [&str; 9] = ["1x", "1xHalf", "2x", "2xHalf", "3x", "4x", "5x", "8x", "12x"];

#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SiegeAim {
    sens: f64,
    multiplier: f64,
    scopes: Vec<f64>,
}

fn parse(ini: &str) -> Option<SiegeAim> {
    let get = |key: &str| {
        ini.lines()
            .filter_map(|l| l.split_once('='))
            .find(|(k, _)| k.trim() == key)
            .and_then(|(_, v)| v.trim().parse::<f64>().ok())
            .filter(|n| n.is_finite() && *n > 0.0)
    };
    // One slider for every scope, unless the advanced ones are on.
    let each = ini.lines().any(|l| l.trim() == "ADSMouseUseSpecific=1");
    let scopes = SCOPES.iter().map(|s| get(&if each { format!("ADSMouseSensitivity{s}") } else { "ADSMouseSensitivityGlobal".into() }).unwrap_or(50.0)).collect();
    Some(SiegeAim { sens: get("MouseYawSensitivity")?, multiplier: get("MouseSensitivityMultiplierUnit").unwrap_or(0.02), scopes })
}

/// From the account that changed its settings last. None: Siege hasn't run here.
pub fn read(documents: &Path) -> Option<SiegeAim> {
    let files = std::fs::read_dir(documents.join("My Games").join("Rainbow Six - Siege")).ok()?;
    let newest = files.flatten().map(|d| d.path().join("GameSettings.ini")).filter_map(|p| Some((p.metadata().ok()?.modified().ok()?, p))).max()?.1;
    parse(&String::from_utf8_lossy(&std::fs::read(newest).ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_settings() {
        let ini = ";MouseYawSensitivity => x\r\n[INPUT]\r\nMouseYawSensitivity=26\r\nMouseSensitivityMultiplierUnit=0.002230\r\nADSMouseUseSpecific=1\r\nADSMouseSensitivityGlobal=51\r\nADSMouseSensitivity1x=48\r\nADSMouseSensitivity1xHalf=98\r\nADSMouseSensitivity2x=100\r\nADSMouseSensitivity2xHalf=83\r\nADSMouseSensitivity3x=103\r\nADSMouseSensitivity4x=87\r\nADSMouseSensitivity5x=94\r\nADSMouseSensitivity12x=95\r\nADSMouseSensitivity8x=93\r\n";
        let aim = parse(ini).unwrap();
        assert_eq!(aim, SiegeAim { sens: 26.0, multiplier: 0.00223, scopes: vec![48.0, 98.0, 100.0, 83.0, 103.0, 87.0, 94.0, 93.0, 95.0] });
        assert_eq!(parse(&ini.replace("UseSpecific=1", "UseSpecific=0")).unwrap().scopes, vec![51.0; 9]);
        assert_eq!(parse("MouseYawSensitivity=50").unwrap().multiplier, 0.02);
        assert_eq!(parse("[INPUT]"), None);
    }
}
