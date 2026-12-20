use serde_json::Value;
use std::{
    collections::BTreeSet,
    fs,
    io::{self, BufReader},
    path::Path,
};

#[derive(Debug, Default)]
pub struct FeatureKeys {
    pub all: BTreeSet<String>,
    pub with_string_values: BTreeSet<String>,
}

pub fn extract_feature_keys(directory: impl AsRef<Path>) -> io::Result<FeatureKeys> {
    let mut keys = FeatureKeys::default();

    for entry in fs::read_dir(directory)? {
        let path = entry?.path();
        if !path.is_file() || path.extension().and_then(|ext| ext.to_str()) != Some("json") {
            continue;
        }

        let file = fs::File::open(&path)?;
        let providers: Vec<Value> = serde_json::from_reader(BufReader::new(file))
            .map_err(|err| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("{}: {err}", path.display()),
                )
            })?;

        for (provider_index, provider) in providers.iter().enumerate() {
            let plans = provider["plans"].as_array().ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("{}: provider[{provider_index}].plans must be an array", path.display()),
                )
            })?;

            for (plan_index, plan) in plans.iter().enumerate() {
                let features = plan["features"].as_object().ok_or_else(|| {
                    io::Error::new(
                        io::ErrorKind::InvalidData,
                        format!(
                            "{}: provider[{provider_index}].plans[{plan_index}].features must be an object",
                            path.display()
                        ),
                    )
                })?;

                for (key, value) in features {
                    keys.all.insert(key.clone());

                    if value.is_string() {
                        keys.with_string_values.insert(key.clone());
                    }
                }
            }
        }
    }

    Ok(keys)
}

fn main() -> std::io::Result<()> {
    let directory = std::env::args_os()
        .nth(1)
        .unwrap_or_else(|| "src/json".into());

    let keys = extract_feature_keys(directory)?;

    println!("All feature keys ({}):", keys.all.len());
    for key in &keys.all {
        println!("{key}");
    }

    println!("\nKeys with string values ({}):", keys.with_string_values.len());
    for key in &keys.with_string_values {
        println!("{key}");
    }

    Ok(())
}