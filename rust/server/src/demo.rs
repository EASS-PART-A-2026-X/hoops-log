//! The built-in demo shots: 150 made-up shots, fixed data written from the Python generator
//! (see rust/equiv/make_demo_data.py, which also checks that the file still matches it).

use hoops_core::validate::{self, Date};
use serde_json::Value;

use crate::db::ShotRow;

const DATA: &str = include_str!("demo_shots.json");

pub fn demo_shots(today: Date) -> Vec<ShotRow> {
    let list: Vec<Value> = serde_json::from_str(DATA).expect("demo_shots.json is valid");
    let base = validate::days_from_civil(today.year, today.month, today.day);
    list.iter()
        .enumerate()
        .map(|(i, v)| ShotRow {
            id: -(i as i64) - 1,
            x: v["x"].as_f64().unwrap(),
            y: v["y"].as_f64().unwrap(),
            made: v["made"].as_bool().unwrap(),
            game_date: validate::civil_from_days(base - v["days_ago"].as_i64().unwrap()).iso(),
            note: v["note"].as_str().unwrap().to_string(),
            player: "Demo Player".to_string(),
            owner_id: None,
        })
        .collect()
}
