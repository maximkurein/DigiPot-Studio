//! `firmware/bridge/<board>/wiring.json`: how the USB bridge board is wired to the
//! DIGI POT click, the USB-UART and the ST-Link. The same schema as Pill Studio
//! (core/wiring.rs, copied) and PLL Studio; both bundled boards are compiled in.

use serde::Deserialize;

/// (folder id, file) of the bundled bridge boards; a new board folder is added here.
pub const BOARDS: [(&str, &str); 2] = [
    ("blackpill", include_str!("../../../firmware/bridge/blackpill/wiring.json")),
    ("bluepill", include_str!("../../../firmware/bridge/bluepill/wiring.json")),
];

#[derive(Deserialize, Clone, Debug, Default)]
pub struct Mcu {
    /// «Black Pill», «Blue Pill»: drawn on the board and in the legend.
    #[serde(default)]
    pub short: String,
    #[serde(default)]
    pub name: String,
    /// «STM32F411CEU6»: drawn on the chip.
    #[serde(default)]
    pub chip: String,
    /// connector label at the top edge: «USB-C», «micro-USB».
    #[serde(default)]
    pub usb: String,
    /// board colour, #rrggbb.
    #[serde(default)]
    pub color: String,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub left: Vec<String>,
    #[serde(default)]
    pub right: Vec<String>,
    #[serde(default)]
    pub swd: Vec<String>,
}

#[derive(Deserialize, Clone, Debug)]
pub struct Board {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub side: String,
    #[serde(default)]
    pub note: String,
}

#[derive(Deserialize, Clone, Debug)]
pub struct Wire {
    pub pin: String,
    pub board: String,
    pub to: String,
    #[serde(default)]
    pub signal: String,
    #[serde(default)]
    pub dir: String,
    #[serde(default)]
    pub color: String,
    #[serde(default)]
    pub note: Option<String>,
}

#[derive(Deserialize, Clone, Debug)]
pub struct Wiring {
    #[allow(dead_code)] // shown by Pill Studio; here the card has its own title
    pub title: String,
    pub mcu: Mcu,
    pub boards: Vec<Board>,
    pub wires: Vec<Wire>,
    #[serde(default)]
    pub steps: Vec<String>,
    #[serde(default)]
    pub warnings: Vec<String>,
}

impl Wiring {
    pub fn board(&self, id: &str) -> Option<&Board> {
        self.boards.iter().find(|b| b.id == id)
    }
}

/// `None` when the project has no wiring.json; `Some(Err)` when it does not parse.
pub fn bundled() -> Vec<(&'static str, Wiring)> {
    BOARDS.iter().filter_map(|(id, t)| serde_json::from_str(t).ok().map(|w| (*id, w))).collect()
}

/// `#rrggbb` → RGB.
pub fn rgb(hex: &str) -> Option<[u8; 3]> {
    let h = hex.strip_prefix('#')?;
    if h.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(h, 16).ok()?;
    Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}

/// A5 → PA5, as printed on the board; GND, 3V3, DIO stay as they are.
pub fn pin_name(p: &str) -> String {
    let b = p.as_bytes();
    if b.len() >= 2 && matches!(b[0], b'A' | b'B' | b'C') && p[1..].chars().all(|c| c.is_ascii_digit()) {
        format!("P{p}")
    } else {
        p.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_bridge_boards_parse_and_every_wire_starts_on_a_header_pin() {
        let all = bundled();
        assert_eq!(all.len(), BOARDS.len());
        for (id, w) in &all {
            assert_eq!(w.mcu.left.len(), 20, "{id}");
            assert!(rgb(&w.mcu.color).is_some());
            assert!(w.wires.iter().any(|x| x.pin == "A7" && x.board == "click"), "{id}");
            for x in &w.wires {
                assert!(w.board(&x.board).is_some(), "{x:?}");
                let ok = if x.board == "stlink" {
                    w.mcu.swd.contains(&x.pin)
                } else {
                    w.mcu.left.contains(&x.pin) || w.mcu.right.contains(&x.pin)
                };
                assert!(ok, "{id}: {x:?}");
            }
        }
        assert_eq!(pin_name("A10"), "PA10");
    }
}
