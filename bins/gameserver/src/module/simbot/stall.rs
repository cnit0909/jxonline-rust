//! Thin stall (bay sap) bridge for simbots (M2b).
//!
//! Enforces `OptionFilter` before listing or selling any item, places stalls
//! with `min_spacing` anti-overlap inside configured anchors, and appends every
//! completed sale to `data/simbot/ledger.jsonl`.

use std::collections::HashMap;

use jx_role::ItemData;
use jx_simbot::{
    pick_greeting, pick_stall_position, LedgerEntry, LedgerKind, OptionFilter, SimbotStore,
    StallAnchor,
};

/// One active item listed on a bot's stall.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StallListing {
    pub item: ItemData,
    pub price: i32,
}

/// Active stall state owned by one bot.
#[derive(Clone, Debug)]
pub struct BotStall {
    pub bot_name: String,
    pub world: i32,
    pub x: i32,
    pub y: i32,
    pub greeting: String,
    pub listings: Vec<StallListing>,
}

/// Narrow interface binding simbot stalls to `gameserver`'s core stall protocol
/// (implemented by `VirtualStallManager` until core player stalls are wired).
pub trait StallBridge {
    fn open_stall(
        &mut self,
        bot_name: &str,
        anchor: &StallAnchor,
        greetings: &[String],
        seed: u32,
    ) -> Option<(i32, i32, i32)>;
    fn list_item(
        &mut self,
        bot_name: &str,
        item: ItemData,
        price: i32,
        filter: &OptionFilter,
    ) -> Result<(), &'static str>;
    fn close_stall(&mut self, bot_name: &str);
    fn browse(&self, bot_name: &str) -> Option<&BotStall>;
    fn buy_item(
        &mut self,
        bot_name: &str,
        buyer_name: &str,
        item_uid: u32,
        ts: u64,
        filter: &OptionFilter,
        store: &dyn SimbotStore,
    ) -> Result<(ItemData, i32), &'static str>;
}

/// Default in-memory stall registry enforcing `OptionFilter` and ledger logging.
#[derive(Default)]
pub struct VirtualStallManager {
    pub stalls: HashMap<String, BotStall>,
}

impl VirtualStallManager {
    pub fn occupied_coords(&self) -> Vec<(i32, i32, i32)> {
        self.stalls.values().map(|s| (s.world, s.x, s.y)).collect()
    }
}

impl StallBridge for VirtualStallManager {
    fn open_stall(
        &mut self,
        bot_name: &str,
        anchor: &StallAnchor,
        greetings: &[String],
        seed: u32,
    ) -> Option<(i32, i32, i32)> {
        let occupied = self.occupied_coords();
        let (world, x, y) = pick_stall_position(anchor, &occupied, seed)?;
        let greeting = pick_greeting(greetings, seed);
        self.stalls.insert(
            bot_name.to_string(),
            BotStall {
                bot_name: bot_name.to_string(),
                world,
                x,
                y,
                greeting,
                listings: Vec::new(),
            },
        );
        Some((world, x, y))
    }

    fn list_item(
        &mut self,
        bot_name: &str,
        item: ItemData,
        price: i32,
        filter: &OptionFilter,
    ) -> Result<(), &'static str> {
        if price < 0 {
            return Err("invalid_price");
        }
        if crate::module::simbot::bot_card::is_bot_bound_data(&item) {
            return Err("bound_item");
        }
        if filter.is_item_blocked(&item) {
            return Err("blocked_option");
        }
        let stall = self.stalls.get_mut(bot_name).ok_or("stall_not_open")?;
        stall.listings.push(StallListing { item, price });
        Ok(())
    }

    fn close_stall(&mut self, bot_name: &str) {
        self.stalls.remove(bot_name);
    }

    fn browse(&self, bot_name: &str) -> Option<&BotStall> {
        self.stalls.get(bot_name)
    }

    fn buy_item(
        &mut self,
        bot_name: &str,
        buyer_name: &str,
        item_uid: u32,
        ts: u64,
        filter: &OptionFilter,
        store: &dyn SimbotStore,
    ) -> Result<(ItemData, i32), &'static str> {
        let stall = self.stalls.get_mut(bot_name).ok_or("stall_not_open")?;
        let idx = stall
            .listings
            .iter()
            .position(|l| l.item.uid == item_uid)
            .ok_or("item_not_found")?;
        if filter.is_item_blocked(&stall.listings[idx].item) {
            return Err("blocked_option");
        }
        let listing = &stall.listings[idx];
        let entry = LedgerEntry {
            ts,
            bot: bot_name.to_string(),
            player: buyer_name.to_string(),
            kind: LedgerKind::StallSale,
            silver_delta: listing.price as i64,
            items: vec![listing.item.name.clone()],
        };
        store.append_ledger(&entry).map_err(|_| "ledger_write_failed")?;
        let listing = stall.listings.remove(idx);
        Ok((listing.item, listing.price))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    use jx_role::MagicLineData;
    use jx_simbot::{BlockedOptionRule, FileSimbotStore};

    fn sample_item(uid: u32, name: &str, attr_id: u16, val: i32) -> ItemData {
        ItemData {
            uid,
            name: name.into(),
            genre: 0,
            count: 1,
            detail: 0,
            particular: 1,
            series: 0,
            level: 5,
            req_level: 10,
            req_sex: None,
            req_str: 0,
            req_dex: 0,
            req_vit: 0,
            req_eng: 0,
            req_series: None,
            req_faction: None,
            quality: 0,
            price: 1000,
            icon: String::new(),
            obj_idx: 0,
            min_dmg: 0,
            max_dmg: 0,
            defense: 0,
            attack_rating_pct: 0,
            durability: -1,
            max_durability: 0,
            width: 1,
            height: 1,
            grid_x: u8::MAX,
            grid_y: u8::MAX,
            grid_tab: 0,
            gold_id: 0,
            ma_levels: [0; 6],
            gold_set_id: 0,
            gold_set_total: 0,
            magic_level_sum: 0,
            base_price: 1000,
            magic: vec![MagicLineData {
                attr_id,
                val,
                param3: 0,
            }],
        }
    }

    #[test]
    fn stall_blocks_god_option_and_logs_sales_to_ledger() {
        let mut dir = PathBuf::from(std::env::temp_dir());
        dir.push(format!(
            "jx-simbot-stall-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let store = FileSimbotStore::new(&dir);
        let filter = OptionFilter::new(vec![BlockedOptionRule {
            magic_id: 114,
            name: "all_resists".into(),
            min_value: 20,
        }]);
        let anchor = StallAnchor {
            world: 53,
            x: 1620,
            y: 3220,
            radius: 180,
            min_spacing: 48,
        };
        let greetings = vec!["Ban do ngon gia mem!".to_string()];

        let mut mgr = VirtualStallManager::default();
        let p1 = mgr.open_stall("Bot1", &anchor, &greetings, 1).unwrap();
        let p2 = mgr.open_stall("Bot2", &anchor, &greetings, 2).unwrap();
        assert_eq!(p1.0, 53);
        assert_eq!(p2.0, 53);
        let dist = ((p1.1 - p2.1) as f64).hypot((p1.2 - p2.2) as f64);
        assert!(dist + 1e-6 >= anchor.min_spacing as f64);

        let good_item = sample_item(1, "Nhan Khang 25", 114, 25);
        assert_eq!(
            mgr.list_item("Bot1", good_item, 100_000, &filter),
            Err("blocked_option")
        );

        let ok_item = sample_item(2, "Nhan Thuong", 114, 10);
        mgr.list_item("Bot1", ok_item, 50_000, &filter).unwrap();

        let (bought, price) = mgr
            .buy_item("Bot1", "PlayerA", 2, 1234, &filter, &store)
            .unwrap();
        assert_eq!(bought.uid, 2);
        assert_eq!(price, 50_000);

        let ledger = store.read_ledger().unwrap();
        assert_eq!(ledger.len(), 1);
        assert_eq!(ledger[0].kind, LedgerKind::StallSale);
        assert_eq!(ledger[0].silver_delta, 50_000);
        assert_eq!(ledger[0].player, "PlayerA");

        let _ = fs::remove_dir_all(&dir);
    }
}

/// Match the live bag against the configured catalog. An empty catalog sells eligible bag items.
pub(crate) fn price_for(item: &crate::item::ItemInstance, cfg: &jx_simbot::StallsConfig) -> Option<i32> {
    let price = if cfg.items.is_empty() {
        item.price
    } else {
        let entry = cfg.items.iter().find(|e| e.genre == item.genre && e.detail == item.detail && e.particular == item.particular)?;
        jx_simbot::price_with_variance(entry.base_price, entry.price_variance, f64::from(item.uid % 1000) / 999.0)
    };
    (price > 0 && !super::bot_card::is_bot_bound_instance(item)).then_some(price)
}

pub(crate) fn vendor<'a>(host: &'a super::SimbotHost, id: u32) -> Option<&'a jx_simbot::BotProfile> {
    host.snapshot.bots.iter().find(|b| {
        crate::team::fnv1a(&super::birth::account_of(b)) == id
            && b.state == jx_simbot::ActivityKind::Stall
            && host.spawned_accounts.contains(&super::birth::account_of(b))
    })
}

pub(crate) fn nearby(buyer: &crate::listen::Role, seller: &crate::listen::Role) -> bool {
    !buyer.is_simbot && !buyer.stats.is_dead() && seller.is_simbot
        && buyer.world == seller.world
        && crate::combat::scene_dist(buyer.x, buyer.y, seller.x, seller.y) <= 400.0
}

pub(crate) struct StallDialog {
    vendor_id: u32,
    listings: Vec<(u32, i32)>,
}

/// Open a normal selection dialog using the vendor's live inventory.
pub fn open_dialog(world: &crate::listen::World, buyer: &str, id: u32) -> String {
    if world.modules.is_busy(buyer) {
        return "fail trading\n".into();
    }
    let hosts = super::lock_host(world);
    let Some(host) = hosts.as_ref().filter(|h| h.config.enabled && h.config.stalls.enabled) else { return "fail no_stall\n".into() };
    let Some(bot) = vendor(host, id) else { return "fail no_stall\n".into() };
    let key = super::birth::account_of(bot);
    let mut accounts = world.accounts.lock().expect("accounts");
    let Some(seller) = accounts.get(&key).and_then(|a| a.role.as_ref()) else { return "fail no_stall\n".into() };
    let Some(me) = accounts.get(buyer).and_then(|a| a.role.as_ref()) else { return "fail enter first\n".into() };
    if !nearby(me, seller) { return "fail too_far\n".into() }
    let filter = OptionFilter::new(host.config.economy.blocked_options.clone());
    let options: Vec<_> = seller.stats.bag.iter().filter_map(|item| {
        let price = price_for(item, &host.config.stalls)?;
        if filter.is_item_blocked(&crate::listen::item_to_data(item)) { return None }
        Some((format!("{} x{} - {} lượng", item.name, item.count, price), (item.uid, price)))
    }).take(100).collect();
    let greeting = bot.home_stall.as_ref().map(|s| s.greeting.as_str()).filter(|s| !s.is_empty())
        .or_else(|| host.config.stalls.default_greetings.first().map(String::as_str))
        .unwrap_or("Mời thiếu hiệp xem hàng!");
    let mut reply = format!("dlg_text {}\n", crate::listen::commands::escape_dlg_text(greeting));
    for (i, (label, _)) in options.iter().enumerate() {
        reply.push_str(&format!("dlg_opt {i} {}\n", crate::listen::commands::escape_dlg_text(label)));
    }
    reply.push_str("dlg_end\nok simbot_stall\n");
    let listings = options.into_iter().map(|(_, entry)| entry).collect();
    accounts.get_mut(buyer).and_then(|a| a.role.as_mut()).unwrap().dialog =
        Some(crate::listen::ActiveDialog::Module(crate::module::ModuleDialog {
            module: super::ID,
            data: Box::new(StallDialog { vendor_id: id, listings }),
        }));
    reply
}

pub(crate) fn handle_choice(
    world: &crate::listen::World,
    buyer: &str,
    dlg: &StallDialog,
    idx: usize,
) -> String {
    let Some(&(uid, price)) = dlg.listings.get(idx) else {
        return "dlg_close\nfail invalid_selection\n".into();
    };
    format!("dlg_close\n{}", purchase(world, buyer, dlg.vendor_id, uid, price))
}

/// Called after taking the dialog. Recheck live stock, distance, price and funds before committing.
pub fn purchase(
    world: &crate::listen::World,
    buyer: &str,
    id: u32,
    uid: u32,
    quoted_price: i32,
) -> String {
    if world.modules.is_busy(buyer) {
        return "fail trading\n".into();
    }
    let mut hosts = super::lock_host(world);
    let Some(host) = hosts
        .as_mut()
        .filter(|h| h.config.enabled && h.config.stalls.enabled)
    else {
        return "fail no_stall\n".into();
    };
    let Some(bot) = vendor(host, id) else {
        return "fail no_stall\n".into();
    };
    let key = super::birth::account_of(bot);
    let mut accounts = world.accounts.lock().expect("accounts");
    let Some(seller) = accounts.get(&key).and_then(|a| a.role.as_ref()) else {
        return "fail no_stall\n".into();
    };
    let Some(me) = accounts.get(buyer).and_then(|a| a.role.as_ref()) else {
        return "fail enter first\n".into();
    };
    if !nearby(me, seller) {
        return "fail too_far\n".into();
    }
    let Some(item) = seller.stats.bag.iter().find(|i| i.uid == uid).cloned() else {
        return "fail item_not_found\n".into();
    };
    let Some(price) = price_for(&item, &host.config.stalls) else {
        return "fail invalid_item\n".into();
    };
    if price != quoted_price {
        return "fail price_changed\n".into();
    }
    let filter = OptionFilter::new(host.config.economy.blocked_options.clone());
    let data = crate::listen::item_to_data(&item);
    if filter.is_item_blocked(&data) {
        return "fail blocked_option\n".into();
    }
    let Some(cash) = crate::item::checked_add_cash(me.stats.cash, -price) else {
        return "fail no_money\n".into();
    };
    let Some(seller_cash) = crate::item::checked_add_cash(seller.stats.cash, price) else {
        return "fail cash_overflow\n".into();
    };
    // Check capacity on a copy because stacking can partially modify the bag.
    let mut next = me.stats.clone();
    if next.add_to_bag(item).is_err() {
        return "fail bag_full\n".into();
    }
    next.cash = cash;
    let mut manager = VirtualStallManager::default();
    manager.stalls.insert(
        key.clone(),
        BotStall {
            bot_name: key.clone(),
            world: seller.world,
            x: seller.x,
            y: seller.y,
            greeting: String::new(),
            listings: vec![StallListing { item: data, price }],
        },
    );
    if let Err(reason) = manager.buy_item(
        &key,
        buyer,
        uid,
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs()),
        &filter,
        &host.store,
    ) {
        return format!("fail {reason}\n");
    }
    let seller = accounts.get_mut(&key).unwrap().role.as_mut().unwrap();
    seller.stats.remove_from_bag(uid);
    seller.stats.cash = seller_cash;
    seller.inv_dirty = true;
    seller.stat_dirty = true;
    let me = accounts.get_mut(buyer).unwrap().role.as_mut().unwrap();
    me.stats = next;
    me.inv_dirty = true;
    me.stat_dirty = true;
    let reply = format!(
        "{}{}ok simbot_stall_buy\n",
        me.stats.inv_lines(),
        me.stats.stat_line(&world.player_tables)
    );
    host.dirty = true;
    drop(accounts);
    drop(hosts);
    crate::listen::save_account_snapshot(world, buyer);
    reply
}

#[derive(Default)]
pub struct ChatReplies {
    waiting: Vec<(u64, String, String)>,
    last: HashMap<u32, u64>,
}

fn reply_kind(text: &str) -> Option<&'static str> {
    let t = text.to_lowercase();
    let words: Vec<_> = t.split(|c: char| !c.is_alphanumeric()).filter(|s| !s.is_empty()).collect();
    if words.contains(&"boss") { Some("boss") }
    else if words.contains(&"pt") || t.contains("lập đội") || t.contains("lap doi") || words.contains(&"solo") { Some("team") }
    else if words.contains(&"mua") { Some("buy") }
    else if words.contains(&"bán") || words.contains(&"ban") { Some("sell") }
    else { None }
}

fn reply_line(kind: &str, seed: u32) -> &'static str {
    let lines: &[&str] = match kind {
        "boss" => &["Có boss ở đâu vậy, cho mình xin tọa độ nhé!", "Nếu còn chỗ săn boss cho mình đi cùng với!"],
        "team" => &["Ai lập đội cho mình tham gia với nhé!", "Mình cũng muốn đi cùng, còn slot không?"],
        "buy" => &["Bạn cần mua món gì, ghé sạp mình xem nhé!", "Mời bạn xem hàng ở sạp, giá có ghi sẵn đó!"],
        _ => &["Bạn có món gì muốn bán vậy?", "Bạn bán đồ gì, cho mình xem thử nhé!"],
    };
    lines[seed as usize % lines.len()]
}

/// Queue at most one reply per message. Only real players can trigger replies.
pub fn queue_chat(world: &crate::listen::World, sender: &str, channel: &str, text: &str) {
    let Some(kind) = reply_kind(text) else { return };
    let now = world.frames.load(std::sync::atomic::Ordering::Relaxed);
    let mut hosts = super::lock_host(world);
    let Some(host) = hosts.as_mut().filter(|h| h.config.enabled) else { return };
    let accounts = world.accounts.lock().expect("accounts");
    let Some(sender_role) = accounts.get(sender).and_then(|a| a.role.as_ref()).filter(|r| !r.is_simbot) else { return };
    if host.stall_chat.waiting.len() >= 64 { return }
    let candidate = host.snapshot.bots.iter().filter_map(|b| {
        let key = super::birth::account_of(b);
        if !host.spawned_accounts.contains(&key) || host.stall_chat.last.get(&b.bot_id).is_some_and(|t| now.saturating_sub(*t) < 18 * 20) {
            return None;
        }
        let role = accounts.get(&key)?.role.as_ref()?;
        if role.stats.is_dead() || role.stats.chat_forbidden { return None }
        if channel == "near" && (role.world != sender_role.world ||
            !crate::listen::commands::in_sync_region(sender_role.x, sender_role.y, role.x, role.y)) {
            return None;
        }
        Some((b.bot_id, key, b.state != jx_simbot::ActivityKind::Stall))
    }).min_by_key(|(id, _, not_stall)| (*not_stall, *id));
    let Some((id, key, _)) = candidate else { return };
    host.stall_chat.last.insert(id, now);
    let delay = 36 + u64::from(id % 55);
    let line = reply_line(kind, id.wrapping_add(now as u32));
    host.stall_chat.waiting.push((now.saturating_add(delay), key, format!("say {channel} {line}")));
}

impl ChatReplies {
    pub fn drain_ready(&mut self, now: u64) -> Vec<(String, String)> {
        let mut ready = Vec::new();
        self.waiting.retain(|(due, key, cmd)| {
            if *due <= now {
                ready.push((key.clone(), cmd.clone()));
                false
            } else { true }
        });
        ready
    }
}

#[cfg(test)]
mod integration_tests {
    use super::*;
    use crate::listen::{Account, World};
    use crate::module::simbot::{birth, handle_gm_command, lock_host, SimbotHost};
    use jx_simbot::{ActivityKind, BlockedOptionRule, LedgerKind, SimbotConfig, SimbotStore};
    use std::sync::atomic::Ordering;

    fn fixture() -> (World, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("jx-stall-630-{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir_all(&dir).unwrap();
        let cfg = SimbotConfig {
            enabled: true, data_dir: dir.clone(), online_min: 1, online_max: 1, target_online: 1,
            ..Default::default()
        };
        let path = dir.join("config.json");
        std::fs::write(&path, serde_json::to_string(&cfg).unwrap()).unwrap();
        let world = crate::listen::new_simbot_test_world(SimbotHost::from_config_path(path));
        handle_gm_command(&world, "on");
        (world, dir)
    }

    #[test]
    #[cfg_attr(no_server_data, ignore = "cần data/server")]
    fn player_buys_live_stall_and_blocked_items_never_sell_630() {
        let (world, dir) = fixture();
        {
            let mut hosts = lock_host(&world);
            let host = hosts.as_mut().unwrap();
            host.snapshot.bots[0].state = ActivityKind::Stall;
            host.config.economy.blocked_options = vec![BlockedOptionRule {
                magic_id: 114, name: "kháng".into(), min_value: 20,
            }];
        }
        let mut accounts = world.accounts.lock().unwrap();
        let seller = accounts.get_mut("simbot:1").unwrap().role.as_mut().unwrap();
        let base = seller.stats.bag.first().expect("bot has bound items").clone();
        let mut item = base.clone();
        item.uid = world.next_uid.fetch_add(1, Ordering::Relaxed);
        item.name = "Kiếm thử".into();
        item.genre = 0;
        item.detail = 0;
        item.particular = 0;
        item.price = 100;
        item.magic.clear();
        let uid = item.uid;
        let mut blocked = item.clone();
        blocked.uid = world.next_uid.fetch_add(1, Ordering::Relaxed);
        blocked.magic.push(crate::item::MagicLine { attr_id: 114, val: 25, param3: 0 });
        let blocked_uid = blocked.uid;
        seller.stats.bag = vec![item, blocked];
        seller.stats.cash = 500;
        let profile = jx_simbot::BotProfile::new(999, "Người mua".into(), "none".into(), "wudang".into());
        let mut buyer = birth::build_role(&world, &profile, None);
        buyer.is_simbot = false;
        buyer.stats.cash = 1000;
        (buyer.world, buyer.x, buyer.y) = (seller.world, seller.x, seller.y);
        accounts.insert("buyer".into(), Account { password: "x".into(), role: Some(buyer), active_session: Some(1) });
        drop(accounts);
        let id = crate::team::fnv1a("simbot:1");
        let run = |cmd: &str| crate::listen::commands::command(cmd, &mut Some("buyer".into()), 1, &world);
        let dialog = run(&format!("simbot_stall {id}"));
        assert!(dialog.contains("Kiếm thử") && !dialog.contains("kháng"), "{dialog}");
        assert_eq!(purchase(&world, "buyer", id, blocked_uid, 100), "fail blocked_option\n");
        let out = run("choose 0");
        assert!(out.contains("ok simbot_stall_buy"), "{out}");
        let accounts = world.accounts.lock().unwrap();
        let buyer = accounts["buyer"].role.as_ref().unwrap();
        let seller = accounts["simbot:1"].role.as_ref().unwrap();
        assert_eq!(buyer.stats.cash, 900);
        assert!(buyer.stats.bag.iter().any(|i| i.uid == uid));
        assert_eq!(seller.stats.cash, 600);
        assert!(!seller.stats.bag.iter().any(|i| i.uid == uid));
        drop(accounts);
        let ledger = lock_host(&world).as_ref().unwrap().store.read_ledger().unwrap();
        assert_eq!(ledger.len(), 1);
        assert_eq!(ledger[0].kind, LedgerKind::StallSale);
        assert_eq!(ledger[0].silver_delta, 100);
        assert!(run("choose 0").contains("dlg_close"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    #[cfg_attr(no_server_data, ignore = "cần data/server")]
    fn chat_keywords_wait_and_cool_down_630() {
        let (world, dir) = fixture();
        let profile = jx_simbot::BotProfile::new(999, "Người chơi".into(), "none".into(), "wudang".into());
        let mut player = birth::build_role(&world, &profile, None);
        player.is_simbot = false;
        world.accounts.lock().unwrap().insert("buyer".into(), Account { password: "x".into(), role: Some(player), active_session: Some(1) });
        for (text, kind) in [("pt", "team"), ("lập đội", "team"), ("solo", "team"), ("mua đồ", "buy"), ("bán đồ", "sell"), ("boss ở đâu", "boss")] {
            assert_eq!(reply_kind(text), Some(kind));
        }
        assert_eq!(reply_kind("xin chào"), None);
        world.frames.store(100, Ordering::Relaxed);
        queue_chat(&world, "buyer", "world", "mua đồ");
        queue_chat(&world, "buyer", "world", "bán đồ");
        queue_chat(&world, "simbot:1", "world", "boss");
        let mut hosts = lock_host(&world);
        let chat = &mut hosts.as_mut().unwrap().stall_chat;
        assert!(chat.drain_ready(135).is_empty());
        assert_eq!(chat.drain_ready(200).len(), 1);
        drop(hosts);
        world.frames.store(461, Ordering::Relaxed);
        queue_chat(&world, "buyer", "world", "boss");
        assert_eq!(lock_host(&world).as_mut().unwrap().stall_chat.drain_ready(600).len(), 1);
        let _ = std::fs::remove_dir_all(dir);
    }
}
