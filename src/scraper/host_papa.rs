
use std::error::Error;

use playwright_rs::Page;
use serde_json::{json, Map, Value};

fn clean(text: String) -> Option<String> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");

    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

async fn extract_pricing_data(
    card: &playwright_rs::Locator,
) -> Result<Value, Box<dyn Error>> {
    let price = card.locator(".plan-price .price");

    if price.count().await? == 0 {
        return Ok(json!({
            "tenure": null,
            "price": null,
            "old_price": null
        }));
    }

    async fn first_text(
        card: &playwright_rs::Locator,
        selector: &str,
    ) -> Result<String, Box<dyn Error>> {
        let locator = card.locator(selector);

        if locator.count().await? == 0 {
            return Ok(String::new());
        }

        Ok(clean(locator.first().inner_text().await?).unwrap_or_default())
    }

    let sign = first_text(card, ".plan-price .sign").await?;
    let integer = first_text(card, ".plan-price .int").await?;
    let decimal = first_text(card, ".plan-price .float").await?;
    let tenure = first_text(card, ".plan-price .terms").await?;

    let price_value = if integer.is_empty() {
        Value::Null
    } else {
        json!(format!("{sign}{integer}{decimal}"))
    };

    Ok(json!({
        "tenure": clean(tenure),
        "price": price_value,
        "old_price": null
    }))
}

async fn extract_feature_tables(
    page: &Page,
    plan_count: usize,
) -> Result<Vec<Map<String, Value>>, Box<dyn Error>> {
    let mut plans_features: Vec<Map<String, Value>> =
        (0..plan_count).map(|_| Map::new()).collect();

    let accordions = page.locator(".accordion-item");

    for accordion_index in 0..accordions.count().await? {
        let accordion = accordions.nth(accordion_index as i32);
        let header = accordion.locator(".accordion-button .headerText");

        if header.count().await? == 0 {
            continue;
        }

        let Some(section_name) =
            clean(header.first().inner_text().await?)
        else {
            continue;
        };

        // Read feature names from the left column.
        let feature_items =
            accordion.locator(".static-list .plan-details-item");

        let mut feature_names: Vec<Option<String>> = Vec::new();

        for feature_index in 0..feature_items.count().await? {
            let item = feature_items.nth(feature_index as i32);
            let feature_text = item.locator(".featureText");

            if feature_text.count().await? == 0 {
                feature_names.push(None);
                continue;
            }

            feature_names.push(
                clean(feature_text.first().inner_text().await?),
            );
        }

        // Read each plan's corresponding feature values.
        let plan_slides = accordion.locator("carousel-wc .swiper-slide");

        let slide_count = plan_slides.count().await?;

        if slide_count == 0 {
            continue;
        }

        for plan_index in 0..plan_count.min(slide_count) {
            let slide = plan_slides.nth(plan_index as i32);
            let value_items =
                slide.locator(".plan-details > .plan-details-item");

            let value_count = value_items.count().await?;
            let mut plan_features = Map::new();

            for feature_index in 0..feature_names.len().min(value_count) {
                let Some(feature_name) =
                    feature_names[feature_index].as_ref()
                else {
                    continue;
                };

                let item = value_items.nth(feature_index as i32);

                let available =
                    item.locator(".featureAvailable").count().await? > 0;

                let unavailable =
                    item.locator(".featureUnavailable").count().await? > 0;

                let value = if available {
                    json!(true)
                } else if unavailable {
                    json!(false)
                } else {
                    let feature_text = item.locator(".featureText");

                    if feature_text.count().await? > 0 {
                        match clean(feature_text.first().inner_text().await?) {
                            Some(text) => json!(text),
                            None => Value::Null,
                        }
                    } else {
                        Value::Null
                    }
                };

                plan_features.insert(feature_name.clone(), value);
            }

            plans_features[plan_index].insert(
                section_name.clone(),
                Value::Object(plan_features),
            );
        }
    }

    Ok(plans_features)
}

pub async fn extract(
    page: &Page
) -> Result<Vec<Value>, Box<dyn Error>> {
    let cards = page.locator(".swiper-wrapper .plan-card");

    let mut plans: Vec<Value> = Vec::new();
    let mut seen_names: Vec<String> = Vec::new();

    for i in 0..cards.count().await? {
        let card = cards.nth(i as i32);
        let name = card.locator(".card-title");

        if name.count().await? == 0 {
            continue;
        }

        let Some(plan_name) = clean(name.first().inner_text().await?) else {
            continue;
        };

        // Skip duplicate plans.
        if seen_names.contains(&plan_name) {
            continue;
        }

        let pricing = extract_pricing_data(&card).await?;

        seen_names.push(plan_name.clone());

        plans.push(json!({
            "plan_name": plan_name,
            "price": [pricing],
            "features": {}
        }));
    }

    // Extract all accordion feature sections.
    let feature_data =
        extract_feature_tables(page, plans.len()).await?;

    // Merge the sections into their corresponding plans.
    for (index, plan) in plans.iter_mut().enumerate() {
        if let Some(features) = feature_data.get(index) {
            plan["features"] = Value::Object(features.clone());
        }
    }

    Ok(plans)
}