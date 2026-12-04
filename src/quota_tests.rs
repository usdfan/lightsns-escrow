use super::*;
use std::sync::{
    atomic::{AtomicU64, AtomicUsize, Ordering},
    Arc, Condvar, Mutex,
};

// Model the host's settings-row FOR UPDATE lock and commit/rollback boundary.
// Only committed orders are visible to another creation request.
struct Store {
    config: Config,
    orders: Mutex<Vec<Order>>,
    owner: Mutex<Option<u64>>,
    released: Condvar,
    clients: AtomicU64,
    ids: AtomicU64,
    counts: AtomicUsize,
}
impl Store {
    fn new(limit: u32) -> Arc<Self> {
        Arc::new(Self {
            config: Config {
                enabled: true,
                currency: "credit".into(),
                decimals: 0,
                min_amount: "1".into(),
                max_amount: "10000".into(),
                max_ongoing_orders: limit,
                ..Config::default()
            },
            orders: Mutex::new(vec![]),
            owner: Mutex::new(None),
            released: Condvar::new(),
            clients: AtomicU64::new(1),
            ids: AtomicU64::new(1),
            counts: AtomicUsize::new(0),
        })
    }
}
struct QuotaHost {
    store: Arc<Store>,
    client: u64,
    pending: Mutex<Option<Order>>,
}
impl QuotaHost {
    fn release(&self) {
        let mut owner = self.store.owner.lock().unwrap();
        if *owner == Some(self.client) {
            *owner = None;
            self.store.released.notify_all();
        }
    }
}
impl Drop for QuotaHost {
    fn drop(&mut self) {
        self.release();
    }
}
impl Host for QuotaHost {
    fn call(&self, op: &str, v: Value) -> Result<Value> {
        match op {
            "db.prefix" => return Ok(json!("quota_")),
            "db.begin" => return Ok(json!({"tx":format!("q{}",self.client)})),
            "db.commit" => {
                if let Some(order) = self.pending.lock().unwrap().take() {
                    self.store.orders.lock().unwrap().push(order);
                }
                self.release();
                return Ok(Value::Null);
            }
            "db.rollback" => {
                self.pending.lock().unwrap().take();
                self.release();
                return Ok(Value::Null);
            }
            "random.number" => return Ok(json!({"value":17})),
            "currency.list" => {
                return Ok(json!([{"key":"credit","name":"硬币","decimals":0,"enabled":true}]))
            }
            "user.get" => {
                return Ok(
                    json!({"user_id":2,"public_id":"2002","nickname":"对方","avatar_url":"/avatar.png"}),
                )
            }
            _ => {}
        }
        let sql = v["sql"].as_str().unwrap_or("");
        let p = &v["params"];
        if op == "db.query" {
            if sql.starts_with("SELECT doc FROM") && sql.contains("settings") {
                assert!(sql.ends_with("FOR UPDATE"));
                let mut owner = self.store.owner.lock().unwrap();
                while owner.is_some() && *owner != Some(self.client) {
                    owner = self.store.released.wait(owner).unwrap();
                }
                *owner = Some(self.client);
                return Ok(json!([{"doc":serde_json::to_string(&self.store.config).unwrap()}]));
            }
            if sql.starts_with("SELECT id FROM") {
                let orders = self.store.orders.lock().unwrap();
                return Ok(orders
                    .iter()
                    .find(|o| o.creator == uid(&p[0]) && o.request_key == p[1].as_str().unwrap())
                    .map(|o| json!([{"id":o.id}]))
                    .unwrap_or(json!([])));
            }
            if sql.starts_with("SELECT ID AS user_id") {
                assert_eq!(p[0], "2002");
                return Ok(json!([{"user_id":2}]));
            }
            if sql.starts_with("SELECT COUNT(*)") {
                assert_eq!(
                    *self.store.owner.lock().unwrap(),
                    Some(self.client),
                    "quota must be checked under the creation lock"
                );
                assert!(!v["tx"].as_str().unwrap().is_empty());
                self.store.counts.fetch_add(1, Ordering::SeqCst);
                let user = uid(&p[0]);
                assert_eq!(p[0], p[1]);
                let states: Vec<_> = p.as_array().unwrap()[2..]
                    .iter()
                    .map(|s| s.as_str().unwrap())
                    .collect();
                let count = self
                    .store
                    .orders
                    .lock()
                    .unwrap()
                    .iter()
                    .filter(|o| {
                        (o.buyer == user || o.seller == user) && states.contains(&o.state.as_str())
                    })
                    .count();
                return Ok(json!([{"total":count}]));
            }
            if sql.contains("UNIX_TIMESTAMP() AS now") {
                return Ok(json!([{"now":100}]));
            }
            if sql.starts_with("SELECT o.id,o.doc") {
                return Ok(self.store.orders.lock().unwrap().iter().find(|o|o.id==uid(&p[0])).map(|o|json!([{"id":o.id,"doc":serde_json::to_string(o).unwrap(),"order_no":o.order_no}])).unwrap_or(json!([])));
            }
        }
        if op == "db.execute" {
            if sql.starts_with("INSERT INTO") && sql.contains("escrow_orders") {
                let mut order: Order = serde_json::from_str(p[5].as_str().unwrap()).unwrap();
                order.id = self.store.ids.fetch_add(1, Ordering::SeqCst);
                let id = order.id;
                *self.pending.lock().unwrap() = Some(order);
                return Ok(json!({"affected":1,"last_insert_id":id}));
            }
            if sql.starts_with("INSERT IGNORE") && sql.contains("order_numbers") {
                self.pending.lock().unwrap().as_mut().unwrap().order_no =
                    p[0].as_str().unwrap().into();
                return Ok(json!({"affected":1}));
            }
            if sql.starts_with("INSERT INTO") && sql.contains("escrow_events") {
                return Ok(json!({"affected":1}));
            }
        }
        Err(format!("unexpected quota host call {op} {sql}"))
    }
}
fn submit(store: &Arc<Store>, key: usize, role: &str) -> Result<Value> {
    let client = store.clients.fetch_add(1, Ordering::SeqCst);
    Runtime::new(QuotaHost{store:store.clone(),client,pending:Mutex::new(None)})?.create(&json!({"user_id":1,"params":{"title":"测试商品","description":"测试约定","community_id":"2002","counterparty_user_id":"2","role":role,"revision":"1","amount":"100","days":"3","fee_mode":"split","request_key":format!("quota-request-{key:08}")}}))
}
#[test]
fn old_settings_default_to_three_orders_and_no_service_link() {
    let mut old = json!(Config::default());
    old.as_object_mut().unwrap().remove("max_ongoing_orders");
    old.as_object_mut().unwrap().remove("support_url");
    let config: Config = serde_json::from_value(old).unwrap();
    assert_eq!(config.max_ongoing_orders, 3);
    assert_eq!(config.support_url, "");
    assert!(config.validate().is_ok());
}
#[test]
fn order_limits_and_service_urls_are_validated() {
    let mut config = Config::default();
    config.max_ongoing_orders = 0;
    assert!(config.validate().is_ok());
    config.max_ongoing_orders = 10001;
    assert!(config.validate().is_err());
    for url in [
        "",
        "/u/support",
        "https://www.usd.fan/u/support?a=1&b=2",
        "http://www.usd.fan/help",
    ] {
        assert!(valid_support_url(url), "{url}");
    }
    for url in [
        "javascript:alert(1)",
        "//evil.example",
        "/\\evil.example",
        "https://",
        "https:///help",
        "/x\nfoo",
        "https://example.com/\"x",
    ] {
        assert!(!valid_support_url(url), "{url}");
    }
}
#[test]
fn fourth_order_is_rejected_but_idempotent_retry_and_freed_slots_work() {
    let store = Store::new(3);
    for key in 0..3 {
        submit(&store, key, "buyer").unwrap();
    }
    assert_eq!(
        submit(&store, 3, "buyer").unwrap_err(),
        "订单数超出限额，解除订单限制请联系论坛客服。"
    );
    assert_eq!(store.orders.lock().unwrap().len(), 3);
    assert!(submit(&store, 0, "buyer").is_ok());
    assert_eq!(store.orders.lock().unwrap().len(), 3);
    store.orders.lock().unwrap()[0].state = "cancelled".into();
    assert!(submit(&store, 3, "buyer").is_ok());
    assert_eq!(store.orders.lock().unwrap().len(), 4);
}
#[test]
fn seller_roles_and_a_full_counterparty_are_counted() {
    let store = Store::new(3);
    for key in 0..3 {
        submit(&store, key, "seller").unwrap();
    }
    assert!(submit(&store, 3, "buyer")
        .unwrap_err()
        .starts_with("订单数"));
    for (i, order) in store.orders.lock().unwrap().iter_mut().enumerate() {
        order.seller = 2;
        order.buyer = 100 + i as u64;
    }
    assert!(submit(&store, 4, "buyer")
        .unwrap_err()
        .starts_with("对方订单数"));
    assert_eq!(store.orders.lock().unwrap().len(), 3);
}
#[test]
fn concurrent_creations_cannot_exceed_the_configured_limit() {
    let store = Store::new(3);
    let threads: Vec<_> = (0..12)
        .map(|key| {
            let store = store.clone();
            std::thread::spawn(move || submit(&store, key, "buyer").is_ok())
        })
        .collect();
    assert_eq!(
        threads
            .into_iter()
            .filter_map(|t| t.join().ok())
            .filter(|ok| *ok)
            .count(),
        3
    );
    assert_eq!(store.orders.lock().unwrap().len(), 3);
}
#[test]
fn a_zero_limit_allows_more_orders_without_count_queries() {
    let store = Store::new(0);
    for key in 0..5 {
        submit(&store, key, "buyer").unwrap();
    }
    assert_eq!(store.orders.lock().unwrap().len(), 5);
    assert_eq!(store.counts.load(Ordering::SeqCst), 0);
}
