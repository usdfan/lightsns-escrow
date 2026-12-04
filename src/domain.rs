use serde::{Deserialize, Serialize};

pub type Result<T> = std::result::Result<T, String>;
pub const MAX_CENTS: i64 = 100_000_000_000;
pub fn two() -> u32 {
    2
}

// Money never passes through floating point, including input and fee calculation.
#[cfg(test)]
pub fn cents(s: &str) -> Result<i64> {
    amount(s, 2)
}
pub fn amount(s: &str, decimals: u32) -> Result<i64> {
    if decimals > 8 {
        return Err("货币精度最多支持八位小数".into());
    }
    let parts: Vec<_> = s.split('.').collect();
    if parts.is_empty()
        || parts.len() > 2
        || parts[0].is_empty()
        || !parts[0].bytes().all(|b| b.is_ascii_digit())
        || parts[0].len() > 12
    {
        return Err("金额格式错误或过大".into());
    }
    let fraction = parts.get(1).copied().unwrap_or("");
    if fraction.len() > decimals as usize
        || !fraction.bytes().all(|b| b.is_ascii_digit())
        || (parts.len() == 2 && fraction.is_empty())
    {
        return Err(format!("当前货币最多保留 {decimals} 位小数"));
    }
    let whole: i64 = parts[0].parse().map_err(|_| "金额过大")?;
    let tail: i64 = if fraction.is_empty() {
        0
    } else {
        fraction.parse::<i64>().map_err(|_| "金额格式错误")?
            * 10i64.pow(decimals - fraction.len() as u32)
    };
    let value = whole
        .checked_mul(10i64.pow(decimals))
        .and_then(|v| v.checked_add(tail))
        .ok_or("金额过大")?;
    if value > MAX_CENTS {
        return Err("金额超过模块上限".into());
    }
    Ok(value)
}
#[cfg(test)]
pub fn money(n: i64) -> String {
    format!(
        "{}{}.{:02}",
        if n < 0 { "-" } else { "" },
        n.abs() / 100,
        n.abs() % 100
    )
}
pub fn format_amount(n: i64, decimals: u32) -> String {
    if decimals == 0 {
        return n.to_string();
    }
    let scale = 10i64.pow(decimals);
    format!(
        "{}{}.{:0width$}",
        if n < 0 { "-" } else { "" },
        n.abs() / scale,
        n.abs() % scale,
        width = decimals as usize
    )
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Tier {
    pub days: i64,
    pub rate_bps: i64,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    pub revision: i64,
    pub enabled: bool,
    pub currency: String,
    #[serde(default = "two")]
    pub decimals: u32,
    pub min_amount: String,
    pub max_amount: String,
    #[serde(default = "default_order_limit")]
    pub max_ongoing_orders: u32,
    #[serde(default)]
    pub support_url: String,
    #[serde(default = "default_title_placeholder")]
    pub title_placeholder: String,
    #[serde(default)]
    pub exchange_enabled: bool,
    #[serde(default)]
    pub exchange_currency: String,
    #[serde(default)]
    pub exchange_rate: String,
    #[serde(default = "default_split_remainder")]
    pub split_remainder: String,
    pub start: String,
    pub expiry: String,
    pub tiers: Vec<Tier>,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            revision: 1,
            enabled: false,
            currency: "money".into(),
            decimals: 2,
            min_amount: "1.00".into(),
            max_amount: "10000.00".into(),
            max_ongoing_orders: default_order_limit(),
            support_url: String::new(),
            title_placeholder: default_title_placeholder(),
            exchange_enabled: false,
            exchange_currency: String::new(),
            exchange_rate: String::new(),
            split_remainder: default_split_remainder(),
            start: "delivery".into(),
            expiry: "auto".into(),
            tiers: vec![
                Tier {
                    days: 3,
                    rate_bps: 100,
                },
                Tier {
                    days: 7,
                    rate_bps: 200,
                },
                Tier {
                    days: 15,
                    rate_bps: 300,
                },
                Tier {
                    days: 30,
                    rate_bps: 500,
                },
            ],
        }
    }
}
impl Config {
    pub fn validate(&self) -> Result<()> {
        if self.title_placeholder.chars().count() > 200
            || self.title_placeholder.chars().any(char::is_control)
        {
            return Err("商品名称示例限200个字，不能包含换行或控制字符".into());
        }
        if self.exchange_currency.chars().count() > 24
            || self.exchange_currency.chars().any(char::is_control)
            || self.exchange_rate.len() > 32
        {
            return Err("换算单位限24个字，兑换比例限32个字符".into());
        }
        if self.exchange_enabled
            && (self.exchange_currency.trim().is_empty()
                || !valid_display_rate(&self.exchange_rate))
        {
            return Err(
                "开启换算时请填写法币单位和大于0的兑换比例（整数最多12位，小数最多8位）".into(),
            );
        }
        if !["buyer", "seller", "site"].contains(&self.split_remainder.as_str()) {
            return Err("请选择买家、卖家或站长承担均摊差额".into());
        }
        if self.max_ongoing_orders > 10000 {
            return Err("进行中订单上限须为 0–10000，0 表示不限制".into());
        }
        if !valid_support_url(&self.support_url) {
            return Err("客服链接须为 http/https 地址或以 / 开头的站内地址".into());
        }
        if self.currency.is_empty() || self.currency.len() > 96 || self.decimals > 8 {
            return Err("请选择有效的钱包货币，精度最多八位小数".into());
        }
        if !["payment", "delivery"].contains(&self.start.as_str())
            || !["auto", "manual"].contains(&self.expiry.as_str())
        {
            return Err("起算时间或到期处理方式无效".into());
        }
        if amount(&self.min_amount, self.decimals)? < 1
            || amount(&self.max_amount, self.decimals)? < amount(&self.min_amount, self.decimals)?
        {
            return Err("交易限额无效".into());
        }
        if self.tiers.is_empty() || self.tiers.len() > 20 {
            return Err("请设置 1 至 20 个周期档位".into());
        }
        let mut prev = (0, -1);
        for t in &self.tiers {
            if t.days <= prev.0
                || t.days > 365
                || t.rate_bps <= prev.1
                || t.rate_bps > 10000
                || t.rate_bps < 0
            {
                return Err(
                    "周期须为 1–365 天且不重复，按天数递增，费率随周期严格递增，范围 0–100%".into(),
                );
            }
            prev = (t.days, t.rate_bps);
        }
        Ok(())
    }
}
fn default_order_limit() -> u32 {
    3
}
fn default_title_placeholder() -> String {
    "例如：二手相机 / 设计服务".into()
}
fn valid_display_rate(value: &str) -> bool {
    let parts: Vec<_> = value.split('.').collect();
    parts.len() <= 2
        && !parts[0].is_empty()
        && parts[0].len() <= 12
        && parts[0].bytes().all(|b| b.is_ascii_digit())
        && (parts.len() == 1
            || (!parts[1].is_empty()
                && parts[1].len() <= 8
                && parts[1].bytes().all(|b| b.is_ascii_digit())))
        && value.bytes().any(|b| (b'1'..=b'9').contains(&b))
}
fn default_split_remainder() -> String {
    "site".into()
}
fn legacy_split_remainder() -> String {
    "buyer".into()
}
pub fn valid_support_url(value: &str) -> bool {
    if value.is_empty() {
        return true;
    }
    if value.len() > 2048
        || value.chars().any(|c| {
            c.is_whitespace() || c.is_control() || ['\\', '<', '>', '\"', '\'', '`'].contains(&c)
        })
    {
        return false;
    }
    if value.starts_with('/') {
        return !value.starts_with("//");
    }
    let Some(rest) = value
        .strip_prefix("https://")
        .or_else(|| value.strip_prefix("http://"))
    else {
        return false;
    };
    !rest.split(['/', '?', '#']).next().unwrap_or("").is_empty()
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Quote {
    pub principal: i64,
    pub fee: i64,
    pub buyer_fee: i64,
    pub seller_fee: i64,
    pub buyer_total: i64,
    pub seller_net: i64,
    #[serde(default)]
    pub site_fee: i64,
}
#[cfg(test)]
pub fn quote(principal: i64, bps: i64, mode: &str) -> Result<Quote> {
    quote_with_remainder(principal, bps, mode, "buyer")
}
pub fn quote_with_remainder(
    principal: i64,
    bps: i64,
    mode: &str,
    remainder: &str,
) -> Result<Quote> {
    if !(1..=MAX_CENTS).contains(&principal) || !(0..=10000).contains(&bps) {
        return Err("金额或费率无效".into());
    }
    if !["buyer", "seller", "site"].contains(&remainder) {
        return Err("均摊差额承担方式无效".into());
    }
    let nominal = (principal * bps + 9999) / 10000;
    let site_fee = if mode == "split" && remainder == "site" {
        nominal % 2
    } else {
        0
    };
    let fee = nominal - site_fee;
    let buyer_fee = match mode {
        "buyer" => fee,
        "seller" => 0,
        "split" => {
            if remainder == "buyer" {
                (fee + 1) / 2
            } else {
                fee / 2
            }
        }
        _ => return Err("手续费承担方式无效".into()),
    };
    Ok(Quote {
        principal,
        fee,
        buyer_fee,
        seller_fee: fee - buyer_fee,
        buyer_total: principal + buyer_fee,
        seller_net: principal - (fee - buyer_fee),
        site_fee,
    })
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Order {
    pub id: u64,
    #[serde(default)]
    pub order_no: String,
    pub creator: u64,
    pub buyer: u64,
    pub seller: u64,
    pub request_key: String,
    pub title: String,
    pub description: String,
    pub fee_mode: String,
    #[serde(default = "legacy_split_remainder")]
    pub split_remainder: String,
    pub days: i64,
    pub rate_bps: i64,
    pub quote: Quote,
    pub config_revision: i64,
    pub currency: String,
    pub start: String,
    pub expiry: String,
    #[serde(default = "two")]
    pub decimals: u32,
    pub state: String,
    pub created_at: i64,
    pub paid_at: i64,
    pub delivered_at: i64,
    pub deadline: i64,
    pub closed_at: i64,
    pub delivery: String,
}
#[derive(Debug, Clone, PartialEq)]
pub struct Posting {
    pub user: u64,
    pub amount: i64,
}
#[derive(Debug, Clone)]
pub struct Effect {
    pub postings: Vec<Posting>,
    pub revenue: i64,
}
impl Order {
    pub fn party(&self, uid: u64) -> bool {
        uid > 0 && (uid == self.buyer || uid == self.seller)
    }
    pub fn held(&self) -> bool {
        ["funded", "delivered", "refund_requested", "disputed"].contains(&self.state.as_str())
    }
    pub fn transition(
        &mut self,
        action: &str,
        actor: u64,
        admin: bool,
        now: i64,
        note: &str,
    ) -> Result<Effect> {
        if !self.party(actor) && !admin && action != "expire" {
            return Err("无权操作此订单".into());
        }
        let mut e = Effect {
            postings: vec![],
            revenue: 0,
        };
        match action {
            "accept" if self.state == "pending" && actor != self.creator && self.party(actor) => {
                self.state = "awaiting_payment".into()
            }
            "cancel"
                if ["pending", "awaiting_payment"].contains(&self.state.as_str())
                    && self.party(actor) =>
            {
                self.state = "cancelled".into();
                self.closed_at = now;
            }
            "fund" if self.state == "awaiting_payment" && actor == self.buyer => {
                self.state = "funded".into();
                self.paid_at = now;
                if self.start == "payment" {
                    self.deadline = now + self.days * 86400;
                }
                e.postings.push(Posting {
                    user: self.buyer,
                    amount: -self.quote.buyer_total,
                });
            }
            "deliver"
                if self.state == "funded"
                    && actor == self.seller
                    && (self.deadline == 0 || now < self.deadline) =>
            {
                if note.trim().is_empty() {
                    return Err("请填写交付说明或物流单号".into());
                }
                self.state = "delivered".into();
                self.delivery = note.into();
                self.delivered_at = now;
                if self.start == "delivery" {
                    self.deadline = now + self.days * 86400;
                }
            }
            "complete" if self.state == "delivered" && actor == self.buyer => {
                self.release(now, &mut e)
            }
            "refund_request" | "refund_dispute"
                if ["funded", "delivered"].contains(&self.state.as_str())
                    && actor == self.buyer =>
            {
                if note.trim().is_empty() {
                    return Err("请填写退款理由".into());
                }
                self.state = if action == "refund_dispute" {
                    "disputed"
                } else {
                    "refund_requested"
                }
                .into();
            }
            "dispute" if self.held() && self.party(actor) => {
                if note.trim().is_empty() {
                    return Err("请填写争议理由和证据说明".into());
                }
                self.state = "disputed".into();
            }
            "refund" if self.state == "refund_requested" && actor == self.seller => {
                self.refund(now, &mut e)
            }
            "admin_release" if self.held() && admin => {
                if note.trim().is_empty() {
                    return Err("裁决必须填写理由".into());
                }
                self.release(now, &mut e);
            }
            "admin_refund" if self.held() && admin => {
                if note.trim().is_empty() {
                    return Err("裁决必须填写理由".into());
                }
                self.refund(now, &mut e);
            }
            // Only the authenticated scheduler can reach this action in the adapter.
            "expire"
                if ["funded", "delivered"].contains(&self.state.as_str())
                    && self.deadline > 0
                    && now >= self.deadline =>
            {
                if self.expiry == "manual" {
                    self.state = "disputed".into();
                } else if self.state == "delivered" {
                    self.release(now, &mut e);
                } else {
                    self.refund(now, &mut e);
                }
            }
            _ => return Err("订单状态已改变，或当前身份不能执行此操作；请刷新后重试".into()),
        }
        Ok(e)
    }
    fn release(&mut self, now: i64, e: &mut Effect) {
        self.state = "completed".into();
        self.closed_at = now;
        e.postings.push(Posting {
            user: self.seller,
            amount: self.quote.seller_net,
        });
        e.revenue = self.quote.fee;
    }
    fn refund(&mut self, now: i64, e: &mut Effect) {
        self.state = "refunded".into();
        self.closed_at = now;
        e.postings.push(Posting {
            user: self.buyer,
            amount: self.quote.buyer_total,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn display_settings_upgrade_without_enabling_conversion() {
        let mut old = serde_json::to_value(Config::default()).unwrap();
        for key in [
            "title_placeholder",
            "exchange_enabled",
            "exchange_currency",
            "exchange_rate",
        ] {
            old.as_object_mut().unwrap().remove(key);
        }
        let upgraded: Config = serde_json::from_value(old).unwrap();
        assert_eq!(upgraded.title_placeholder, "例如：二手相机 / 设计服务");
        assert!(!upgraded.exchange_enabled);
        assert!(upgraded.exchange_currency.is_empty());
        assert!(upgraded.validate().is_ok());
    }
    #[test]
    fn display_conversion_requires_a_positive_plain_decimal_rate() {
        let mut c = Config {
            exchange_enabled: true,
            exchange_currency: "美元".into(),
            ..Config::default()
        };
        for rate in ["100", "0.01", "0.00000001", "999999999999.12345678"] {
            c.exchange_rate = rate.into();
            assert!(c.validate().is_ok(), "{rate}");
        }
        for rate in [
            "",
            "0",
            "0.000",
            "-1",
            "1e2",
            "NaN",
            "1.",
            ".1",
            "1.123456789",
            "1000000000000",
        ] {
            c.exchange_rate = rate.into();
            assert!(c.validate().is_err(), "{rate}");
        }
        c.exchange_rate = "100".into();
        c.exchange_currency.clear();
        assert!(c.validate().is_err());
        c.exchange_enabled = false;
        assert!(c.validate().is_ok());
        c.title_placeholder = "任意商品示例".into();
        assert!(c.validate().is_ok());
        c.title_placeholder = "长".repeat(201);
        assert!(c.validate().is_err());
    }
    pub fn order() -> Order {
        Order {
            order_no: String::new(),
            id: 1,
            creator: 1,
            buyer: 1,
            seller: 2,
            request_key: "example-key-12345".into(),
            title: "商品".into(),
            description: "双方约定".into(),
            fee_mode: "split".into(),
            split_remainder: "buyer".into(),
            days: 3,
            rate_bps: 100,
            quote: quote(10001, 100, "split").unwrap(),
            config_revision: 1,
            currency: "money".into(),
            decimals: 2,
            start: "delivery".into(),
            expiry: "auto".into(),
            state: "pending".into(),
            created_at: 1,
            paid_at: 0,
            delivered_at: 0,
            deadline: 0,
            closed_at: 0,
            delivery: String::new(),
        }
    }
    #[test]
    fn strict_money() {
        for s in [
            "-1",
            "NaN",
            "1e2",
            " 1",
            "1.001",
            ".1",
            "1.",
            "+1",
            "99999999999",
        ] {
            assert!(cents(s).is_err(), "{s}");
        }
        assert_eq!(cents("123.4").unwrap(), 12340);
        assert_eq!(money(-12340), "-123.40");
    }
    #[test]
    fn every_remainder_policy_preserves_wallet_and_fee_totals() {
        for p in [1, 2, 99, 10000, 10001, MAX_CENTS] {
            for rate in [0, 1, 100, 101, 9999, 10000] {
                for mode in ["buyer", "seller", "split"] {
                    for remainder in ["site", "buyer", "seller"] {
                        let q = quote_with_remainder(p, rate, mode, remainder).unwrap();
                        let nominal = (p * rate + 9999) / 10000;
                        assert_eq!(q.buyer_total, q.seller_net + q.fee);
                        assert_eq!(q.buyer_fee + q.seller_fee, q.fee);
                        assert_eq!(q.fee + q.site_fee, nominal);
                        assert!(q.seller_net >= 0);
                        assert_eq!(
                            q.site_fee,
                            if mode == "split" && remainder == "site" {
                                nominal % 2
                            } else {
                                0
                            }
                        );
                    }
                }
            }
        }
        let site = quote_with_remainder(100, 100, "split", "site").unwrap();
        assert_eq!(
            (site.buyer_fee, site.seller_fee, site.site_fee, site.fee),
            (0, 0, 1, 0)
        );
        let buyer = quote_with_remainder(100, 100, "split", "buyer").unwrap();
        let seller = quote_with_remainder(100, 100, "split", "seller").unwrap();
        assert_eq!((buyer.buyer_fee, buyer.seller_fee), (1, 0));
        assert_eq!((seller.buyer_fee, seller.seller_fee), (0, 1));
    }
    #[test]
    fn old_orders_keep_their_original_fee_rule_but_new_settings_default_to_site() {
        let mut legacy = serde_json::to_value(order()).unwrap();
        legacy.as_object_mut().unwrap().remove("split_remainder");
        legacy["quote"].as_object_mut().unwrap().remove("site_fee");
        let old: Order = serde_json::from_value(legacy).unwrap();
        assert_eq!(old.split_remainder, "buyer");
        assert_eq!(old.quote.site_fee, 0);
        assert_eq!(old.quote.buyer_fee, 51);
        let mut settings = serde_json::to_value(Config::default()).unwrap();
        settings.as_object_mut().unwrap().remove("split_remainder");
        let c: Config = serde_json::from_value(settings).unwrap();
        assert_eq!(c.split_remainder, "site");
        let mut invalid = c;
        invalid.split_remainder = "invalid".into();
        assert!(invalid.validate().is_err());
    }
    #[test]
    fn refund_escalation_is_buyer_only_and_freezes_expiry() {
        let mut o = order();
        o.state = "delivered".into();
        o.deadline = 10;
        assert!(o.transition("refund_dispute", 2, false, 5, "理由").is_err());
        assert!(o.transition("refund_dispute", 1, false, 5, "").is_err());
        let e = o
            .transition("refund_dispute", 1, false, 5, "申请退款并介入")
            .unwrap();
        assert_eq!(o.state, "disputed");
        assert!(e.postings.is_empty());
        assert!(o.transition("expire", 0, false, 20, "").is_err());
        assert!(o.transition("refund", 2, false, 20, "").is_err());
    }
    #[test]
    fn wallet_precision_roundtrip_and_rounding() {
        for precision in [0, 2, 4, 8] {
            for n in [0, 1, 99, 10001, MAX_CENTS] {
                assert_eq!(amount(&format_amount(n, precision), precision).unwrap(), n);
            }
        }
        assert!(amount("1.50", 0).is_err());
        let q = quote(101, 100, "split").unwrap();
        assert_eq!(format_amount(q.fee, 0), "2");
        assert_eq!(format_amount(q.buyer_total, 0), "102");
    }
    #[test]
    fn fee_conservation_all_modes() {
        for p in [1, 2, 99, 10001, MAX_CENTS] {
            for r in [0, 1, 100, 9999, 10000] {
                for m in ["buyer", "seller", "split"] {
                    let q = quote(p, r, m).unwrap();
                    assert_eq!(q.buyer_total, q.seller_net + q.fee);
                    assert_eq!(q.buyer_fee + q.seller_fee, q.fee);
                    assert!(q.seller_net >= 0);
                }
            }
        }
    }
    #[test]
    fn counterpart_must_accept() {
        let mut o = order();
        assert!(o.transition("accept", 1, false, 10, "").is_err());
        assert!(o.transition("fund", 1, false, 10, "").is_err());
        o.transition("accept", 2, false, 10, "").unwrap();
        assert!(o.transition("fund", 2, false, 11, "").is_err());
    }
    #[test]
    fn lifecycle_and_duplicate_settlement() {
        let mut o = order();
        o.transition("accept", 2, false, 10, "").unwrap();
        let pay = o.transition("fund", 1, false, 11, "").unwrap();
        assert_eq!(o.deadline, 0);
        o.transition("deliver", 2, false, 20, "已交付").unwrap();
        assert_eq!(o.deadline, 20 + 3 * 86400);
        let done = o.transition("complete", 1, false, 30, "").unwrap();
        assert_eq!(
            -pay.postings[0].amount,
            done.postings[0].amount + done.revenue
        );
        assert!(o.transition("complete", 1, false, 31, "").is_err());
        assert!(o
            .transition("admin_refund", 3, true, 31, "重复退款")
            .is_err());
    }
    #[test]
    fn disputes_block_expiry() {
        let mut o = order();
        o.state = "delivered".into();
        o.deadline = 100;
        o.transition("dispute", 2, false, 99, "证据").unwrap();
        assert!(o.transition("expire", 0, false, 101, "").is_err());
        assert!(o.transition("complete", 1, false, 101, "").is_err());
        assert!(o
            .transition("admin_release", 3, false, 101, "裁决")
            .is_err());
        assert!(o.transition("admin_release", 3, true, 101, "").is_err());
        o.transition("admin_refund", 3, true, 101, "退款裁决")
            .unwrap();
    }
    #[test]
    fn payment_start_no_delivery_refunds() {
        let mut o = order();
        o.start = "payment".into();
        o.transition("accept", 2, false, 1, "").unwrap();
        o.transition("fund", 1, false, 10, "").unwrap();
        assert_eq!(o.deadline, 10 + 3 * 86400);
        assert!(o
            .transition("expire", 0, false, o.deadline - 1, "")
            .is_err());
        let e = o.transition("expire", 0, false, o.deadline, "").unwrap();
        assert_eq!(o.state, "refunded");
        assert_eq!(e.postings[0].amount, o.quote.buyer_total);
        assert_eq!(e.revenue, 0);
    }
    #[test]
    fn manual_expiry_freezes_and_snapshot_survives_config_changes() {
        let mut o = order();
        o.expiry = "manual".into();
        o.state = "delivered".into();
        o.deadline = 10;
        let old = o.quote.clone();
        let mut c = Config::default();
        c.tiers[0].rate_bps = 200;
        o.transition("expire", 0, false, 10, "").unwrap();
        assert_eq!(o.state, "disputed");
        assert_eq!(o.quote, old);
    }
    #[test]
    fn refund_request_freezes_and_refunds_fees() {
        let mut o = order();
        o.state = "delivered".into();
        o.deadline = 5;
        o.transition("refund_request", 1, false, 4, "未收到")
            .unwrap();
        assert!(o.transition("expire", 0, false, 6, "").is_err());
        let e = o.transition("refund", 2, false, 7, "").unwrap();
        assert_eq!(e.postings[0].amount, o.quote.buyer_total);
        assert_eq!(e.revenue, 0);
    }

    #[test]
    fn seller_can_only_refund_after_a_buyer_request() {
        for state in [
            "pending",
            "awaiting_payment",
            "funded",
            "delivered",
            "disputed",
            "completed",
            "refunded",
            "cancelled",
        ] {
            let mut o = order();
            o.state = state.into();
            let before = serde_json::to_string(&o).unwrap();
            assert!(
                o.transition("refund", 2, false, 100, "").is_err(),
                "{state}"
            );
            assert_eq!(serde_json::to_string(&o).unwrap(), before);
        }
        let mut o = order();
        o.state = "refund_requested".into();
        assert!(o.transition("refund", 1, false, 100, "").is_err());
        let e = o.transition("refund", 2, false, 100, "").unwrap();
        assert_eq!(o.state, "refunded");
        assert_eq!(e.postings[0].amount, o.quote.buyer_total);
    }
    #[test]
    fn tiers_reject_invalid_and_nonincreasing_prices() {
        let mut c = Config::default();
        assert!(c.validate().is_ok());
        c.tiers[1].rate_bps = 50;
        assert!(c.validate().is_err());
        c = Config::default();
        c.tiers[0].days = 0;
        assert!(c.validate().is_err());
    }
    #[test]
    fn outsiders_cannot_read_or_act() {
        let mut o = order();
        assert!(!o.party(3));
        assert!(!o.party(0));
        for a in [
            "accept",
            "fund",
            "deliver",
            "complete",
            "refund",
            "dispute",
            "admin_release",
        ] {
            assert!(o.transition(a, 3, false, 100, "理由").is_err());
        }
    }
}
