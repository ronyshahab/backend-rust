use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::{collections::HashMap, fs};

#[derive(Debug, Deserialize, Clone)]
pub struct Providers {   
    pub provider: String,
    pub url: String,
    pub output_file: Option<String>,
}


#[derive(Debug, Deserialize)]
pub struct Requirement {
    pub types: String,                // wordpress, ecommerce, blog, website, web_apps
    #[serde(default)]
    pub experience: Option<String>,   // newbie, handson, experience
    pub traffic: Value,               // "20k" or 20000
    #[serde(default)]
    pub location: Option<String>,     // not used yet (no location data in plans)
    #[serde(default)]
    pub budget: Option<Value>,        // "$3" or 3
    #[serde(default)]
    pub priority: Option<String>,     // "ease of use" | "high performance"
    pub tenure: Value,                // 1, 12, 48 ...
}
 

 
#[derive(Debug, Deserialize)]
pub struct Provider {
    pub provider_name: String,
    pub plans: Vec<Plan>,
}
 
#[derive(Debug, Deserialize)]
pub struct Plan {
    pub plan_name: String,

    #[serde(default)]
    pub prices: Option<Vec<PriceEntry>>,

    #[serde(default)]
    pub features: Option<Map<String, Value>>,
}
 
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PriceEntry {
    pub tenure: u32,
    pub price: String,
}
 

 
#[derive(Debug, Serialize)]
pub struct Recommendation {
    pub provider: String,
    pub plan_name: String,
    pub price: PriceEntry,
    pub features: Map<String, Value>,
    pub confidence: f64, // 0.0 - 1.0
}

