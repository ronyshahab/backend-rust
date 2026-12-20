mod api;
mod recommendation;
mod recommendation_priority;
mod models;
mod recommendation3;

use api::api::{get_plans, get_recommendation};

use recommendation3::recommend;

use axum::{
    http::StatusCode,
    Json,
    routing::{get, post},
    Router,
};

use serde_json::Value;
use tower_http::cors::{Any, CorsLayer};

async fn home() -> &'static str {
    "RealHost backend is running!"
}

async fn get_recommendation3(
    Json(input): Json<Value>,
) -> Result<Json<Vec<Value>>, (StatusCode, String)> {
    let results = recommend(&input)
        .map_err(|err| (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()))?;

    Ok(Json(results))
}

#[tokio::main]
async fn main() {
    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    let app = Router::new()
        .route("/", get(home))
        .route("/api/get_plans", get(get_plans))
        .route("/api/get_recommendation", post(get_recommendation))
        .route("/api/get_recommendation3", post(get_recommendation3))
        .layer(cors);

    let listener = tokio::net::TcpListener::bind("127.0.0.1:8080")
        .await
        .unwrap();

    println!("Backend running at http://localhost:8080");

    axum::serve(listener, app).await.unwrap();
}