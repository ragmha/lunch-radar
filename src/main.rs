use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use anyhow::Result;
use reqwest::Client;
use rmcp::{
    ErrorData as McpError, ServerHandler, ServiceExt,
    handler::server::{router::tool::ToolRouter, wrapper::Parameters},
    model::{CallToolResult, ContentBlock, ServerCapabilities, ServerConfig},
    schemars, tool, tool_handler, tool_router,
    transport::stdio,
};
use scraper::{ElementRef, Html, Selector};
use serde::{Deserialize, Serialize};
use tokio::sync::RwLock;

const SOURCE_URL: &str = "https://keilamenuu-app.azurewebsites.net/";
const CACHE_TTL: Duration = Duration::from_secs(600);

#[derive(Clone, Debug, Default, Deserialize, Serialize, schemars::JsonSchema)]
struct MenuItem {
    course: Option<String>,
    dish: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    sides: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    notes: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, schemars::JsonSchema)]
struct Restaurant {
    name: String,
    area: String,
    items: Vec<MenuItem>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, schemars::JsonSchema)]
struct Menu {
    date: String,
    source: String,
    restaurants: Vec<Restaurant>,
}

fn text_for(element: ElementRef<'_>, selector: &Selector) -> String {
    element
        .select(selector)
        .next()
        .map(|child| child.text().collect::<Vec<_>>().join(" ").trim().to_owned())
        .unwrap_or_default()
}

fn parse_menu(html: &str) -> Menu {
    let doc = Html::parse_document(html);
    let date_sel = Selector::parse(".date").expect("valid selector");
    let cards_sel = Selector::parse("section.card").expect("valid selector");
    let name_sel = Selector::parse(".rn").expect("valid selector");
    let area_sel = Selector::parse(".loc").expect("valid selector");
    let items_sel = Selector::parse(".mi").expect("valid selector");
    let label_sel = Selector::parse(".ml").expect("valid selector");
    let dish_sel = Selector::parse(".md").expect("valid selector");
    let notes_sel = Selector::parse(".par").expect("valid selector");

    let mut restaurants = Vec::new();
    for card in doc.select(&cards_sel) {
        let mut restaurant = Restaurant {
            name: text_for(card, &name_sel),
            area: text_for(card, &area_sel),
            items: Vec::new(),
        };
        let mut current_course: Option<String> = None;
        for item in card.select(&items_sel) {
            let label = text_for(item, &label_sel);
            if !label.is_empty() {
                current_course = Some(label);
            }
            let Some(dish_el) = item.select(&dish_sel).next() else {
                continue;
            };
            let full = dish_el
                .text()
                .collect::<Vec<_>>()
                .join(" ")
                .trim()
                .to_owned();
            let note = dish_el
                .select(&notes_sel)
                .next()
                .map(|n| n.text().collect::<Vec<_>>().join(" ").trim().to_owned())
                .filter(|n| !n.is_empty());
            let dish = note
                .as_ref()
                .and_then(|n| full.strip_suffix(n))
                .unwrap_or(&full)
                .trim()
                .to_owned();
            if dish.is_empty() {
                continue;
            }
            if let Some(side) = dish.strip_prefix('&') {
                if let Some(previous) = restaurant.items.last_mut() {
                    previous.sides.push(side.trim().to_owned());
                }
            } else {
                restaurant.items.push(MenuItem {
                    course: current_course.clone(),
                    dish,
                    sides: Vec::new(),
                    notes: note,
                });
            }
        }
        restaurants.push(restaurant);
    }

    Menu {
        date: doc
            .select(&date_sel)
            .next()
            .map(|e| e.text().collect::<Vec<_>>().join(" ").trim().to_owned())
            .unwrap_or_default(),
        source: SOURCE_URL.to_owned(),
        restaurants,
    }
}

#[derive(Deserialize, schemars::JsonSchema)]
struct MenuArgs {
    #[schemars(description = "Optional case-insensitive substring of restaurant name or area")]
    restaurant: Option<String>,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct SearchArgs {
    #[schemars(description = "Dish, ingredient, dietary code or note to search for")]
    query: String,
}

#[derive(Clone)]
struct LunchServer {
    client: Client,
    cache: Arc<RwLock<Option<(Instant, Menu)>>>,
    tool_router: ToolRouter<Self>,
}

#[tool_router]
impl LunchServer {
    fn new() -> Result<Self> {
        Ok(Self {
            client: Client::builder()
                .timeout(Duration::from_secs(15))
                .user_agent(concat!("lunch-radar/", env!("CARGO_PKG_VERSION")))
                .build()?,
            cache: Arc::default(),
            tool_router: Self::tool_router(),
        })
    }

    async fn get_menu(&self) -> Result<Menu, McpError> {
        if let Some((at, menu)) = self.cache.read().await.as_ref() {
            if at.elapsed() < CACHE_TTL {
                return Ok(menu.clone());
            }
        }
        let response = self
            .client
            .get(SOURCE_URL)
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .map_err(|e| {
                McpError::internal_error(format!("Fetching lunch menu failed: {e}"), None)
            })?;
        let html = response.text().await.map_err(|e| {
            McpError::internal_error(format!("Reading lunch menu failed: {e}"), None)
        })?;
        let menu = parse_menu(&html);
        if menu.restaurants.is_empty() {
            return Err(McpError::internal_error(
                format!(
                    "No restaurant menus found at {SOURCE_URL}; the page layout may have changed."
                ),
                None,
            ));
        }
        *self.cache.write().await = Some((Instant::now(), menu.clone()));
        Ok(menu)
    }

    #[tool(
        description = "Get today's lunch menu, optionally filtered by restaurant name or area. Includes menu date, dishes, sides, and dietary notes.",
        annotations(read_only_hint = true, open_world_hint = true, idempotent_hint = true)
    )]
    async fn get_todays_menu(
        &self,
        Parameters(args): Parameters<MenuArgs>,
    ) -> Result<CallToolResult, McpError> {
        let mut menu = self.get_menu().await?;
        if let Some(filter) = args.restaurant {
            let filter = filter.to_lowercase();
            menu.restaurants.retain(|r| {
                r.name.to_lowercase().contains(&filter) || r.area.to_lowercase().contains(&filter)
            });
        }
        json_result(&menu)
    }

    #[tool(
        description = "Search today's dishes, sides and dietary notes. Multi-character queries match text; a single letter such as G matches a complete dietary-code token, not arbitrary text.",
        annotations(read_only_hint = true, open_world_hint = true, idempotent_hint = true)
    )]
    async fn search_dishes(
        &self,
        Parameters(args): Parameters<SearchArgs>,
    ) -> Result<CallToolResult, McpError> {
        let menu = self.get_menu().await?;
        let query = args.query.trim().to_lowercase();
        let mut matches = Vec::new();
        for restaurant in &menu.restaurants {
            for item in &restaurant.items {
                let haystack = format!(
                    "{} {} {} {}",
                    item.dish,
                    item.notes.as_deref().unwrap_or(""),
                    item.sides.join(" "),
                    item.course.as_deref().unwrap_or("")
                )
                .to_lowercase();
                let found = if query.chars().count() == 1 {
                    haystack
                        .split(|c: char| !c.is_ascii_alphanumeric())
                        .any(|word| word == query)
                } else {
                    haystack.contains(&query)
                };
                if found {
                    matches.push(serde_json::json!({"restaurant": restaurant.name, "course": item.course, "dish": item.dish, "sides": item.sides, "notes": item.notes}));
                }
            }
        }
        json_result(&matches)
    }
}

fn json_result<T: Serialize>(value: &T) -> Result<CallToolResult, McpError> {
    let text = serde_json::to_string_pretty(value).map_err(|e| {
        McpError::internal_error(format!("Serializing menu result failed: {e}"), None)
    })?;
    Ok(CallToolResult::success(vec![ContentBlock::text(text)]))
}

#[tool_handler]
impl ServerHandler for LunchServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_instructions("Read-only access to today's public lunch menus in Keilaniemi, Espoo. Use get_todays_menu or search_dishes.")
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    let service = LunchServer::new()?.serve(stdio()).await?;
    service.waiting().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = r#"
    <header><p class="date">Monday 30.11.2026</p></header>
    <section class="card"><p class="rn">ISS FG</p><p class="loc">Office area</p><div class="mi"><span class="ml">Soup</span><span class="md">Tomato soup</span></div></section>
    <section class="card"><p class="rn">Nest</p><p class="loc">Main area</p><div class="mi"><span class="ml">Plate 1</span><span class="md">Meatballs<span class="par">(L, G)</span></span></div></section>
    <section class="card"><p class="rn">Cafe</p><p class="loc">West area</p><div class="mi span"><span class="ml">Nordic Buffet</span></div><div class="mi"><span class="md mdm">Chicken &amp; rice</span></div><div class="mi"><span class="md mdm">&amp; Salad</span></div></section>
    "#;

    #[test]
    fn parses_three_restaurants_and_notes() {
        let menu = parse_menu(FIXTURE);
        assert_eq!(menu.date, "Monday 30.11.2026");
        assert_eq!(menu.restaurants.len(), 3);
        assert_eq!(
            menu.restaurants[1].items[0].notes.as_deref(),
            Some("(L, G)")
        );
    }

    #[test]
    fn cafe_lines_become_sides() {
        let menu = parse_menu(FIXTURE);
        let cafe = &menu.restaurants[2];
        assert_eq!(cafe.items[0].course.as_deref(), Some("Nordic Buffet"));
        assert_eq!(cafe.items[0].sides, vec!["Salad"]);
    }

    #[test]
    fn unrelated_page_has_no_restaurants() {
        assert!(parse_menu("<p>Page changed</p>").restaurants.is_empty());
    }
}
