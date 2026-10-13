
use playwright_rs::Page;
use serde_json::{json, Value};
use std::error::Error;
use tokio::time::{sleep, Duration};

const PLAN_CARD_SELECTOR: &str = "[data-qa^='product-slug_hosting:']";
const PLAN_NAME_SELECTOR: &str = ".h-pricing-card__title";
const PLAN_PRICE_SELECTOR: &str = ".h-pricing-card__current-price";

const PERIOD_SELECTOR: &str = "#period-select";
const PERIOD_OPTION_SELECTOR: &str =
    "#period-select-dropdown li[role='option']";

const TABLE_ROW_SELECTOR: &str = ".h-compare-table-data__feature";
const FEATURE_NAME_SELECTOR: &str = ".h-compare-feature";
const PLAN_FEATURE_SELECTOR: &str = ".h-plan-feature";

const CHECKMARK_SELECTOR: &str =
    "[data-icon-name='ic-checkmark-24']";
const LINE_SELECTOR: &str = "[data-icon-name='ic-line-24']";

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
    let period = page.locator(PERIOD_SELECTOR);

    for tenure_index in 0..4 {
        period.click(None).await?;
        sleep(Duration::from_millis(300)).await;

        let options = page.locator(PERIOD_OPTION_SELECTOR);
        let option_count = options.count().await?;

        if tenure_index >= option_count {
            break;
        }

        let option = options.nth(tenure_index as i32);
        let tenure = option.inner_text().await?;

        option.click(None).await?;
        sleep(Duration::from_millis(500)).await;

        let cards = page.locator(PLAN_CARD_SELECTOR);
        let card_count = cards.count().await?;

        for index in 0..card_count.min(plans.len()) {
            let card = cards.nth(index as i32);

            let price = card
                .locator(PLAN_PRICE_SELECTOR)
                .inner_text()
                .await?;

            let price_entry = json!({
                "tenure": clean(&tenure),
                "price": clean(&price)
            });

            if let Some(prices) = plans[index]["prices"].as_array_mut() {
                prices.push(price_entry);
            }
        }
    }

    Ok(())
}


async fn extract_features(
    page: &Page,
    plans: &mut [Value],
) -> Result<(), Box<dyn Error>> {
    let rows = page.locator(TABLE_ROW_SELECTOR);
    let row_count = rows.count().await?;

    for row_index in 0..row_count {
        let row = rows.nth(row_index as i32);

        let feature_name_locator = row.locator(FEATURE_NAME_SELECTOR);

        if feature_name_locator.count().await? == 0 {
            continue;
        }

        let feature_name = feature_name_locator.inner_text().await?;

        let Some(feature_name) = clean(&feature_name) else {
            continue;
        };

        let features = row.locator(PLAN_FEATURE_SELECTOR);
        let feature_count = features.count().await?;

        for index in 0..feature_count.min(plans.len()) {
            let feature = features.nth(index as i32);

            let value = if feature.locator(CHECKMARK_SELECTOR).count().await? > 0 {
                json!(true)
            } else if feature.locator(LINE_SELECTOR).count().await? > 0 {
                json!(false)
            } else {
                match clean(&feature.inner_text().await?) {
                    Some(text) => json!(text),
                    None => Value::Null,
                }
            };

            if let Some(plan) = plans.get_mut(index) {
                plan["features"][&feature_name] = value;
            }
        }
    }

    Ok(())
}

pub async fn extract(
    page: &Page,
) -> Result<Vec<Value>, Box<dyn Error>> {
    let cards = page.locator(PLAN_CARD_SELECTOR);
    let count = cards.count().await?;

    let mut plans: Vec<Value> = Vec::new();

    for index in 0..count {
        let card = cards.nth(index as i32);

        let name = card
            .locator(PLAN_NAME_SELECTOR)
            .inner_text()
            .await?;

        let Some(name) = clean(&name) else {
            continue;
        };

        if plans.iter().any(|plan| plan["plan_name"] == name) {
            continue;
        }

        plans.push(json!({
            "plan_name": name,
            "price": [],
            "features": {}
        }));
    }

    if plans.is_empty() {
        return Ok(plans);
    }

    
    extract_features(page, &mut plans).await?;
    extract_prices(page, &mut plans).await?;
    Ok(plans)
}