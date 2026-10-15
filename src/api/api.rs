
// mod models;

use axum::Json;
use serde_json::Value;
use std::fs;
// use models::Requirement;
// use crate::recommendation::recommend_from_files;
use crate::recommendation_priority::recommend_from_files;
use crate::models::Requirement;

pub async fn get_plans() -> Json<Value> {
    let data = fs::read_to_string("src/json/output.json")
        .expect("Failed to read output.json");

    let plans: Value = serde_json::from_str(&data)
        .expect("Failed to parse output.json");

    Json(plans)
}



pub async fn get_recommendation(
    Json(requirements): Json<Requirement>,
) -> Json<Value> {
    let recommendations = recommend_from_files(
        &requirements
    )
    .expect("Failed to generate recommendations");

    Json(serde_json::to_value(recommendations).unwrap())
}
