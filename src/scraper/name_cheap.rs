
use playwright_rs::Page;
use serde_json::{json, Value};
use std::error::Error;
use tokio::time::{sleep, Duration};

// Replace these with the selectors from your existing Namecheap field_mapping.
const PLAN_NAME_SELECTOR: &str = "[data-zid='techSpecsPlanName']";
const PRICE_SELECTOR: &str = "[data-zid='techSpecsPrice']";

const TENURE_SELECTOR: &str = "[data-zid='tabSwitcherLabel']";
const VALUE_CELL_SELECTOR: &str = "[data-zid='techSpecsValueCell']";
const ENABLED_ICON_SELECTOR: &str = "[data-zid='techSpecsEnabledIcon']";

// Each entry is (JSON feature name, selector for its table row).
// Add every feature row from your existing Namecheap field_mapping.
const FEATURE_ROWS: &[(&str, &str)] = &[
    // ("Websites", "YOUR_WEBSITES_ROW_SELECTOR"),
    // ("GB storage", "YOUR_STORAGE_ROW_SELECTOR"),
];

fn clean(text: &str) -> Option<String> {
    let cleaned = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned)
    }
}

async fn extract_prices(
    page: &Page,
    plans: &mut [Value],
) -> Result<(), Box<dyn Error>> {
    let tenure_buttons = page.locator(TENURE_SELECTOR);
    let tenure_count = tenure_buttons.count().await?;

    for i in 0..tenure_count {
        let button = tenure_buttons.nth(i as i32);
        let tenure = clean(&button.inner_text().await?);

        button.click(None).await?;
        sleep(Duration::from_millis(300)).await;

        let price_elements = page.locator(PRICE_SELECTOR);
        let price_count = price_elements.count().await?;

        for plan_index in 0..plans.len() {
            let price = if plan_index < price_count {
                clean(
                    &price_elements
                        .nth(plan_index as i32)
                        .inner_text()
                        .await?,
                )
            } else {
                None
            };

            let entry = json!({
                "tenure": tenure,
                "price": price
            });

            if let Some(prices) = plans[plan_index]["price"]["prices"].as_array_mut() {
                prices.push(entry);
            }
        }
    }

    // Restore the first tenure tab, as the Python implementation does.
    if tenure_count > 0 {
        tenure_buttons.nth(0).click(None).await?;
        sleep(Duration::from_millis(300)).await;
    }

    Ok(())
}

async fn extract_feature_row(
    page: &Page,
    selector: &str,
) -> Result<Vec<Value>, Box<dyn Error>> {
    let row = page.locator(selector);

    if row.count().await? == 0 {
        return Ok(Vec::new());
    }

    let cells = row.locator(VALUE_CELL_SELECTOR);
    let cell_count = cells.count().await?;
    let mut values = Vec::new();

    for i in 0..cell_count {
        let cell = cells.nth(i as i32);
        let text = clean(&cell.inner_text().await?);

        let value = if let Some(text) = text {
            json!(text)
        } else if cell.locator(ENABLED_ICON_SELECTOR).count().await? > 0 {
            json!(true)
        } else {
            Value::Null
        };

        values.push(value);
    }

    Ok(values)
}

pub async fn extract(page: &Page) -> Result<Vec<Value>, Box<dyn Error>> {
    let name_elements = page.locator(PLAN_NAME_SELECTOR);
    let name_count = name_elements.count().await?;

    let mut plans: Vec<Value> = Vec::new();

    for i in 0..name_count {
        let name = name_elements.nth(i as i32).inner_text().await?;

        let Some(name) = clean(&name) else {
            continue;
        };

        plans.push(json!({
            "plan_name": name,
            "price": {
                "plan_name": name,
                "price": []
            },
            "features": {}
        }));
    }

    if plans.is_empty() {
        return Ok(plans);
    }

    extract_prices(page, &mut plans).await?;

    for (feature_name, selector) in FEATURE_ROWS {
        let values = extract_feature_row(page, selector).await?;

        for (index, value) in values.iter().enumerate() {
            if index < plans.len() {
                plans[index]["features"][*feature_name] = value.clone();
            }
        }

        // Match the Python implementation: missing feature values become null.
        for plan in &mut plans {
            if plan["features"].get(*feature_name).is_none() {
                plan["features"][*feature_name] = Value::Null;
            }
        }
    }

    Ok(plans)
}