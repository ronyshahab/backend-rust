use playwright_rs::Page;
use serde_json::{json, Map, Value};
use std::error::Error;

fn clean(text: &str) -> Option<String> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");

    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

async fn extract_price(
    card: &playwright_rs::Locator,
    selector: &str,
) -> Result<Option<String>, Box<dyn Error>> {
    let element = card.locator(selector);

    if element.count().await? == 0 {
        return Ok(None);
    }

    let text = element.first().inner_text().await?;
    Ok(clean(&text))
}

// async fn extract_pricing_data(
//     card: &playwright_rs::Locator,
// ) -> Result<Value, Box<dyn Error>> {
//     let price = extract_price(
//         card,
//         ".priceListing__selectButton .main .price",
//     )
//     .await?;

//     let old_price = extract_price(
//         card,
//         ".priceListing__selectButton .secondary .price",
//     )
//     .await?;

//     let select_button = card.locator(".priceListing__selectButton");
//     let mut tenure = Value::Null;

//     if select_button.count().await? > 0 {
//         if let Some(data_selected) = select_button
//             .get_attribute("data-selected")
//             .await?
//         {
//             if let Ok(data) = serde_json::from_str::<Value>(&data_selected) {
//                 tenure = data
//                     .get("label_top")
//                     .and_then(Value::as_str)
//                     .and_then(clean)
//                     .map(|value| json!(value))
//                     .unwrap_or(Value::Null);
//             }
//         }
//     }

//     Ok(json!({
//         "tenure": tenure,
//         "price": price,
//         "old_price": old_price
//     }))
// }

async fn extract_features(
    card: &playwright_rs::Locator,
) -> Result<Value, Box<dyn Error>> {
    let feature_items = card.locator(
        ".priceListing__background:not(.-hidden) .priceListing__listItem",
    );

    let count = feature_items.count().await?;
    let mut features = Map::new();

    for i in 0..count {
        let item = feature_items.nth(i as i32);
        let text = item.inner_text().await?;

        let Some(text) = clean(&text) else {
            continue;
        };

        let icon = item.locator(".priceListing__listItemIcon");
        let mut svg_path = String::new();

        if icon.count().await? > 0 {
            let path = icon.locator("svg path");

            if path.count().await? > 0 {
                svg_path = path
                    .first()
                    .get_attribute("d")
                    .await?
                    .unwrap_or_default();
            }
        }

        let value = if svg_path.contains("M5.576 11.396") {
            json!(true)
        } else if svg_path.contains("M5.28 4.22") {
            json!(false)
        } else {
            json!(text)
        };

        features.insert(text, value);
    }

    Ok(Value::Object(features))
}



async fn extract_term_prices(
    page: &Page,
) -> Result<Vec<Value>, Box<dyn Error>> {
    let term_cards = page.locator(
        ".product-terms-card-grid .term-card",
    );

    let count = term_cards.count().await?;
    let mut prices = Vec::new();

    for i in 0..count {
        let card = term_cards.nth(i as i32);

        let tenure = extract_price(
            &card,
            ".term-card-head strong",
        )
        .await?;

        let price = extract_price(
            &card,
            ".term-card-price",
        )
        .await?;

        let old_price = extract_price(
            &card,
            ".term-card-body del span",
        )
        .await?;

        prices.push(json!({
            "tenure": tenure,
            "price": price,
            // "old_price": old_price
        }));
    }

    Ok(prices)
}


async fn extract_common_features(
    page: &Page,
) -> Result<Value, Box<dyn Error>> {
    let show_more = page.locator(
        ".priceListing__toggleButton.-showMore",
    );

    if show_more.count().await? > 0 {
        show_more.first().click(None).await?;
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    }

    let compared_section = page.locator(
        ".priceListing__background.featuresHidden",
    );

    if compared_section.count().await? == 0 {
        return Ok(json!({}));
    }

    let section = compared_section.first();
    let lists = section.locator(".priceListing__list");
    let list_count = lists.count().await?;

    let mut features = Map::new();

    for i in 0..list_count {
        let feature_list = lists.nth(i as i32);
        let title = feature_list.locator(".priceListing__listTitle");

        let section_name = if title.count().await? > 0 {
            let text = title.inner_text().await?;
            clean(&text)
        } else {
            None
        };

        let Some(section_name) = section_name else {
            continue;
        };

        let items = feature_list.locator(".priceListing__listItem");
        let item_count = items.count().await?;
        let mut section_features = Map::new();

        for j in 0..item_count {
            let item = items.nth(j as i32);
            let text = item.inner_text().await?;

            if let Some(text) = clean(&text) {
                section_features.insert(text, json!(true));
            }
        }

        features.insert(section_name, Value::Object(section_features));
    }

    Ok(Value::Object(features))
}


pub async fn extract(
    page: &Page,
) -> Result<Vec<Value>, Box<dyn Error>> {
    let common_features = extract_common_features(page).await?;
    let cards = page.locator(".priceListing__item");
    let count = cards.count().await?;

    let mut plans = Vec::new();

    for i in 0..count {
        let card = page.locator(".priceListing__item").nth(i as i32);

        let name = card.locator(".priceListing__title");

        if name.count().await? == 0 {
            continue;
        }

        let name_text = name.first().inner_text().await?;
        let plan_name = clean(&name_text);

        let features = extract_features(&card).await?;

        let button = card.locator(".priceListing__buttonBox");

        let prices = if button.count().await? > 0 {
            button.first().click(None).await?;

            let mut loaded = false;

            for _ in 0..50 {
                if page
                    .locator(".product-terms-card-grid .term-card")
                    .count()
                    .await? > 0
                {
                    loaded = true;
                    break;
                }

                tokio::time::sleep(
                    std::time::Duration::from_millis(100),
                )
                .await;
            }

            let prices = if loaded {
                extract_term_prices(page).await?
            } else {
                Vec::new()
            };

            page.go_back(None).await?;

            for _ in 0..50 {
                if page.locator(".priceListing__item").count().await? > 0 {
                    break;
                }

                tokio::time::sleep(
                    std::time::Duration::from_millis(100),
                )
                .await;
            }

            prices
        } else {
            Vec::new()
        };

        plans.push(json!({
            "plan_name": plan_name,
            "prices": prices,
            "features": features,
            "common_features": common_features
        }));
    }

    Ok(plans)
}
