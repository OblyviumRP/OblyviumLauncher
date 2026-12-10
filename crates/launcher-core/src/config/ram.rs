//! Memória do jogo (configmanager.js: getAbsoluteMinRAM/getAbsoluteMaxRAM; core/gamesettings.js: ramBounds).

use serde_json::Value;

pub const GB: u64 = 1 << 30;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RamBounds {
    pub min: f64,
    pub max: f64,
    pub recommended: f64,
    pub system: f64,
}

pub fn absolute_max_ram(total: u64) -> f64 {
    let mem = total as f64;
    let gb = GB as f64;
    let above_16 = mem - 16.0 * gb;
    let reserve = if above_16 > 0.0 { (above_16 / 8.0).trunc() + 16.0 * gb / 4.0 } else { mem / 4.0 };
    ((mem - reserve) / gb).floor()
}

pub fn absolute_min_ram(ram: Option<&Value>, total: u64) -> f64 {
    match ram.and_then(|r| r.get("minimum")).and_then(Value::as_f64) {
        Some(minimum) => minimum / 1024.0,
        None if total >= 6 * GB => 3.0,
        None => 2.0,
    }
}

pub fn bounds(rams: &[Option<Value>], total: u64) -> RamBounds {
    let max = absolute_max_ram(total).max(1.0);
    let min = rams.iter().map(|r| absolute_min_ram(r.as_ref(), total)).fold(1.0, f64::max).min(max);
    let recommended = rams
        .iter()
        .filter_map(|r| r.as_ref()?.get("recommended")?.as_f64())
        .map(|mb| (mb / 512.0).round() / 2.0)
        .fold(min, f64::max);
    RamBounds { min, max, recommended: recommended.min(max), system: (total / GB) as f64 }
}

pub fn total_memory() -> u64 {
    // sysinfo 0.40: `System::new()` devolve Result; sem leitura, 0.
    let Ok(mut sys) = sysinfo::System::new() else { return 0 };
    sys.refresh_memory();
    sys.total_memory()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn max_ram_leaves_a_quarter_up_to_16_gb_and_an_eighth_above() {
        assert_eq!(absolute_max_ram(8 * GB), 6.0);
        assert_eq!(absolute_max_ram(16 * GB), 12.0);
        assert_eq!(absolute_max_ram(32 * GB), 26.0);
    }

    #[test]
    fn min_ram_uses_the_server_minimum_or_the_old_rule() {
        assert_eq!(absolute_min_ram(Some(&json!({"minimum": 4096})), 16 * GB), 4.0);
        assert_eq!(absolute_min_ram(None, 8 * GB), 3.0);
        assert_eq!(absolute_min_ram(None, 4 * GB), 2.0);
    }

    #[test]
    fn bounds_take_the_largest_minimum_and_recommended() {
        let rams = [Some(json!({"minimum": 3072, "recommended": 6144})), Some(json!({"minimum": 4096, "recommended": 5120}))];
        let b = bounds(&rams, 16 * GB);
        assert_eq!(b, RamBounds { min: 4.0, max: 12.0, recommended: 6.0, system: 16.0 });
    }

    #[test]
    fn recommended_never_passes_the_max() {
        let b = bounds(&[Some(json!({"recommended": 20480}))], 8 * GB);
        assert_eq!(b.recommended, 6.0);
    }

    #[test]
    fn total_memory_is_read_from_the_system() {
        assert!(total_memory() > GB);
    }
}
