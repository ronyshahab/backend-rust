mod scraper;
mod models;

use models::Providers;
use playwright_rs::{Page, Playwright};
use serde_json::{json, Value};
use std::error::Error;
use tokio::task::JoinSet;
use std::collections::HashMap;

mod data_preprocessing;
mod normalize_feature;

async fn scrape_provider(
    page: Page,
    provider_name: String,
    url: String,
) -> Result<Value, String> {
    page.goto(&url, None)
        .await
        .map_err(|e| e.to_string())?;

    let plans = match provider_name.to_lowercase().as_str() {
        "hostinger" => {
            scraper::hostinger::extract(&page)
                .await
                .map_err(|e| e.to_string())?
        }
        "namecheap" => {
            scraper::name_cheap::extract(&page)
                .await
                .map_err(|e| e.to_string())?
        }
        "chemicloud" => {
                    let field_mapping: HashMap<String, String> = HashMap::from([
            ("plan_name".to_string(), ".package__body > .package__title".to_string()),
            ("price".to_string(), ".package__body".to_string()),
            ("old_price".to_string(), ".pricing__old".to_string()),
            ("renewal_price".to_string(), ".h-pricing-card__renewal-price".to_string()),
            ("features".to_string(), ".plan__column.plan__body.plan__cell".to_string()),
            ("storage".to_string(), ".h-compare-table-data__feature".to_string()),
        ]);

        scraper::chemi_cloud::extract(&page, &field_mapping)
            .await
            .map_err(|e| e.to_string())?
                }

        
        "dreamhost" => {
            scraper::dream_host::extract(&page)
                .await
                .map_err(|e| e.to_string())?
        }
        "fastcomet" => {
            let field_mapping: HashMap<String, String> = HashMap::from([
            ("plan_name".to_string(), ".plan-header .plan-title".to_string()),
            ("price".to_string(), ".plan-price-box strong".to_string()),
            ("renewal_price".to_string(), ".plan-price-box p span".to_string()),
            ("features".to_string(), "tbody".to_string()),
        ]);

        scraper::fast_comet::extract(&page, &field_mapping)
            .await
            .map_err(|e| e.to_string())?
                }
        "hostarmada" => {
            let field_mapping: HashMap<String, String> = HashMap::from([
    ("plan_name".to_string(), ".cart-hosting .header h4".to_string()),
    ("price".to_string(), ".promo-pricing".to_string()),
    ("features".to_string(), ".wh-plan-features".to_string()),
]);

            scraper::host_armada::extract(&page, &field_mapping)
                .await
                .map_err(|e| e.to_string())?
        }
        "hostpapa" => {
            scraper::host_papa::extract(&page)
                .await
                .map_err(|e| e.to_string())?
        }
        "interserver" => {
            scraper::interserver::extract(&page)
                .await
                .map_err(|e| e.to_string())?
        }
        // "namehero" => {
        //     scraper::name_hero::extract(&page)
        //         .await
        //         .map_err(|e| e.to_string())?
        // }
        "scalahosting" => {
            scraper::scala_host::extract(&page)
                .await
                .map_err(|e| e.to_string())?
        }
        "mochahost" => {
            scraper::mochahost::extract(&page)
                .await
                .map_err(|e| e.to_string())?
        }
        "stablehost" => {
    let field_mapping: HashMap<String, String> = HashMap::from([
    ("plan_name".to_string(), ".package-head h4".to_string()),
    ("price".to_string(), ".orignal-price strong".to_string()),
    ("old_price".to_string(), ".off-plan-price".to_string()),
    ("renewal_price".to_string(), ".plan-price-box p span".to_string()),
    ("features".to_string(), ".large-only".to_string()),
]);

    scraper::stable_host::extract(&page, &field_mapping)
        .await
        .map_err(|e| e.to_string())?
}
        "tmdhosting" => {
            scraper::tmd::extract(&page)
                .await
                .map_err(|e| e.to_string())?
        }
        "verpex" => {
            scraper::verpex::extract(&page)
                .await
                .map_err(|e| e.to_string())?
        }
        _ => {
            return Err(format!(
                "No extractor implemented for {}",
                provider_name
            ));
        }
    };

    Ok(json!({
        "provider_name": provider_name,
        "plans": plans
    }))
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    // let contents =
    //     tokio::fs::read_to_string("src/json/target.json").await?;

    // let providers: Vec<Providers> = serde_json::from_str(&contents)?;

    // let playwright = Playwright::launch().await?;
    // let browser = playwright.firefox().launch().await?;

    // let mut tasks = JoinSet::new();

    // // Create a separate page and task for each provider.
    // for provider in providers {
    //     println!("Starting provider: {}", provider.provider);

    //     let page = browser.new_page().await?;

    //     let provider_name = provider.provider;
    //     let url = provider.url;

    //     tasks.spawn(async move {
    //         let result = scrape_provider(
    //             page,
    //             provider_name.clone(),
    //             url,
    //         )
    //         .await;

    //         (provider_name, result)
    //     });
    // }

    // let mut all_plans: Vec<Value> = Vec::new();

    // // Collect results as each provider finishes.
    // while let Some(result) = tasks.join_next().await {
    //     match result {
    //         Ok((provider_name, Ok(provider_result))) => {
    //             println!("Finished: {}", provider_name);
    //             all_plans.push(provider_result);
    //         }
    //         Ok((provider_name, Err(error))) => {
    //             eprintln!("Failed to scrape {}: {}", provider_name, error);
    //         }
    //         Err(error) => {
    //             eprintln!("Provider task failed: {}", error);
    //         }
    //     }
    // }

    // browser.close().await?;

    let json_data = serde_json::to_string_pretty(&all_plans)?;

    tokio::fs::write(
        "src/json/output.json",
        json_data,
    )
    .await?;

    println!("All providers processed.");

    println!("Starting data preprocessing...");

    data_preprocessing::preprocess_data()?;

    println!("Data preprocessing completed.");
    Ok(())
}