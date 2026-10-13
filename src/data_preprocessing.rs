use serde_json::Value;
use std::error::Error;

use crate::normalize_feature;


pub fn preprocess_data() -> Result<(), Box<dyn Error>> {
    let contents = std::fs::read_to_string("src/json/output.json")?;
    let mut data: Vec<Value> = serde_json::from_str(&contents)?;

    for provider in &mut data {
        if let Some(plans) = provider
            .get_mut("plans")
            .and_then(Value::as_array_mut)
        {
            for plan in plans {
                normalize_feature::normalize_features(plan);
            }
        }
    }

    let output = serde_json::to_string_pretty(&data)?;
    std::fs::write("src/json/output.json", output)?;

    Ok(())
}