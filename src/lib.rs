mod domain;
#[cfg(test)]
mod quota_tests;
use domain::*;
use serde_json::{json, Value};

#[cfg(target_arch = "wasm32")]
wit_bindgen::generate!({ path: "wit", world: "runtime" });

pub trait Host {
    fn call(&self, operation: &str, input: Value) -> Result<Value>;
}
struct Runtime<H: Host> {
    host: H,
    prefix: String,
}
fn num(v: &Value) -> i64 {
    v.as_i64()
        .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
        .unwrap_or(0)
}
fn uid(v: &Value) -> u64 {
    v.as_u64()
        .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
        .unwrap_or(0)
}
fn param<'a>(v: &'a Value, key: &str) -> &'a str {
    v["params"][key].as_str().unwrap_or("")
}
fn text(v: &Value, key: &str, min: usize, max: usize) -> Result<String> {
    let s = param(v, key).trim();
    if s.chars().count() < min || s.chars().count() > max || s.contains('\0') {
        return Err(format!("{key} 长度须为 {min}–{max} 个字符"));
    }
    Ok(s.into())
}
impl<H: Host> Runtime<H> {
    fn new(host: H) -> Result<Self> {
        let p = host.call("db.prefix", json!({}))?;
        let p = p.as_str().ok_or("无法读取数据库前缀")?;
        if !p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            return Err("数据库前缀格式无效".into());
        }
        Ok(Self {
            host,
            prefix: p.into(),
        })
    }
    fn table(&self, suffix: &str) -> String {
        format!("`{}escrow_{suffix}`", self.prefix)
    }
    fn resolve_community(&self, community: &str, viewer: u64, tx: &str) -> Result<Value> {
        if viewer == 0 {
            return Err("请先登录后查询交易对方".into());
        }
        let community = community.trim();
        if community.is_empty()
            || community.chars().count() > 64
            || community.chars().any(char::is_control)
        {
            return Err("请输入有效的对方社区号".into());
        }
        // A custom ls_id replaces the numeric liang in the public profile. Never
        // interpret a bare number as a users.ID or expose a hidden numeric alias.
        let rows=self.query(format!(
            "SELECT ID AS user_id FROM `{}users` WHERE JSON_UNQUOTE(JSON_EXTRACT(meta,'$.ls_id'))=? OR ((JSON_EXTRACT(meta,'$.ls_id') IS NULL OR JSON_TYPE(JSON_EXTRACT(meta,'$.ls_id'))='NULL' OR TRIM(JSON_UNQUOTE(JSON_EXTRACT(meta,'$.ls_id')))='') AND CAST(liang AS CHAR)=?) LIMIT 2",self.prefix),json!([community,community]),tx)?;
        let mut found = Vec::new();
        for row in rows.as_array().ok_or("社区号查询响应无效")? {
            let id = uid(&row["user_id"]);
            if id == 0 {
                continue;
            }
            let user = self.host.call("user.get", json!({"user_id":id}))?;
            let person = person_view(&user);
            if person["community_id"].as_str() == Some(community) {
                found.push(person);
            }
        }
        if found.is_empty() {
            return Err("未找到该社区号对应的用户，请核对后重新输入".into());
        }
        if found.len() != 1 {
            return Err("该社区号对应多个用户，请联系站长核对".into());
        }
        let person = found.remove(0);
        if uid(&person["user_id"]) == viewer {
            return Err("请输入对方的社区号，不能与自己交易".into());
        }
        Ok(person)
    }
    fn trade_parties(&self, input: &Value, tx: &str) -> Result<(u64, u64)> {
        let actor = uid(&input["user_id"]);
        if actor == 0 {
            return Err("请先登录".into());
        }
        let person = self.resolve_community(param(input, "community_id"), actor, tx)?;
        let counterpart = uid(&person["user_id"]);
        if uid(&json!(param(input, "counterparty_user_id"))) != counterpart {
            return Err("交易对方信息已变化，请重新查询社区号并核对昵称、头像".into());
        }
        match param(input, "role") {
            "buyer" => Ok((actor, counterpart)),
            "seller" => Ok((counterpart, actor)),
            _ => Err("请选择你在交易中的身份".into()),
        }
    }
    fn query(&self, sql: String, params: Value, tx: &str) -> Result<Value> {
        self.host.call(
            "db.query",
            json!({"sql":sql,"params":params,"tx":if tx.is_empty(){Value::Null}else{json!(tx)}}),
        )
    }
    fn execute(&self, sql: String, params: Value, tx: &str) -> Result<Value> {
        self.host.call(
            "db.execute",
            json!({"sql":sql,"params":params,"tx":if tx.is_empty(){Value::Null}else{json!(tx)}}),
        )
    }
    fn transaction<T>(&self, f: impl FnOnce(&str) -> Result<T>) -> Result<T> {
        let begin = self.host.call("db.begin", json!({}))?;
        let tx = begin["tx"].as_str().ok_or("宿主未返回事务编号")?;
        match f(tx) {
            Ok(v) => match self.host.call("db.commit", json!({"tx":tx})) {
                Ok(_) => Ok(v),
                Err(e) => {
                    let _ = self.host.call("db.rollback", json!({"tx":tx}));
                    Err(e)
                }
            },
            Err(e) => {
                let _ = self.host.call("db.rollback", json!({"tx":tx}));
                Err(e)
            }
        }
    }
    fn now(&self, tx: &str) -> Result<i64> {
        let n = num(&self.query("SELECT UNIX_TIMESTAMP() AS now".into(), json!([]), tx)?[0]["now"]);
        if n < 1 {
            Err("数据库时间无效".into())
        } else {
            Ok(n)
        }
    }
    fn config(&self, tx: &str, lock: bool) -> Result<Config> {
        let rows = self.query(
            format!(
                "SELECT doc FROM {} WHERE id=1{}",
                self.table("settings"),
                if lock { " FOR UPDATE" } else { "" }
            ),
            json!([]),
            tx,
        )?;
        let s = rows[0]["doc"].as_str().ok_or("请先安装模块数据表")?;
        let c: Config = serde_json::from_str(s).map_err(|e| e.to_string())?;
        c.validate()?;
        Ok(c)
    }
    fn order(&self, id: u64, tx: &str, lock: bool) -> Result<Order> {
        if id == 0 {
            return Err("订单编号无效".into());
        }
        let rows = self.query(
            format!(
                "SELECT o.id,o.doc,n.order_no FROM {} o LEFT JOIN {} n ON n.order_id=o.id WHERE o.id=?{}",
                self.table("orders"),self.table("order_numbers"),
                if lock { " FOR UPDATE" } else { "" }
            ),
            json!([id]),
            tx,
        )?;
        let s = rows[0]["doc"].as_str().ok_or("订单不存在或不可访问")?;
        let mut o: Order = serde_json::from_str(s).map_err(|e| e.to_string())?;
        o.id = uid(&rows[0]["id"]);
        o.order_no = rows[0]["order_no"].as_str().unwrap_or("").into();
        self.assign_number(&mut o, tx)?;
        Ok(o)
    }
    fn assign_number(&self, order: &mut Order, tx: &str) -> Result<()> {
        if !order.order_no.is_empty() {
            return Ok(());
        }
        for _ in 0..32 {
            let random = self
                .host
                .call("random.number", json!({"min":10,"max":99}))?;
            let suffix = random["value"].as_i64().ok_or("订单编号随机数响应无效")?;
            if !(10..=99).contains(&suffix) {
                return Err("订单编号随机数越界".into());
            }
            let candidate = compose_order_number(order.created_at, order.id, suffix)?;
            let result = self.execute(
                format!(
                    "INSERT IGNORE INTO {} (order_no,order_id) VALUES (?,?)",
                    self.table("order_numbers")
                ),
                json!([candidate, order.id]),
                tx,
            )?;
            if num(&result["affected"]) == 1 {
                order.order_no = candidate;
                return Ok(());
            }
            // A concurrent request may already have assigned this legacy order.
            let found = self.query(
                format!(
                    "SELECT order_no FROM {} WHERE order_id=? FOR UPDATE",
                    self.table("order_numbers")
                ),
                json!([order.id]),
                tx,
            )?;
            if let Some(code) = found[0]["order_no"].as_str() {
                order.order_no = code.into();
                return Ok(());
            }
        }
        Err("订单编号分配繁忙，请稍后重试".into())
    }
    fn admin(&self, input: &Value) -> Result<()> {
        if input["from_admin"] != true || input["is_admin"] != true || uid(&input["user_id"]) == 0 {
            return Err("仅站长可通过后台执行此操作".into());
        }
        let a = self.host.call(
            "auth.check",
            json!({"user_id":input["user_id"],"permission":""}),
        )?;
        if a["super_admin"] != true {
            return Err("仅超级管理员可配置或裁决担保交易".into());
        }
        Ok(())
    }
    fn currencies(&self) -> Result<Value> {
        let currencies = self.host.call("currency.list", json!({}))?;
        // currency.list also contains rank counters. Only wallet currencies have a
        // purchase ratio; include the three native wallet keys even when disabled.
        let items:Vec<_>=currencies.as_array().ok_or("钱包货币清单无效")?.iter().filter(|x|["credit","money","extcredits"].contains(&x["key"].as_str().unwrap_or("")) || (!["exp","vip_number","reward_credit","reward_money","recharge_credit","recharge_money","sign","charm","task","invite","online","gift_credit"].contains(&x["key"].as_str().unwrap_or("")) && x["rmb_ratio"].as_f64().unwrap_or(0.0)>0.0)).map(|x|json!({"key":x["key"],"name":x["name"],"decimals":x["decimals"],"enabled":x["enabled"]})).collect();
        Ok(json!(items))
    }
    fn currency(&self, c: &Config) -> Result<Value> {
        let currencies = self.currencies()?;
        let item = currencies
            .as_array()
            .and_then(|a| a.iter().find(|x| x["key"] == c.currency));
        Ok(match item {
            Some(x) => {
                json!({"key":x["key"],"name":x["name"],"decimals":x["decimals"],"enabled":x["enabled"],"available":x["enabled"]==true && num(&x["decimals"])==c.decimals as i64})
            }
            None => {
                json!({"key":c.currency,"name":c.currency,"decimals":c.decimals,"enabled":false,"available":false})
            }
        })
    }
    fn precision(&self, o: &Order) -> Result<()> {
        let currencies = self.currencies()?;
        if !currencies
            .as_array()
            .into_iter()
            .flatten()
            .any(|x| x["key"] == o.currency && num(&x["decimals"]) == o.decimals as i64)
        {
            return Err("钱包货币精度已变更，请站长恢复此订单原有货币精度后再结算".into());
        }
        Ok(())
    }
    fn install(&self) -> Result<Value> {
        for sql in [
            format!("CREATE TABLE IF NOT EXISTS {} (order_no VARCHAR(48) NOT NULL PRIMARY KEY,order_id BIGINT UNSIGNED NOT NULL,UNIQUE KEY order_once(order_id)) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",self.table("order_numbers")),
            format!("CREATE TABLE IF NOT EXISTS {} (id TINYINT UNSIGNED PRIMARY KEY,doc LONGTEXT NOT NULL) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",self.table("settings")),
            format!("CREATE TABLE IF NOT EXISTS {} (id BIGINT UNSIGNED AUTO_INCREMENT PRIMARY KEY,creator BIGINT UNSIGNED NOT NULL,request_key VARCHAR(80) NOT NULL,buyer BIGINT UNSIGNED NOT NULL,seller BIGINT UNSIGNED NOT NULL,state VARCHAR(32) NOT NULL,deadline BIGINT NOT NULL DEFAULT 0,doc LONGTEXT NOT NULL,UNIQUE KEY request_once(creator,request_key),KEY buyer_list(buyer,id),KEY seller_list(seller,id),KEY expiry_queue(state,deadline)) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",self.table("orders")),
            format!("CREATE TABLE IF NOT EXISTS {} (id BIGINT UNSIGNED AUTO_INCREMENT PRIMARY KEY,order_id BIGINT UNSIGNED NOT NULL,actor BIGINT UNSIGNED NOT NULL,action VARCHAR(40) NOT NULL,note TEXT NOT NULL,created_at BIGINT NOT NULL,KEY order_history(order_id,id)) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",self.table("events")),
            format!("CREATE TABLE IF NOT EXISTS {} (order_id BIGINT UNSIGNED PRIMARY KEY,fee_cents BIGINT NOT NULL,created_at BIGINT NOT NULL) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",self.table("revenue")),
        ] { self.execute(sql,json!([]),"")?; }
        let schema=self.query("SELECT CHARACTER_MAXIMUM_LENGTH AS width FROM information_schema.COLUMNS WHERE TABLE_SCHEMA=DATABASE() AND TABLE_NAME=? AND COLUMN_NAME='order_no'".into(),json!([format!("{}escrow_order_numbers",self.prefix)]),"")?;
        if num(&schema[0]["width"]) < 48 {
            self.execute(
                format!(
                    "ALTER TABLE {} MODIFY COLUMN order_no VARCHAR(48) NOT NULL",
                    self.table("order_numbers")
                ),
                json!([]),
                "",
            )?;
        }
        self.execute(
            format!(
                "INSERT IGNORE INTO {} (id,doc) VALUES (1,?)",
                self.table("settings")
            ),
            json!([serde_json::to_string(&Config::default()).map_err(|e| e.to_string())?]),
            "",
        )?;
        self.transaction(|tx| {
            let rows = self.query(
                format!(
                    "SELECT doc FROM {} WHERE id=1 FOR UPDATE",
                    self.table("settings")
                ),
                json!([]),
                tx,
            )?;
            if let Some(c) =
                upgraded_fee_config(rows[0]["doc"].as_str().ok_or("模块设置数据无效")?)?
            {
                let doc = serde_json::to_string(&c).map_err(|e| e.to_string())?;
                self.execute(
                    format!("UPDATE {} SET doc=? WHERE id=1", self.table("settings")),
                    json!([doc]),
                    tx,
                )?;
                self.event(
                    0,
                    0,
                    "settings",
                    "升级默认均摊差额规则为站点减免，修订号更新",
                    self.now(tx)?,
                    tx,
                )?;
            }
            Ok(())
        })?;
        self.host.call("task.define",json!({"name":"sweep","title":"担保交易到期处理","schedule":{"kind":"interval","seconds":60},"payload":{}}))?;
        Ok(Value::Null)
    }
    fn save_config(&self, input: &Value) -> Result<Value> {
        self.admin(input)?;
        let mut c: Config =
            serde_json::from_str(param(input, "config")).map_err(|_| "配置格式不正确")?;
        let currencies = self.currencies()?;
        let selected = currencies
            .as_array()
            .into_iter()
            .flatten()
            .find(|x| x["key"] == c.currency)
            .ok_or("请选择现有钱包货币")?;
        c.decimals = num(&selected["decimals"]) as u32;
        c.support_url = c.support_url.trim().to_owned();
        c.exchange_currency = c.exchange_currency.trim().to_owned();
        c.exchange_rate = c.exchange_rate.trim().to_owned();
        c.validate()?;
        if c.enabled && selected["enabled"] != true {
            return Err("所选钱包货币尚未开启，请选择已启用的货币".into());
        }
        self.transaction(|tx| {
            let old = self.config(tx, true)?;
            if old.revision != c.revision {
                return Err("设置已被其他管理员修改，请刷新后重试".into());
            }
            c.revision += 1;
            self.execute(
                format!("UPDATE {} SET doc=? WHERE id=1", self.table("settings")),
                json!([serde_json::to_string(&c).map_err(|e| e.to_string())?]),
                tx,
            )?;
            self.event(
                0,
                uid(&input["user_id"]),
                "settings",
                &serde_json::to_string(&c).map_err(|e| e.to_string())?,
                self.now(tx)?,
                tx,
            )?;
            Ok(json!({"config":c,"$msg":"设置已保存，已有订单继续使用原规则"}))
        })
    }
    fn event(
        &self,
        id: u64,
        actor: u64,
        action: &str,
        note: &str,
        now: i64,
        tx: &str,
    ) -> Result<()> {
        self.execute(
            format!(
                "INSERT INTO {} (order_id,actor,action,note,created_at) VALUES (?,?,?,?,?)",
                self.table("events")
            ),
            json!([id, actor, action, note, now]),
            tx,
        )?;
        Ok(())
    }
    fn quoted(&self, input: &Value, c: &Config) -> Result<(Tier, Quote)> {
        let days = param(input, "days")
            .parse::<i64>()
            .map_err(|_| "请选择担保周期")?;
        let t = c
            .tiers
            .iter()
            .find(|t| t.days == days)
            .ok_or("周期已停用，请刷新后选择")?
            .clone();
        let p = amount(param(input, "amount"), c.decimals)?;
        if p < amount(&c.min_amount, c.decimals)? || p > amount(&c.max_amount, c.decimals)? {
            return Err("金额不在站长设置的交易限额内".into());
        }
        Ok((
            t.clone(),
            quote_with_remainder(p, t.rate_bps, param(input, "fee_mode"), &c.split_remainder)?,
        ))
    }
    fn check_order_limit(&self, c: &Config, actor: u64, other: u64, tx: &str) -> Result<()> {
        if c.max_ongoing_orders == 0 {
            return Ok(());
        }
        for (user, is_other) in [(actor, false), (other, true)] {
            let states = scope_states("ongoing")?;
            let mut values = vec![json!(user), json!(user)];
            values.extend(states.iter().map(|state| json!(state)));
            let count=self.query(format!("SELECT COUNT(*) AS total FROM {} WHERE (buyer=? OR seller=?) AND state IN ({})",self.table("orders"),vec!["?";states.len()].join(",")),json!(values),tx)?;
            if count[0]["total"].is_null() {
                return Err("暂时无法核对进行中订单数，请稍后重试".into());
            }
            if num(&count[0]["total"]) >= c.max_ongoing_orders as i64 {
                return Err(format!(
                    "{}订单数超出限额，解除订单限制请联系论坛客服。",
                    if is_other { "对方" } else { "" }
                ));
            }
        }
        Ok(())
    }
    fn create(&self, input: &Value) -> Result<Value> {
        let actor = uid(&input["user_id"]);
        if actor == 0 {
            return Err("请先登录".into());
        }
        let title = text(input, "title", 1, 100)?;
        let description = text(input, "description", 1, 5000)?;
        let request_key = text(input, "request_key", 16, 80)?;
        if !request_key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return Err("请求编号无效".into());
        }
        self.transaction(|tx| {
            // Lock configuration first: all creations serialize quota checks and idempotent retries.
            let c=self.config(tx,true)?;
            let old=self.query(format!("SELECT id FROM {} WHERE creator=? AND request_key=?",self.table("orders")),json!([actor,request_key]),tx)?;
            if uid(&old[0]["id"])>0 { let o=self.order(uid(&old[0]["id"]),tx,false)?; return Ok(json!({"order":view(&o),"$msg":"此请求已创建订单"})); }
            let (buyer,seller)=self.trade_parties(input,tx)?;
            if !c.enabled {return Err("站长已暂停新交易，已有订单仍可处理".into());}
            if self.currency(&c)?["available"]!=true {return Err("钱包货币已停用或精度已变化，请联系站长核对模块设置".into());}
            if num(&json!(param(input,"revision")))!=c.revision {return Err("费率或规则已更新，请刷新并重新确认费用".into());}
            self.check_order_limit(&c,actor,if actor==buyer {seller}else{buyer},tx)?;
            let (tier,q)=self.quoted(input,&c)?; let now=self.now(tx)?;
            let mut o=Order{id:0,order_no:String::new(),creator:actor,buyer,seller,request_key:request_key.clone(),title:title.clone(),description:description.clone(),fee_mode:param(input,"fee_mode").into(),split_remainder:c.split_remainder,days:tier.days,rate_bps:tier.rate_bps,quote:q,config_revision:c.revision,currency:c.currency,decimals:c.decimals,start:c.start,expiry:c.expiry,state:"pending".into(),created_at:now,paid_at:0,delivered_at:0,deadline:0,closed_at:0,delivery:String::new()};
            let inserted=self.execute(format!("INSERT INTO {} (creator,request_key,buyer,seller,state,deadline,doc) VALUES (?,?,?,?,?,0,?)",self.table("orders")),json!([actor,request_key,buyer,seller,o.state,serde_json::to_string(&o).map_err(|e|e.to_string())?]),tx)?;
            o.id=uid(&inserted["last_insert_id"]); if o.id==0 {return Err("订单创建未返回编号".into());}
            self.assign_number(&mut o,tx)?;
            self.event(o.id,actor,"create","双方须核对商品、金额、周期和费用后确认",now,tx)?;
            Ok(json!({"order":view(&o),"$msg":"订单已创建，等待对方确认条款"}))
        })
    }
    fn change(&self, id: u64, action: &str, actor: u64, admin: bool, note: &str) -> Result<Value> {
        self.transaction(|tx| {
            let mut o=self.order(id,tx,true)?; let now=self.now(tx)?;
            let e=o.transition(action,actor,admin,now,note)?;
            if !e.postings.is_empty() {self.precision(&o)?;}
            for p in e.postings {
                if p.amount==0 {continue;}
                self.host.call("currency.add",json!({"user_id":p.user,"currency":o.currency,"amount":format_amount(p.amount,o.decimals),"note":format!("担保交易 {} {}",o.order_no,action),"tx":tx}))?;
            }
            self.execute(format!("UPDATE {} SET state=?,deadline=?,doc=? WHERE id=?",self.table("orders")),json!([o.state,o.deadline,serde_json::to_string(&o).map_err(|e|e.to_string())?,id]),tx)?;
            if o.state=="completed" { self.execute(format!("INSERT INTO {} (order_id,fee_cents,created_at) VALUES (?,?,?)",self.table("revenue")),json!([id,e.revenue,now]),tx)?; }
            self.event(id,actor,action,note,now,tx)?;
            Ok(json!({"order":view(&o),"$msg":"订单已更新"}))
        })
    }
    fn detail(&self, input: &Value, admin: bool) -> Result<Value> {
        let supplied = param(input, "order_no").trim();
        let id = if supplied.is_empty() {
            uid(&json!(param(input, "id")))
        } else {
            if !(4..=48).contains(&supplied.len()) || !supplied.bytes().all(|b| b.is_ascii_digit())
            {
                return Err("请输入有效的纯数字订单编号".into());
            }
            let found = self.query(
                format!(
                    "SELECT order_id FROM {} WHERE order_no=?",
                    self.table("order_numbers")
                ),
                json!([supplied]),
                "",
            )?;
            uid(&found[0]["order_id"])
        };
        let o = self.order(id, "", false)?;
        if !admin && !o.party(uid(&input["user_id"])) {
            return Err("订单不存在或不可访问".into());
        }
        let history=self.query(format!("SELECT actor,action,note,created_at FROM {} WHERE order_id=? ORDER BY id DESC LIMIT 200",self.table("events")),json!([o.id]),"")?;
        let users = self.host.call(
            "user.list",
            json!({"user_ids":history_people_ids(o.buyer,o.seller,&history)}),
        )?;
        // Whitelist names; never expose full user profile objects in a private order.
        let people: Vec<_> = users
            .as_array()
            .into_iter()
            .flatten()
            .map(person_view)
            .collect();
        Ok(json!({"order":view(&o),"history":history,"people":people,"server_time":self.now("")?}))
    }
    fn list(&self, input: &Value, admin: bool) -> Result<Value> {
        let actor = uid(&input["user_id"]);
        if actor == 0 {
            return Err("请先登录".into());
        }
        let page = param(input, "page")
            .parse::<i64>()
            .unwrap_or(1)
            .clamp(1, 100000);
        let state = param(input, "state");
        let mut conditions = vec!["1=1".to_string()];
        let mut params = vec![];
        if !admin {
            conditions.push("(buyer=? OR seller=?)".into());
            params.push(json!(actor));
            params.push(json!(actor));
        }
        if !state.is_empty() {
            conditions.push("state=?".into());
            params.push(json!(state));
        }
        let states = scope_states(param(input, "scope"))?;
        if !states.is_empty() {
            conditions.push(format!("state IN ({})", vec!["?"; states.len()].join(",")));
            params.extend(states.iter().map(|state| json!(state)));
        }
        let filter = conditions.join(" AND ");
        let count = self.query(
            format!(
                "SELECT COUNT(*) AS total FROM {} WHERE {}",
                self.table("orders"),
                filter
            ),
            json!(params),
            "",
        )?;
        params.push(json!((page - 1) * 20));
        let rows = self.query(
            format!(
                "SELECT o.id,o.doc,n.order_no FROM {} o LEFT JOIN {} n ON n.order_id=o.id WHERE {} ORDER BY o.id DESC LIMIT 20 OFFSET ?",
                self.table("orders"),self.table("order_numbers"),
                filter
            ),
            json!(params),
            "",
        )?;
        let currencies = self.currencies()?;
        let mut items = vec![];
        for r in rows.as_array().ok_or("订单列表响应无效")? {
            let mut o: Order = serde_json::from_str(r["doc"].as_str().ok_or("订单数据无效")?)
                .map_err(|e| e.to_string())?;
            o.id = uid(&r["id"]);
            o.order_no = r["order_no"].as_str().unwrap_or("").into();
            self.assign_number(&mut o, "")?;
            let mut item = view(&o);
            item["currency_name"] = currencies
                .as_array()
                .into_iter()
                .flatten()
                .find(|c| c["key"] == o.currency)
                .map(|c| c["name"].clone())
                .unwrap_or_else(|| json!(o.currency));
            items.push(item);
        }
        Ok(
            json!({"items":items,"total":num(&count[0]["total"]),"page":page,"server_time":self.now("")?}),
        )
    }
    fn sweep(&self, input: &Value) -> Result<Value> {
        if input["scheduler"]["authenticated"] != true {
            return Err("到期处理仅接受宿主调度器调用".into());
        }
        let rows=self.query(format!("SELECT id FROM {} WHERE state IN ('funded','delivered') AND deadline>0 AND deadline<=UNIX_TIMESTAMP() ORDER BY deadline,id LIMIT 100",self.table("orders")),json!([]),"")?;
        let mut done = 0;
        let mut failures = vec![];
        for row in rows.as_array().ok_or("到期队列响应无效")? {
            let id = uid(&row["id"]);
            match self.change(
                id,
                "expire",
                0,
                false,
                "担保周期到期；未交付退款／已交付无争议放款／按约定转人工",
            ) {
                Ok(_) => done += 1,
                Err(e) => failures.push(json!({"id":id,"error":e})),
            }
        }
        // Surface failures to the scheduler so the operator can inspect and retry.
        if !failures.is_empty() {
            return Err(format!("已处理 {done} 笔，到期处理失败：{failures:?}"));
        }
        Ok(json!({"processed":done}))
    }
    fn dispatch(&self, event: &str, input: &Value) -> Result<Value> {
        match event {
            "install" | "update" | "enable" => self.install(),
            "disable" | "uninstall" => {
                let n=self.query(format!("SELECT COUNT(*) AS total FROM {} WHERE state IN ('funded','delivered','refund_requested','disputed')",self.table("orders")),json!([]),"")?;
                if num(&n[0]["total"]) > 0 {
                    return Err(
                        "尚有托管资金，请结清订单后再停用或卸载；可在设置里暂停新交易".into(),
                    );
                }
                self.host.call("task.delete", json!({"name":"sweep"}))?;
                Ok(Value::Null)
            }
            "init" => {
                let c = self.config("", false)?;
                let currency = self.currency(&c)?;
                let actor = uid(&input["user_id"]);
                let balance = if actor > 0 {
                    self.host
                        .call(
                            "currency.balance",
                            json!({"user_id":actor,"currency":c.currency}),
                        )
                        .unwrap_or(Value::Null)
                } else {
                    Value::Null
                };
                Ok(json!({"config":c,"currency":currency,"user_id":actor,"balance":balance}))
            }
            "quote" => {
                let c = self.config("", false)?;
                let (_, q) = self.quoted(input, &c)?;
                Ok(json!({"quote":quote_view(&q,c.decimals),"revision":c.revision}))
            }
            "create" => self.create(input),
            "counterparty" => {
                let person = self.resolve_community(
                    param(input, "community_id"),
                    uid(&input["user_id"]),
                    "",
                )?;
                Ok(json!({"person":person}))
            }
            "list" => self.list(input, false),
            "detail" => self.detail(input, false),
            "accept" | "cancel" | "fund" | "deliver" | "complete" | "refund_request"
            | "dispute" | "refund" => {
                let actor = uid(&input["user_id"]);
                if actor == 0 {
                    return Err("请先登录".into());
                }
                let note = text(input, "note", 0, 5000)?;
                let action = if event == "refund_request" {
                    match param(input, "platform") {
                        "" | "0" => "refund_request",
                        "1" => "refund_dispute",
                        _ => return Err("平台介入选项无效".into()),
                    }
                } else {
                    event
                };
                self.change(uid(&json!(param(input, "id"))), action, actor, false, &note)
            }
            "admin.page" | "admin.init" => {
                self.admin(input)?;
                let c = self.config("", false)?;
                Ok(
                    json!({"currency":self.currency(&c)?,"currencies":self.currencies()?,"module_version":env!("CARGO_PKG_VERSION"),"config":c,"revenue":self.query(format!("SELECT JSON_UNQUOTE(JSON_EXTRACT(o.doc,'$.currency')) AS currency,COALESCE(JSON_EXTRACT(o.doc,'$.decimals'),2) AS decimals,SUM(r.fee_cents) AS earned_cents,COUNT(*) AS completed FROM {} r JOIN {} o ON o.id=r.order_id GROUP BY currency,decimals",self.table("revenue"),self.table("orders")),json!([]),"")?,"held":self.query(format!("SELECT JSON_UNQUOTE(JSON_EXTRACT(doc,'$.currency')) AS currency,COALESCE(JSON_EXTRACT(doc,'$.decimals'),2) AS decimals,COUNT(*) AS orders_count,SUM(CAST(JSON_EXTRACT(doc,'$.quote.buyer_total') AS SIGNED)) AS held_cents FROM {} WHERE state IN ('funded','delivered','refund_requested','disputed') GROUP BY currency,decimals",self.table("orders")),json!([]),"")?}),
                )
            }
            "admin.list" => {
                self.admin(input)?;
                self.list(input, true)
            }
            "admin.detail" => {
                self.admin(input)?;
                self.detail(input, true)
            }
            "admin.save" => self.save_config(input),
            "admin_release" | "admin_refund" => {
                self.admin(input)?;
                let note = text(input, "note", 1, 5000)?;
                self.change(
                    uid(&json!(param(input, "id"))),
                    event,
                    uid(&input["user_id"]),
                    true,
                    &note,
                )
            }
            "sweep" => self.sweep(input),
            _ => Err(format!("模块事件不存在：{event}")),
        }
    }
}
fn quote_view(q: &Quote, d: u32) -> Value {
    json!({"principal":format_amount(q.principal,d),"fee":format_amount(q.fee,d),"buyer_fee":format_amount(q.buyer_fee,d),"seller_fee":format_amount(q.seller_fee,d),"buyer_total":format_amount(q.buyer_total,d),"seller_net":format_amount(q.seller_net,d),"site_fee":format_amount(q.site_fee,d),"nominal_fee":format_amount(q.fee+q.site_fee,d)})
}
// The host database allocates order.id once for all application nodes. Do not
// duplicate a Snowflake timestamp or pad the sequence: the registry also enforces uniqueness.
fn history_people_ids(buyer: u64, seller: u64, history: &Value) -> Vec<u64> {
    let mut ids = Vec::new();
    for actor in [buyer, seller].into_iter().chain(
        history
            .as_array()
            .into_iter()
            .flatten()
            .map(|event| uid(&event["actor"])),
    ) {
        if actor > 0 && !ids.contains(&actor) {
            ids.push(actor);
        }
    }
    ids
}
#[cfg(test)]
mod history_avatar_tests {
    use super::*;
    #[test]
    fn history_people_are_only_distinct_positive_parties_and_event_actors() {
        let history = json!([{"actor":2},{"actor":0},{"actor":"9"},{"actor":9},{"actor":-1},{"actor":"invalid"},{"actor":1}]);
        assert_eq!(history_people_ids(1, 2, &history), vec![1, 2, 9]);
        assert_eq!(history_people_ids(1, 2, &json!([])), vec![1, 2]);
    }
}
fn compose_order_number(timestamp: i64, sequence: u64, random: i64) -> Result<String> {
    if timestamp <= 0 || sequence == 0 || !(10..=99).contains(&random) {
        return Err("订单编号组成参数无效".into());
    }
    let code = format!("{timestamp}{sequence}{random}");
    if code.len() > 48 {
        return Err("订单编号过长".into());
    }
    Ok(code)
}
fn upgraded_fee_config(doc: &str) -> Result<Option<Config>> {
    let raw: Value = serde_json::from_str(doc).map_err(|_| "模块设置数据无效")?;
    if raw.get("split_remainder").is_some() {
        return Ok(None);
    }
    let mut c: Config = serde_json::from_value(raw).map_err(|_| "模块设置数据无效")?;
    c.revision = c.revision.checked_add(1).ok_or("配置修订号无效")?;
    c.validate()?;
    Ok(Some(c))
}
fn scope_states(scope: &str) -> Result<&'static [&'static str]> {
    match scope {
        "" | "all" => Ok(&[]),
        "ongoing" => Ok(&["pending", "awaiting_payment", "funded", "delivered"]),
        "completed" => Ok(&["completed", "refunded", "cancelled"]),
        "disputed" => Ok(&["refund_requested", "disputed"]),
        _ => Err("订单筛选条件无效".into()),
    }
}
fn view(o: &Order) -> Value {
    let mut v = serde_json::to_value(o).unwrap_or(Value::Null);
    v["quote"] = quote_view(&o.quote, o.decimals);
    v["order_no"] = json!(o.order_no);
    v
}
fn person_view(user: &Value) -> Value {
    let public = user["public_id"]
        .as_str()
        .filter(|v| !v.trim().is_empty())
        .or_else(|| user["ls_id"].as_str().filter(|v| !v.trim().is_empty()))
        .map(str::to_owned)
        .unwrap_or_else(|| match &user["liang"] {
            Value::String(s) => s.clone(),
            Value::Number(n) => n.to_string(),
            _ => String::new(),
        });
    json!({"user_id":user["user_id"],"community_id":public,"nickname":user["nickname"],"avatar_url":user["avatar_url"]})
}

#[cfg(target_arch = "wasm32")]
struct WasmHost;
#[cfg(target_arch = "wasm32")]
impl Host for WasmHost {
    fn call(&self, operation: &str, input: Value) -> Result<Value> {
        let raw = lightsns::module::host::call(operation, &input.to_string())?;
        let v: Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
        if v["ok"] == true {
            Ok(v["data"].clone())
        } else {
            Err(format!(
                "{}: {}",
                v["code"].as_str().unwrap_or("INTERNAL"),
                v["message"].as_str().unwrap_or("宿主操作失败")
            ))
        }
    }
}
#[cfg(target_arch = "wasm32")]
struct Module;
#[cfg(target_arch = "wasm32")]
impl exports::lightsns::module::guest::Guest for Module {
    fn handle(event: String, input: String) -> Result<String> {
        let v: Value = serde_json::from_str(&input).map_err(|e| e.to_string())?;
        Runtime::new(WasmHost)?
            .dispatch(&event, &v)
            .map(|r| r.to_string())
    }
}
#[cfg(target_arch = "wasm32")]
export!(Module);

#[cfg(test)]
mod adapter_tests {
    use super::*;
    use std::{
        collections::BTreeMap,
        sync::{Arc, Mutex},
    };
    #[derive(Clone)]
    struct Store {
        order: Order,
        balances: BTreeMap<u64, i64>,
        revenue: i64,
        events: usize,
    }
    struct Mock {
        committed: Mutex<Store>,
        pending: Mutex<Option<Store>>,
        fail: Mutex<String>,
    }
    impl Mock {
        fn new() -> Arc<Self> {
            let o:Order=serde_json::from_value(json!({"id":1,"order_no":"202611210000000001","creator":1,"buyer":1,"seller":2,"request_key":"mock-request-1234","title":"测试商品","description":"约定","fee_mode":"split","days":3,"rate_bps":100,"quote":quote(10000,100,"split").unwrap(),"config_revision":1,"currency":"money","start":"delivery","expiry":"auto","state":"awaiting_payment","created_at":1,"paid_at":0,"delivered_at":0,"deadline":0,"closed_at":0,"delivery":""})).unwrap();
            Arc::new(Self {
                committed: Mutex::new(Store {
                    order: o,
                    balances: BTreeMap::from([(1, 20000), (2, 0)]),
                    revenue: 0,
                    events: 0,
                }),
                pending: Mutex::new(None),
                fail: Mutex::new(String::new()),
            })
        }
    }
    impl Host for Arc<Mock> {
        fn call(&self, op: &str, v: Value) -> Result<Value> {
            if op == "db.prefix" {
                return Ok(json!("test_"));
            }
            if op == "db.begin" {
                let mut p = self.pending.lock().unwrap();
                if p.is_some() {
                    return Err("transaction busy".into());
                }
                *p = Some(self.committed.lock().unwrap().clone());
                return Ok(json!({"tx":"tx1"}));
            }
            if op == "db.rollback" {
                *self.pending.lock().unwrap() = None;
                return Ok(Value::Null);
            }
            if op == "db.commit" {
                if *self.fail.lock().unwrap() == "commit" {
                    return Err("commit rejected".into());
                }
                let mut p = self.pending.lock().unwrap();
                *self.committed.lock().unwrap() = p.take().ok_or("no transaction")?;
                return Ok(Value::Null);
            }
            if op == "auth.check" {
                return Ok(json!({"super_admin":false}));
            }
            if op == "currency.list" {
                return Ok(
                    json!([{"key":"money","name":"余额","enabled":true,"decimals":if *self.fail.lock().unwrap()=="precision"{3}else{2}},{"key":"credit","name":"硬币","enabled":true,"decimals":0},{"key":"exp","name":"经验","enabled":true,"decimals":0,"rmb_ratio":100},{"key":"online","name":"在线时间","enabled":true,"decimals":0,"rmb_ratio":100},{"key":"custom_coin","name":"自定义货币","enabled":true,"decimals":4,"rmb_ratio":1}]),
                );
            }
            if op == "db.query" {
                let sql = v["sql"].as_str().unwrap();
                if sql.contains("UNIX_TIMESTAMP() AS now") {
                    return Ok(json!([{"now":100}]));
                }
                if sql.starts_with("SELECT o.id,o.doc") {
                    let p = self.pending.lock().unwrap();
                    let s = p
                        .as_ref()
                        .cloned()
                        .unwrap_or_else(|| self.committed.lock().unwrap().clone());
                    return Ok(
                        json!([{"id":1,"doc":serde_json::to_string(&s.order).unwrap(),"order_no":s.order.order_no}]),
                    );
                }
                return Err(format!("unexpected query {sql}"));
            }
            let mut pending = self.pending.lock().unwrap();
            let s = pending.as_mut().ok_or("mutation outside transaction")?;
            if op == "currency.add" {
                assert_eq!(v["tx"], "tx1");
                if *self.fail.lock().unwrap() == "currency" {
                    return Err("currency failure".into());
                }
                let a = v["amount"].as_str().unwrap();
                let precision = if v["currency"] == "credit" { 0 } else { 2 };
                let amount = if let Some(n) = a.strip_prefix('-') {
                    -amount(n, precision)?
                } else {
                    amount(a, precision)?
                };
                let b = s.balances.entry(uid(&v["user_id"])).or_default();
                if *b + amount < 0 {
                    return Err("INSUFFICIENT_BALANCE".into());
                }
                *b += amount;
                return Ok(json!({"balance":money(*b)}));
            }
            if op == "db.execute" {
                assert_eq!(v["tx"], "tx1");
                let sql = v["sql"].as_str().unwrap();
                if sql.starts_with("UPDATE") {
                    s.order = serde_json::from_str(v["params"][2].as_str().unwrap()).unwrap();
                } else if sql.contains("escrow_revenue") {
                    if *self.fail.lock().unwrap() == "revenue" {
                        return Err("revenue failure".into());
                    }
                    s.revenue += num(&v["params"][1]);
                } else if sql.contains("escrow_events") {
                    if *self.fail.lock().unwrap() == "event" {
                        return Err("event failure".into());
                    }
                    s.events += 1;
                } else {
                    return Err(format!("unexpected execute {sql}"));
                }
                return Ok(json!({"affected":1,"last_insert_id":1}));
            }
            Err(format!("unexpected host call {op}"))
        }
    }
    #[test]
    fn fund_failure_rolls_back_debit_and_order() {
        for stage in ["currency", "event", "commit"] {
            let h = Mock::new();
            *h.fail.lock().unwrap() = stage.into();
            let r = Runtime::new(h.clone()).unwrap();
            assert!(r.change(1, "fund", 1, false, "").is_err());
            let s = h.committed.lock().unwrap();
            assert_eq!(s.order.state, "awaiting_payment");
            assert_eq!(s.balances[&1], 20000);
            assert_eq!(s.events, 0);
            assert!(h.pending.lock().unwrap().is_none());
        }
    }
    #[test]
    fn insufficient_funds_leave_no_order_change() {
        let h = Mock::new();
        h.committed.lock().unwrap().balances.insert(1, 0);
        let r = Runtime::new(h.clone()).unwrap();
        assert!(r.change(1, "fund", 1, false, "").is_err());
        assert_eq!(h.committed.lock().unwrap().order.state, "awaiting_payment");
    }
    #[test]
    fn integer_wallet_posts_integer_units_and_preserves_total() {
        let h = Mock::new();
        {
            let mut s = h.committed.lock().unwrap();
            s.order.currency = "credit".into();
            s.order.decimals = 0;
        }
        let r = Runtime::new(h.clone()).unwrap();
        r.change(1, "fund", 1, false, "").unwrap();
        r.change(1, "deliver", 2, false, "交付").unwrap();
        r.change(1, "complete", 1, false, "").unwrap();
        let s = h.committed.lock().unwrap();
        assert_eq!(s.balances[&1] + s.balances[&2] + s.revenue, 20000);
        assert_eq!(s.balances[&2], 9950);
    }
    #[test]
    fn changed_wallet_precision_blocks_postings_without_balance_changes() {
        let h = Mock::new();
        *h.fail.lock().unwrap() = "precision".into();
        let r = Runtime::new(h.clone()).unwrap();
        assert!(r.change(1, "fund", 1, false, "").is_err());
        let s = h.committed.lock().unwrap();
        assert_eq!(s.balances[&1], 20000);
        assert_eq!(s.order.state, "awaiting_payment");
    }
    #[test]
    fn settlement_is_atomic_and_exactly_once() {
        let h = Mock::new();
        let r = Runtime::new(h.clone()).unwrap();
        r.change(1, "fund", 1, false, "").unwrap();
        r.change(1, "deliver", 2, false, "交付凭据").unwrap();
        for stage in ["currency", "revenue", "event", "commit"] {
            *h.fail.lock().unwrap() = stage.into();
            assert!(r.change(1, "complete", 1, false, "").is_err());
            let s = h.committed.lock().unwrap();
            assert_eq!(s.order.state, "delivered");
            assert_eq!(s.balances[&2], 0);
            assert_eq!(s.revenue, 0);
        }
        *h.fail.lock().unwrap() = String::new();
        r.change(1, "complete", 1, false, "").unwrap();
        assert!(r.change(1, "complete", 1, false, "").is_err());
        let s = h.committed.lock().unwrap();
        assert_eq!(s.balances[&1] + s.balances[&2] + s.revenue, 20000);
        assert_eq!(s.balances[&2], 9950);
        assert_eq!(s.revenue, 100);
    }
    #[test]
    fn parallel_settlement_pays_once() {
        let h = Mock::new();
        let r = Runtime::new(h.clone()).unwrap();
        r.change(1, "fund", 1, false, "").unwrap();
        r.change(1, "deliver", 2, false, "交付").unwrap();
        let handles: Vec<_> = (0..16)
            .map(|_| {
                let h = h.clone();
                std::thread::spawn(move || {
                    Runtime::new(h)
                        .unwrap()
                        .change(1, "complete", 1, false, "")
                        .is_ok()
                })
            })
            .collect();
        assert_eq!(
            handles
                .into_iter()
                .filter_map(|h| h.join().ok())
                .filter(|x| *x)
                .count(),
            1
        );
        let s = h.committed.lock().unwrap();
        assert_eq!(s.balances[&2], 9950);
        assert_eq!(s.revenue, 100);
    }
    #[test]
    fn forged_scheduler_and_admin_are_rejected() {
        let r = Runtime::new(Mock::new()).unwrap();
        for input in [
            json!({"user_id":1,"params":{"scheduler":{"authenticated":true},"is_admin":true}}),
            json!({"user_id":1,"is_admin":true,"params":{"from_admin":true}}),
        ] {
            assert!(r.dispatch("sweep", &input).is_err());
            assert!(r.dispatch("admin_refund", &input).is_err());
            assert!(r.dispatch("admin.save", &input).is_err());
        }
        assert!(r
            .admin(&json!({"user_id":1,"is_admin":true,"from_admin":true}))
            .is_err());
    }

    #[test]
    fn wallet_choices_exclude_rank_counters_even_when_host_assigns_a_ratio() {
        let r = Runtime::new(Mock::new()).unwrap();
        let rows = r.currencies().unwrap();
        let keys: Vec<_> = rows
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v["key"].as_str().unwrap())
            .collect();
        assert_eq!(keys, vec!["money", "credit", "custom_coin"]);
    }

    #[test]
    fn site_rounding_reduces_fee_income_without_creating_money() {
        for (currency, decimals, principal, rate) in
            [("money", 2, 10000, 101), ("credit", 0, 100, 100)]
        {
            let h = Mock::new();
            {
                let mut store = h.committed.lock().unwrap();
                store.order.currency = currency.into();
                store.order.decimals = decimals;
                store.order.split_remainder = "site".into();
                store.order.quote = quote_with_remainder(principal, rate, "split", "site").unwrap();
            }
            let r = Runtime::new(h.clone()).unwrap();
            r.change(1, "fund", 1, false, "").unwrap();
            r.change(1, "deliver", 2, false, "已交付").unwrap();
            r.change(1, "complete", 1, false, "").unwrap();
            let store = h.committed.lock().unwrap();
            assert_eq!(store.order.quote.site_fee, 1);
            assert_eq!(
                store.balances[&1] + store.balances[&2] + store.revenue,
                20000
            );
            assert_eq!(store.revenue, store.order.quote.fee);
        }
    }
    #[test]
    fn refund_switch_selects_one_atomic_state_and_refunds_only_actual_debit() {
        for platform in ["0", "1"] {
            let h = Mock::new();
            {
                let mut store = h.committed.lock().unwrap();
                store.order.split_remainder = "site".into();
                store.order.quote = quote_with_remainder(10000, 101, "split", "site").unwrap();
            }
            let r = Runtime::new(h.clone()).unwrap();
            r.change(1, "fund", 1, false, "").unwrap();
            assert!(r
                .dispatch(
                    "refund_request",
                    &json!({"user_id":2,"params":{"id":"1","note":"退款","platform":platform}})
                )
                .is_err());
            r.dispatch(
                "refund_request",
                &json!({"user_id":1,"params":{"id":"1","note":"退款理由","platform":platform}}),
            )
            .unwrap();
            assert_eq!(
                h.committed.lock().unwrap().order.state,
                if platform == "1" {
                    "disputed"
                } else {
                    "refund_requested"
                }
            );
            if platform == "1" {
                r.change(1, "admin_refund", 99, true, "裁决退款").unwrap();
            } else {
                r.change(1, "refund", 2, false, "").unwrap();
            }
            let store = h.committed.lock().unwrap();
            assert_eq!(store.balances[&1], 20000);
            assert_eq!(store.balances[&2], 0);
            assert_eq!(store.revenue, 0);
        }
    }
    #[test]
    fn seller_direct_refund_is_rejected_without_wallet_changes() {
        let h = Mock::new();
        let r = Runtime::new(h.clone()).unwrap();
        r.change(1, "fund", 1, false, "").unwrap();
        assert!(r.change(1, "refund", 2, false, "").is_err());
        {
            let s = h.committed.lock().unwrap();
            assert_eq!(s.order.state, "funded");
            assert_eq!(s.balances[&1], 9950);
            assert_eq!(s.balances[&2], 0);
            assert_eq!(s.events, 1);
        }
        r.change(1, "refund_request", 1, false, "申请退款").unwrap();
        r.change(1, "refund", 2, false, "").unwrap();
        let s = h.committed.lock().unwrap();
        assert_eq!(s.order.state, "refunded");
        assert_eq!(s.balances[&1], 20000);
        assert_eq!(s.balances[&2], 0);
    }
}

#[cfg(test)]
mod reference_tests {
    use super::*;
    use std::{
        collections::{BTreeMap, VecDeque},
        sync::{Arc, Mutex},
    };
    fn sample(id: u64) -> Order {
        serde_json::from_value(json!({"id":id,"creator":1,"buyer":1,"seller":2,"request_key":"reference-fixture","title":"商品","description":"约定","fee_mode":"split","days":3,"rate_bps":100,"quote":quote(10000,100,"split").unwrap(),"config_revision":1,"currency":"money","start":"delivery","expiry":"auto","state":"delivered","created_at":1795242625i64,"paid_at":1,"delivered_at":2,"deadline":1795501825i64,"closed_at":0,"delivery":"已交付"})).unwrap()
    }
    struct NumberHost {
        numbers: Mutex<BTreeMap<String, u64>>,
        suffixes: Mutex<VecDeque<i64>>,
        order: Order,
    }
    impl NumberHost {
        fn new(values: Vec<i64>) -> Arc<Self> {
            Arc::new(Self {
                numbers: Mutex::new(BTreeMap::new()),
                suffixes: Mutex::new(values.into()),
                order: sample(1),
            })
        }
    }
    impl Host for Arc<NumberHost> {
        fn call(&self, op: &str, v: Value) -> Result<Value> {
            if op == "db.prefix" {
                return Ok(json!("test_"));
            }
            if op == "user.list" {
                return Ok(json!([]));
            }
            if op == "random.number" {
                assert_eq!(v["min"], 10);
                assert_eq!(v["max"], 99);
                return Ok(
                    json!({"value":self.suffixes.lock().unwrap().pop_front().unwrap_or(17)}),
                );
            }
            let sql = v["sql"].as_str().unwrap_or("");
            if op == "db.query" {
                if sql.contains("UNIX_TIMESTAMP() AS now") {
                    return Ok(json!([{"now":1795242625i64}]));
                }
                if sql.starts_with("SELECT order_no") {
                    let rows: Vec<_> = self
                        .numbers
                        .lock()
                        .unwrap()
                        .iter()
                        .filter(|(_, id)| **id == uid(&v["params"][0]))
                        .map(|(code, _)| json!({"order_no":code}))
                        .collect();
                    return Ok(json!(rows));
                }
                if sql.starts_with("SELECT order_id") {
                    return Ok(
                        match self
                            .numbers
                            .lock()
                            .unwrap()
                            .get(v["params"][0].as_str().unwrap())
                        {
                            Some(id) => json!([{"order_id":id}]),
                            None => json!([]),
                        },
                    );
                }
                if sql.starts_with("SELECT o.id,o.doc") {
                    if uid(&v["params"][0]) != self.order.id {
                        return Ok(json!([]));
                    }
                    let numbers = self.numbers.lock().unwrap();
                    let code = numbers
                        .iter()
                        .find(|(_, id)| **id == self.order.id)
                        .map(|(code, _)| code.clone());
                    return Ok(
                        json!([{"id":self.order.id,"doc":serde_json::to_string(&self.order).unwrap(),"order_no":code}]),
                    );
                }
                if sql.starts_with("SELECT actor,action") {
                    return Ok(json!([]));
                }
            }
            if op == "db.execute" && sql.starts_with("INSERT IGNORE") {
                let code = v["params"][0].as_str().unwrap().to_owned();
                let id = uid(&v["params"][1]);
                let mut numbers = self.numbers.lock().unwrap();
                if numbers.contains_key(&code) || numbers.values().any(|existing| *existing == id) {
                    return Ok(json!({"affected":0}));
                }
                numbers.insert(code, id);
                return Ok(json!({"affected":1}));
            }
            Err(format!("unexpected reference host call {op} {sql}"))
        }
    }
    #[test]
    fn compact_numbers_use_timestamp_unpadded_global_sequence_and_random_suffix() {
        assert_eq!(
            compose_order_number(1795242625, 1, 73).unwrap(),
            "1795242625173"
        );
        assert_eq!(
            compose_order_number(1795242625, 123, 47).unwrap(),
            "179524262512347"
        );
        for (time, id, suffix) in [
            (0, 1, 17),
            (1795242625, 0, 17),
            (1795242625, 1, 0),
            (1795242625, 1, 100),
        ] {
            assert!(compose_order_number(time, id, suffix).is_err());
        }
    }
    #[test]
    fn same_second_orders_with_identical_random_suffixes_have_distinct_sequences() {
        let h = NumberHost::new(vec![17, 17]);
        let r = Runtime::new(h.clone()).unwrap();
        let mut first = sample(1);
        let mut second = sample(2);
        r.assign_number(&mut first, "").unwrap();
        r.assign_number(&mut second, "").unwrap();
        assert_eq!(first.order_no, "1795242625117");
        assert_eq!(second.order_no, "1795242625217");
        assert_eq!(h.numbers.lock().unwrap().len(), 2);
        assert_eq!(view(&second)["order_no"], json!("1795242625217"));
    }
    #[test]
    fn retries_are_bounded_and_never_return_a_duplicate() {
        let h = NumberHost::new(vec![]);
        let r = Runtime::new(h.clone()).unwrap();
        r.assign_number(&mut sample(1), "").unwrap();
        let mut other = sample(2);
        h.numbers.lock().unwrap().insert(
            compose_order_number(other.created_at, other.id, 17).unwrap(),
            99,
        );
        assert!(r.assign_number(&mut other, "").is_err());
        assert!(other.order_no.is_empty());
        assert_eq!(h.numbers.lock().unwrap().len(), 2);
    }
    #[test]
    fn concurrent_legacy_reads_keep_one_stable_reference() {
        let h = NumberHost::new((10..26).collect());
        let tasks: Vec<_> = (0..16)
            .map(|_| {
                let h = h.clone();
                std::thread::spawn(move || {
                    let mut order = sample(1);
                    Runtime::new(h)
                        .unwrap()
                        .assign_number(&mut order, "")
                        .unwrap();
                    order.order_no
                })
            })
            .collect();
        let codes: Vec<_> = tasks.into_iter().map(|t| t.join().unwrap()).collect();
        assert!(codes.iter().all(|code| code == &codes[0]));
        assert_eq!(h.numbers.lock().unwrap().len(), 1);
        let mut later = sample(1);
        Runtime::new(h)
            .unwrap()
            .assign_number(&mut later, "")
            .unwrap();
        assert_eq!(later.order_no, codes[0]);
    }
    #[test]
    fn support_lookup_preserves_all_digits_and_keeps_party_authorization() {
        let h = NumberHost::new(vec![19]);
        let r = Runtime::new(h).unwrap();
        let mut order = sample(1);
        r.assign_number(&mut order, "").unwrap();
        assert_eq!(order.order_no, "1795242625119");
        let data = r
            .detail(
                &json!({"user_id":1,"params":{"order_no":order.order_no}}),
                false,
            )
            .unwrap();
        assert_eq!(data["order"]["order_no"], order.order_no);
        assert_eq!(data["server_time"], 1795242625i64);
        assert!(r
            .detail(
                &json!({"user_id":999,"params":{"order_no":order.order_no}}),
                false
            )
            .is_err());
        for bad in [
            "DB20261121-00000001",
            "202611211430250020",
            "1",
            "20261121143025e019",
        ] {
            assert!(r
                .detail(&json!({"user_id":1,"params":{"order_no":bad}}), false)
                .is_err());
        }
        assert!(r
            .detail(&json!({"user_id":1,"params":{"id":"1"}}), false)
            .is_ok());
    }
    #[test]
    fn legacy_references_remain_searchable_without_regeneration() {
        let h = NumberHost::new(vec![73]);
        h.numbers
            .lock()
            .unwrap()
            .insert("202611211430250000".into(), 1);
        let r = Runtime::new(h.clone()).unwrap();
        let data = r
            .detail(
                &json!({"user_id":1,"params":{"order_no":"202611211430250000"}}),
                false,
            )
            .unwrap();
        assert_eq!(data["order"]["order_no"], "202611211430250000");
        assert_eq!(h.suffixes.lock().unwrap().len(), 1);
    }
    #[test]
    fn malformed_random_responses_fail_instead_of_silently_using_zero() {
        struct BadRandom(Value);
        impl Host for BadRandom {
            fn call(&self, op: &str, _: Value) -> Result<Value> {
                match op {
                    "db.prefix" => Ok(json!("test_")),
                    "random.number" => Ok(self.0.clone()),
                    _ => panic!("unexpected write after invalid random number"),
                }
            }
        }
        for random in [
            json!({}),
            json!({"value":0}),
            json!({"value":100}),
            json!({"value":17.5}),
            json!({"value":"17"}),
        ] {
            assert!(Runtime::new(BadRandom(random))
                .unwrap()
                .assign_number(&mut sample(1), "")
                .is_err());
        }
    }
    #[test]
    fn fee_policy_upgrade_increments_revision_once_and_preserves_saved_choices() {
        let mut old = json!(Config {
            revision: 8,
            enabled: true,
            ..Config::default()
        });
        old.as_object_mut().unwrap().remove("split_remainder");
        let c = upgraded_fee_config(&old.to_string()).unwrap().unwrap();
        assert_eq!(c.revision, 9);
        assert_eq!(c.split_remainder, "site");
        assert!(c.enabled);
        assert!(upgraded_fee_config(&serde_json::to_string(&c).unwrap())
            .unwrap()
            .is_none());
        let selected = Config {
            split_remainder: "seller".into(),
            ..c
        };
        assert!(
            upgraded_fee_config(&serde_json::to_string(&selected).unwrap())
                .unwrap()
                .is_none()
        );
    }
    #[test]
    fn three_filter_groups_cover_every_state_exactly_once() {
        assert!(scope_states("all").unwrap().is_empty());
        let mut states = Vec::new();
        for scope in ["ongoing", "completed", "disputed"] {
            states.extend_from_slice(scope_states(scope).unwrap());
        }
        states.sort();
        let mut unique = states.clone();
        unique.dedup();
        assert_eq!(states, unique);
        assert_eq!(
            states,
            vec![
                "awaiting_payment",
                "cancelled",
                "completed",
                "delivered",
                "disputed",
                "funded",
                "pending",
                "refund_requested",
                "refunded"
            ]
        );
        assert!(scope_states("completed").unwrap().contains(&"cancelled"));
        assert!(scope_states("completed").unwrap().contains(&"refunded"));
        assert!(scope_states("disputed")
            .unwrap()
            .contains(&"refund_requested"));
        assert!(scope_states("unknown").is_err());
    }
}

#[cfg(test)]
mod community_tests {
    use super::*;
    struct CommunityHost;
    impl Host for CommunityHost {
        fn call(&self, op: &str, v: Value) -> Result<Value> {
            match op {
                "db.prefix" => Ok(json!("test_")),
                "db.query" => {
                    let sql = v["sql"].as_str().unwrap();
                    assert!(sql.contains("CAST(liang AS CHAR)=?"));
                    assert!(sql.contains("JSON_EXTRACT(meta,'$.ls_id')"));
                    assert!(sql.contains("LIMIT 2"));
                    assert_eq!(v["params"][0], v["params"][1]);
                    Ok(match v["params"][0].as_str().unwrap() {
                        "1008" => json!([{"user_id":8}]),
                        "riverside" => json!([{"user_id":7}]),
                        "1706" => json!([{"user_id":42}]),
                        "duplicate" => json!([{"user_id":9},{"user_id":10}]),
                        _ => json!([]),
                    })
                }
                "user.get" => Ok(match uid(&v["user_id"]) {
                    7 => {
                        json!({"user_id":7,"public_id":"riverside","ls_id":"riverside","liang":"1007","nickname":"河畔","avatar_url":"/seven.png","email":"must-not-be-returned"})
                    }
                    8 => {
                        json!({"user_id":8,"public_id":"1008","liang":"1008","nickname":"用户八","avatar_url":"/eight.png"})
                    }
                    42 => {
                        json!({"user_id":42,"public_id":"1706","liang":"1706","nickname":"实际社区号用户","avatar_url":"/42.png"})
                    }
                    id => json!({"user_id":id,"public_id":"duplicate","nickname":"重复号"}),
                }),
                _ => Err(format!("unexpected {op}")),
            }
        }
    }
    #[test]
    fn lookup_returns_the_public_community_identity_and_only_public_fields() {
        let r = Runtime::new(CommunityHost).unwrap();
        let p = r.resolve_community("  riverside  ", 1, "").unwrap();
        assert_eq!(p["user_id"], 7);
        assert_eq!(p["community_id"], "riverside");
        assert_eq!(p["nickname"], "河畔");
        assert_eq!(p["avatar_url"], "/seven.png");
        assert_eq!(p.as_object().unwrap().len(), 4);
        assert_eq!(r.resolve_community("1008", 1, "").unwrap()["user_id"], 8);
        assert_eq!(r.resolve_community("1706", 1, "").unwrap()["user_id"], 42);
    }
    #[test]
    fn lookup_rejects_missing_self_duplicate_and_hidden_legacy_numbers() {
        let r = Runtime::new(CommunityHost).unwrap();
        for community in ["", "unknown", "1007", "duplicate", "x\n", "' OR 1=1 --"] {
            assert!(
                r.resolve_community(community, 1, "").is_err(),
                "{community}"
            );
        }
        assert!(r.resolve_community("1008", 8, "").is_err());
        assert!(r.resolve_community("1008", 0, "").is_err());
    }
    #[test]
    fn create_derives_roles_from_login_and_resolves_the_community_again() {
        let r = Runtime::new(CommunityHost).unwrap();
        let mut i = json!({"user_id":1,"params":{"community_id":"1008","counterparty_user_id":"8","role":"seller","buyer":"999","seller":"999"}});
        assert_eq!(r.trade_parties(&i, "").unwrap(), (8, 1));
        i["params"]["role"] = json!("buyer");
        assert_eq!(r.trade_parties(&i, "").unwrap(), (1, 8));
        i["params"]["counterparty_user_id"] = json!("7");
        assert!(r.trade_parties(&i, "").is_err());
        i["params"]["counterparty_user_id"] = json!("8");
        i["params"]["community_id"] = json!("riverside");
        assert!(r.trade_parties(&i, "").is_err());
        assert!(r
            .trade_parties(
                &json!({"user_id":1,"params":{"buyer":"1","seller":"8"}}),
                ""
            )
            .is_err());
    }
}
