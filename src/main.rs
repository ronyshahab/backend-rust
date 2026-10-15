mod api;
mod recommendation;
mod recommendation_priority;
mod models;

use api::api::{get_plans, get_recommendation};

use axum::{
    routing::{get, post},
    Router,
};
use tower_http::cors::{Any, CorsLayer};

async fn home() -> &'static str {
    "RealHost backend is running!"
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
        .layer(cors);

    let listener = tokio::net::TcpListener::bind("127.0.0.1:8080")
        .await
        .unwrap();

    println!("Backend running at http://localhost:8080");

    axum::serve(listener, app).await.unwrap();
}