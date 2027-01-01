//! Optional asynchronous OpenAI-compatible LLM chat provider for simbots (V2, #606).
//!
//! Designed to never block the 18 Hz gameserver tick:
//! - `ChatProvider::generate` always returns immediately (cache hit or Vietnamese template fallback).
//! - When `llm.enabled` is true, HTTP requests run on a dedicated background thread using a bounded
//!   channel, sliding-window rate limiter, timeout deadline, context-keyed FIFO cache, and SHXT 2006
//!   output guardrails.

use std::collections::{HashMap, VecDeque};
use std::io::{self, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::chat::{ChatContext, ChatVars, ChatVarsOwned, TemplateChatEngine};
use crate::config::LlmChatConfig;

/// Maximum Unicode character length accepted from an LLM response.
pub const MAX_LLM_LINE_CHARS: usize = 120;
/// Maximum UTF-8 byte length accepted from an LLM response.
pub const MAX_LLM_LINE_BYTES: usize = 240;

const RATE_LIMIT_WINDOW: Duration = Duration::from_secs(60);
const WORKER_QUEUE_CAPACITY: usize = 32;
const MAX_HTTP_RESPONSE_BYTES: usize = 64 * 1024;
const LOW_CACHE_WATERMARK: usize = 1;

const FORBIDDEN_TERMS: &[&str] = &[
    "chatgpt",
    "openai",
    "qwen",
    "as an ai",
    "là một ai",
    "mô hình ngôn ngữ",
    "flex",
    "cringe",
    "toxic",
    "simp",
    "slay",
    "overthinking",
    "bạch kim",
    "chuyển sinh",
    "trùng sinh",
    "kinh mạch",
    "chân nguyên",
    "phi phong",
    "skill 120",
    "skill 150",
    "kỹ năng 120",
    "kỹ năng 150",
    "bạn đồng hành",
];

const SPEAKER_PREFIXES: &[&str] = &["bot:", "assistant:", "người chơi:", "nhân vật:"];

/// Snapshot of chat provider performance and fallback telemetry for `simbot status`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChatProviderStats {
    pub enabled: bool,
    pub requests_total: u64,
    pub cache_hits: u64,
    pub cache_misses: u64,
    pub llm_ok: u64,
    pub llm_errors: u64,
    pub llm_timeouts: u64,
    pub rate_limited: u64,
    pub fallbacks: u64,
    pub avg_latency_ms: u64,
    pub last_latency_ms: u64,
}

impl ChatProviderStats {
    /// Percentage of `generate()` calls that fell back to Vietnamese templates.
    pub fn fallback_rate_pct(&self) -> f64 {
        if self.requests_total == 0 {
            0.0
        } else {
            (self.fallbacks as f64 / self.requests_total as f64) * 100.0
        }
    }
}

/// Errors produced by an LLM fetch attempt (all trigger safe template fallback).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LlmError {
    Disabled,
    RateLimited,
    InvalidEndpoint(String),
    Timeout,
    Network(String),
    HttpStatus(u16),
    InvalidResponse(String),
    RejectedByGuardrail(String),
}

/// Common interface for template and LLM-backed simbot chat generators.
pub trait ChatProvider: Send + Sync {
    /// Return a ready-to-send Vietnamese chat line without blocking the caller.
    fn generate(&self, ctx: ChatContext, vars: &ChatVars<'_>, seed: u32) -> String;

    /// Return current latency, cache, and fallback statistics.
    fn stats(&self) -> ChatProviderStats;
}

/// Zero-network chat provider backed purely by SHXT Vietnamese templates.
pub struct TemplateChatProvider {
    engine: TemplateChatEngine,
    stats: Mutex<ChatProviderStats>,
}

impl Default for TemplateChatProvider {
    fn default() -> Self {
        Self {
            engine: TemplateChatEngine::default(),
            stats: Mutex::new(ChatProviderStats::default()),
        }
    }
}

impl TemplateChatProvider {
    pub fn new(cooldown_ticks: u64) -> Self {
        Self {
            engine: TemplateChatEngine::new(cooldown_ticks),
            stats: Mutex::new(ChatProviderStats::default()),
        }
    }
}

impl ChatProvider for TemplateChatProvider {
    fn generate(&self, ctx: ChatContext, vars: &ChatVars<'_>, seed: u32) -> String {
        let mut s = self.stats.lock().expect("template chat stats");
        s.requests_total += 1;
        s.fallbacks += 1;
        self.engine.render(ctx, vars, seed)
    }

    fn stats(&self) -> ChatProviderStats {
        self.stats.lock().expect("template chat stats").clone()
    }
}

/// Build `(system_prompt, user_prompt)` tuned for SHXT 2006 kiếm hiệp dialogue.
pub fn build_shxt_prompt(ctx: ChatContext, vars: &ChatVars<'_>) -> (String, String) {
    let system = concat!(
        "Bạn là một người chơi Võ Lâm Truyền Kỳ phiên bản Sơn Hà Xã Tắc (2006). ",
        "Hãy viết đúng 1 câu thoại ngắn bằng tiếng Việt có dấu (tối đa 20 từ, dưới 120 ký tự), ",
        "phong cách kiếm hiệp giang hồ tự nhiên. Không xuống dòng, không ngoặc kép, ",
        "không giải thích, không nhắc AI, không dùng từ lóng hiện đại (flex, cringe, toxic, simp, slay, overthinking), ",
        "không nhắc nội dung đời sau (Bạch Kim, chuyển sinh, kinh mạch, skill 120, skill 150, bạn đồng hành)."
    )
    .to_string();

    let item = if vars.item.is_empty() { "vật phẩm" } else { vars.item };
    let price = if vars.price.is_empty() { "thương lượng" } else { vars.price };
    let player = if vars.player.is_empty() { "kẻ kia" } else { vars.player };
    let map = if vars.map.is_empty() { "Ba Lăng Huyện" } else { vars.map };

    let user = match ctx {
        ChatContext::Sell => format!("Rao bán {item} giá {price} lượng trên kênh thế giới."),
        ChatContext::Buy => format!("Rao thu mua {item} giá khoảng {price} lượng."),
        ChatContext::Bargain => format!("Trả giá món đồ xuống còn {price} lượng một cách thân thiện."),
        ChatContext::StallGreeting => format!("Viết lời mời khách ghé sạp hàng tại {map}."),
        ChatContext::Scammed => format!("Phàn nàn nhẹ nhàng vì {player} giao dịch nhầm tiền."),
        ChatContext::TeamInvite => format!("Rủ anh em tổ đội đi luyện cấp ở {map}."),
        ChatContext::BossCall => format!("Hô hào anh em tập trung săn Boss Hoàng Kim ở {map}."),
        ChatContext::TongKim => "Kêu gọi anh em báo danh chiến trường Tống Kim.".to_string(),
    };

    (system, user)
}

/// Sanitize and validate one raw LLM line against SHXT 2006 guardrails.
pub fn sanitize_llm_line(raw: &str) -> Result<String, &'static str> {
    let without_think = strip_think_blocks(raw)?;
    let mut normalized = String::with_capacity(without_think.len());
    let mut prev_space = false;
    for ch in without_think.chars() {
        if ch.is_control() || ch == '\r' || ch == '\n' || ch == '\t' {
            if !prev_space {
                normalized.push(' ');
                prev_space = true;
            }
        } else if ch.is_whitespace() {
            if !prev_space {
                normalized.push(' ');
                prev_space = true;
            }
        } else {
            normalized.push(ch);
            prev_space = false;
        }
    }

    let mut line = normalized.trim();
    // Repeatedly strip speaker prefixes and matching outer quotes/backticks in either order.
    loop {
        let mut changed = false;
        let lower = line.to_lowercase();
        for prefix in SPEAKER_PREFIXES {
            if lower.starts_with(prefix) {
                let prefix_chars = prefix.chars().count();
                let cut = line
                    .char_indices()
                    .nth(prefix_chars)
                    .map(|(idx, _)| idx)
                    .unwrap_or(line.len());
                line = line[cut..].trim();
                changed = true;
                break;
            }
        }
        if changed {
            continue;
        }
        let chars: Vec<char> = line.chars().collect();
        if chars.len() >= 2 {
            let first = chars[0];
            let last = chars[chars.len() - 1];
            let wrapped = matches!(
                (first, last),
                ('"', '"') | ('\'', '\'') | ('`', '`') | ('«', '»') | ('“', '”')
            );
            if wrapped {
                let start = first.len_utf8();
                let end = line.len() - last.len_utf8();
                line = line[start..end].trim();
                continue;
            }
        }
        break;
    }

    if line.chars().count() < 4 {
        return Err("too_short");
    }
    if line.chars().count() > MAX_LLM_LINE_CHARS || line.len() > MAX_LLM_LINE_BYTES {
        return Err("too_long");
    }
    if line.contains(['{', '}', '|']) {
        return Err("forbidden_chars");
    }
    if line.chars().any(is_cjk_char) {
        return Err("cjk_characters");
    }
    if !line.chars().any(is_vietnamese_diacritic) {
        return Err("missing_vietnamese_diacritics");
    }

    let lower = line.to_lowercase();
    for term in FORBIDDEN_TERMS {
        if contains_term(&lower, term) {
            return Err("forbidden_term");
        }
    }

    Ok(line.to_string())
}

fn strip_think_blocks(raw: &str) -> Result<String, &'static str> {
    let mut s = raw.to_string();
    loop {
        let lower = s.to_ascii_lowercase();
        let Some(open) = lower.find("<think>") else {
            break;
        };
        let Some(close_rel) = lower[open + 7..].find("</think>") else {
            return Err("unclosed_think");
        };
        let close_end = open + 7 + close_rel + 8;
        s.replace_range(open..close_end, " ");
    }
    Ok(s)
}

fn is_cjk_char(ch: char) -> bool {
    matches!(
        ch as u32,
        0x3000..=0x303F
            | 0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xF900..=0xFAFF
            | 0xFF00..=0xFFEF
    )
}

fn is_vietnamese_diacritic(ch: char) -> bool {
    matches!(
        ch,
        'À'..='Ã'
            | 'È'..='Ê'
            | 'Ì'..='Í'
            | 'Ò'..='Õ'
            | 'Ù'..='Ú'
            | 'Ý'
            | 'à'..='ã'
            | 'è'..='ê'
            | 'ì'..='í'
            | 'ò'..='õ'
            | 'ù'..='ú'
            | 'ý'
            | 'Ă'
            | 'ă'
            | 'Đ'
            | 'đ'
            | 'Ĩ'
            | 'ĩ'
            | 'Ũ'
            | 'ũ'
            | 'Ơ'
            | 'ơ'
            | 'Ư'
            | 'ư'
            | '\u{1EA0}'..='\u{1EF9}'
    )
}

fn contains_term(haystack_lower: &str, term: &str) -> bool {
    if term.contains(' ') {
        return haystack_lower.contains(term);
    }
    let mut start = 0;
    while let Some(pos) = haystack_lower[start..].find(term) {
        let abs = start + pos;
        let end = abs + term.len();
        let before_ok = haystack_lower[..abs]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_alphanumeric());
        let after_ok = haystack_lower[end..]
            .chars()
            .next()
            .is_none_or(|c| !c.is_alphanumeric());
        if before_ok && after_ok {
            return true;
        }
        start = end;
    }
    false
}

struct PendingJob {
    ctx: ChatContext,
    vars: ChatVarsOwned,
}

#[derive(Default)]
struct ContextCache {
    by_ctx: HashMap<ChatContext, VecDeque<String>>,
    /// Global insertion order of `(context, entry)` for strict `cache_size` cap.
    order: VecDeque<(ChatContext, String)>,
    total: usize,
}

impl ContextCache {
    fn get(&self, ctx: ChatContext, seed: u32) -> Option<(String, usize)> {
        let bucket = self.by_ctx.get(&ctx)?;
        if bucket.is_empty() {
            return None;
        }
        let idx = (seed as usize) % bucket.len();
        bucket.get(idx).cloned().map(|line| (line, bucket.len()))
    }

    fn insert(&mut self, ctx: ChatContext, line: String, cap: usize) {
        if cap == 0 {
            return;
        }
        {
            let bucket = self.by_ctx.entry(ctx).or_default();
            if bucket.iter().any(|existing| existing == &line) {
                return;
            }
        }
        while self.total >= cap {
            let Some((old_ctx, old_line)) = self.order.pop_front() else {
                break;
            };
            if let Some(bucket) = self.by_ctx.get_mut(&old_ctx) {
                if let Some(pos) = bucket.iter().position(|x| x == &old_line) {
                    bucket.remove(pos);
                    self.total = self.total.saturating_sub(1);
                }
                if bucket.is_empty() {
                    self.by_ctx.remove(&old_ctx);
                }
            }
        }
        self.by_ctx.entry(ctx).or_default().push_back(line.clone());
        self.order.push_back((ctx, line));
        self.total += 1;
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.total
    }
}

#[derive(Default)]
struct StatsInner {
    requests_total: u64,
    cache_hits: u64,
    cache_misses: u64,
    llm_ok: u64,
    llm_errors: u64,
    llm_timeouts: u64,
    rate_limited: u64,
    fallbacks: u64,
    total_latency_ms: u64,
    latency_samples: u64,
    last_latency_ms: u64,
}

impl StatsInner {
    fn snapshot(&self, enabled: bool) -> ChatProviderStats {
        let avg_latency_ms = if self.latency_samples == 0 {
            0
        } else {
            self.total_latency_ms / self.latency_samples
        };
        ChatProviderStats {
            enabled,
            requests_total: self.requests_total,
            cache_hits: self.cache_hits,
            cache_misses: self.cache_misses,
            llm_ok: self.llm_ok,
            llm_errors: self.llm_errors,
            llm_timeouts: self.llm_timeouts,
            rate_limited: self.rate_limited,
            fallbacks: self.fallbacks,
            avg_latency_ms,
            last_latency_ms: self.last_latency_ms,
        }
    }

    fn record_latency(&mut self, ms: u64) {
        self.last_latency_ms = ms;
        self.total_latency_ms = self.total_latency_ms.saturating_add(ms);
        self.latency_samples = self.latency_samples.saturating_add(1);
    }
}

struct Inner {
    config: LlmChatConfig,
    templates: TemplateChatEngine,
    cache: Mutex<ContextCache>,
    rate_limiter: Mutex<VecDeque<Instant>>,
    stats: Mutex<StatsInner>,
    shutdown: AtomicBool,
}

impl Inner {
    fn allow_request(&self, now: Instant) -> bool {
        let mut times = self.rate_limiter.lock().expect("llm rate limiter");
        while times
            .front()
            .is_some_and(|t| now.saturating_duration_since(*t) >= RATE_LIMIT_WINDOW)
        {
            times.pop_front();
        }
        if times.len() >= self.config.max_requests_per_min as usize {
            return false;
        }
        times.push_back(now);
        true
    }

    fn fetch_and_cache(&self, ctx: ChatContext, vars: &ChatVars<'_>) -> Result<String, LlmError> {
        if !self.config.enabled {
            return Err(LlmError::Disabled);
        }
        if !self.allow_request(Instant::now()) {
            self.stats.lock().expect("llm stats").rate_limited += 1;
            return Err(LlmError::RateLimited);
        }

        let started = Instant::now();
        let res = post_openai_chat_completion(&self.config, ctx, vars);
        let elapsed_ms = started.elapsed().as_millis().min(u64::MAX as u128) as u64;

        let mut stats = self.stats.lock().expect("llm stats");
        stats.record_latency(elapsed_ms);
        match res {
            Ok(line) => {
                stats.llm_ok += 1;
                drop(stats);
                self.cache
                    .lock()
                    .expect("llm cache")
                    .insert(ctx, line.clone(), self.config.cache_size);
                Ok(line)
            }
            Err(LlmError::Timeout) => {
                stats.llm_timeouts += 1;
                Err(LlmError::Timeout)
            }
            Err(err) => {
                stats.llm_errors += 1;
                Err(err)
            }
        }
    }
}

/// Non-blocking LLM chat provider with background worker, cache, rate limit, and template fallback.
pub struct LlmChatProvider {
    inner: Arc<Inner>,
    tx: Option<SyncSender<PendingJob>>,
}

impl LlmChatProvider {
    /// Construct a provider. Spawns a background worker thread only when `config.enabled` is true.
    pub fn new(config: LlmChatConfig) -> Self {
        let enabled = config.enabled;
        let inner = Arc::new(Inner {
            config,
            templates: TemplateChatEngine::default(),
            cache: Mutex::new(ContextCache::default()),
            rate_limiter: Mutex::new(VecDeque::new()),
            stats: Mutex::new(StatsInner::default()),
            shutdown: AtomicBool::new(false),
        });

        let tx = if enabled {
            let (tx, rx) = mpsc::sync_channel::<PendingJob>(WORKER_QUEUE_CAPACITY);
            let worker_inner = Arc::clone(&inner);
            let spawn_res = thread::Builder::new()
                .name("simbot-llm-chat".to_string())
                .spawn(move || {
                    while let Ok(job) = rx.recv() {
                        if worker_inner.shutdown.load(Ordering::Acquire) {
                            break;
                        }
                        let _ = worker_inner.fetch_and_cache(job.ctx, &job.vars.as_vars());
                    }
                });
            match spawn_res {
                Ok(_) => Some(tx),
                Err(_) => None,
            }
        } else {
            None
        };

        Self { inner, tx }
    }

    /// Perform one synchronous fetch (enforcing rate limit, timeout, guardrails, cache, and stats).
    /// Intended for diagnostics and deterministic tests; never call from the 18 Hz tick loop.
    pub fn fetch_once_blocking(&self, ctx: ChatContext, vars: &ChatVars<'_>) -> Result<String, LlmError> {
        self.inner.fetch_and_cache(ctx, vars)
    }

    fn enqueue(&self, ctx: ChatContext, vars: &ChatVars<'_>) {
        if let Some(tx) = &self.tx {
            let _ = tx.try_send(PendingJob {
                ctx,
                vars: ChatVarsOwned::from_vars(vars),
            });
        }
    }
}

impl Drop for LlmChatProvider {
    fn drop(&mut self) {
        self.inner.shutdown.store(true, Ordering::Release);
        self.tx = None;
    }
}

impl ChatProvider for LlmChatProvider {
    fn generate(&self, ctx: ChatContext, vars: &ChatVars<'_>, seed: u32) -> String {
        if !self.inner.config.enabled {
            let mut stats = self.inner.stats.lock().expect("llm stats");
            stats.requests_total += 1;
            stats.fallbacks += 1;
            drop(stats);
            return self.inner.templates.render(ctx, vars, seed);
        }

        let cached = self.inner.cache.lock().expect("llm cache").get(ctx, seed);
        if let Some((line, bucket_len)) = cached {
            let mut stats = self.inner.stats.lock().expect("llm stats");
            stats.requests_total += 1;
            stats.cache_hits += 1;
            drop(stats);
            if bucket_len <= LOW_CACHE_WATERMARK && bucket_len < self.inner.config.cache_size {
                self.enqueue(ctx, vars);
            }
            return line;
        }

        let mut stats = self.inner.stats.lock().expect("llm stats");
        stats.requests_total += 1;
        stats.cache_misses += 1;
        stats.fallbacks += 1;
        drop(stats);
        self.enqueue(ctx, vars);
        self.inner.templates.render(ctx, vars, seed)
    }

    fn stats(&self) -> ChatProviderStats {
        self.inner
            .stats
            .lock()
            .expect("llm stats")
            .snapshot(self.inner.config.enabled)
    }
}

struct ParsedUrl {
    host: String,
    port: u16,
    host_header: String,
    path: String,
}

pub(crate) fn validate_http_endpoint(endpoint: &str) -> Result<(), String> {
    parse_http_endpoint(endpoint).map(|_| ()).map_err(|err| match err {
        LlmError::InvalidEndpoint(msg) => msg,
        other => format!("{other:?}"),
    })
}

fn parse_http_endpoint(endpoint: &str) -> Result<ParsedUrl, LlmError> {
    let trimmed = endpoint.trim();
    if trimmed.starts_with("https://") {
        return Err(LlmError::InvalidEndpoint(
            "https not supported directly; use local HTTP proxy/sidecar".to_string(),
        ));
    }
    let Some(rest) = trimmed.strip_prefix("http://") else {
        return Err(LlmError::InvalidEndpoint(format!(
            "unsupported endpoint scheme: {trimmed}"
        )));
    };
    if rest.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(LlmError::InvalidEndpoint(
            "endpoint must not contain whitespace or control characters".to_string(),
        ));
    }
    let (authority, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/v1/chat/completions"),
    };
    if authority.is_empty() {
        return Err(LlmError::InvalidEndpoint("missing host".to_string()));
    }

    let (host, port) = if let Some(after_open) = authority.strip_prefix('[') {
        let Some(close) = after_open.find(']') else {
            return Err(LlmError::InvalidEndpoint("invalid IPv6 literal".to_string()));
        };
        let ip = &after_open[..close];
        let tail = &after_open[close + 1..];
        let port = if tail.is_empty() {
            80
        } else if let Some(p) = tail.strip_prefix(':') {
            p.parse::<u16>()
                .map_err(|_| LlmError::InvalidEndpoint(format!("invalid port: {p}")))?
        } else {
            return Err(LlmError::InvalidEndpoint("invalid IPv6 authority".to_string()));
        };
        (ip.to_string(), port)
    } else if let Some((h, p)) = authority.rsplit_once(':') {
        let port = p
            .parse::<u16>()
            .map_err(|_| LlmError::InvalidEndpoint(format!("invalid port: {p}")))?;
        (h.to_string(), port)
    } else {
        (authority.to_string(), 80)
    };

    if host.is_empty() {
        return Err(LlmError::InvalidEndpoint("empty host".to_string()));
    }

    Ok(ParsedUrl {
        host,
        port,
        host_header: authority.to_string(),
        path: path.to_string(),
    })
}

fn post_openai_chat_completion(
    cfg: &LlmChatConfig,
    ctx: ChatContext,
    vars: &ChatVars<'_>,
) -> Result<String, LlmError> {
    let url = parse_http_endpoint(&cfg.endpoint)?;
    let deadline = Instant::now() + Duration::from_millis(cfg.timeout_ms.max(1));
    let remaining = |deadline: Instant| -> Result<Duration, LlmError> {
        let now = Instant::now();
        if now >= deadline {
            Err(LlmError::Timeout)
        } else {
            Ok(deadline - now)
        }
    };

    let addrs: Vec<_> = (url.host.as_str(), url.port)
        .to_socket_addrs()
        .map_err(|e| LlmError::Network(e.to_string()))?
        .collect();
    if addrs.is_empty() {
        return Err(LlmError::Network("could not resolve endpoint host".to_string()));
    }

    let mut last_err = None;
    let mut connected = None;
    for addr in addrs {
        match TcpStream::connect_timeout(&addr, remaining(deadline)?) {
            Ok(s) => {
                connected = Some(s);
                break;
            }
            Err(err) => last_err = Some(err),
        }
    }
    let mut stream = match connected {
        Some(s) => s,
        None => return Err(map_io_err(last_err.expect("addrs non-empty"))),
    };
    stream
        .set_write_timeout(Some(remaining(deadline)?))
        .map_err(map_io_err)?;
    stream
        .set_read_timeout(Some(remaining(deadline)?))
        .map_err(map_io_err)?;

    let (system_prompt, user_prompt) = build_shxt_prompt(ctx, vars);
    let body = serde_json::to_vec(&json!({
        "model": cfg.model,
        "messages": [
            { "role": "system", "content": system_prompt },
            { "role": "user", "content": user_prompt }
        ],
        "max_tokens": 64,
        "temperature": 0.8
    }))
    .map_err(|e| LlmError::InvalidResponse(e.to_string()))?;

    let auth_header = if !cfg.api_key_env.trim().is_empty() {
        std::env::var(cfg.api_key_env.trim())
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty() && !v.contains(['\r', '\n']))
            .map(|token| format!("Authorization: Bearer {token}\r\n"))
            .unwrap_or_default()
    } else {
        String::new()
    };

    let req_head = format!(
        "POST {} HTTP/1.1\r\nHost: {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n{}\r\n",
        url.path,
        url.host_header,
        body.len(),
        auth_header
    );

    stream.write_all(req_head.as_bytes()).map_err(map_io_err)?;
    stream.write_all(&body).map_err(map_io_err)?;
    stream.flush().map_err(map_io_err)?;

    let mut raw = Vec::new();
    let mut chunk = [0u8; 2048];
    let mut header_split: Option<usize> = None;
    let mut is_chunked = false;
    let mut content_length: Option<usize> = None;
    loop {
        if let Some(split) = header_split {
            let body_bytes = &raw[split + 4..];
            if is_chunked {
                if matches!(try_decode_chunked_body(body_bytes)?, Some(_)) {
                    break;
                }
            } else if let Some(expected) = content_length {
                if body_bytes.len() >= expected {
                    break;
                }
            }
        }
        stream
            .set_read_timeout(Some(remaining(deadline)?))
            .map_err(map_io_err)?;
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                if raw.len().saturating_add(n) > MAX_HTTP_RESPONSE_BYTES {
                    return Err(LlmError::InvalidResponse("response too large".to_string()));
                }
                raw.extend_from_slice(&chunk[..n]);
                if header_split.is_none() {
                    if let Some(split) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                        header_split = Some(split);
                        let headers = String::from_utf8_lossy(&raw[..split]);
                        for line in headers.lines().skip(1) {
                            let lower = line.to_ascii_lowercase();
                            if lower.starts_with("transfer-encoding:") && lower.contains("chunked") {
                                is_chunked = true;
                            } else if let Some(val) = lower.strip_prefix("content-length:") {
                                if let Ok(len) = val.trim().parse::<usize>() {
                                    content_length = Some(len);
                                }
                            }
                        }
                    }
                }
            }
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(err) => return Err(map_io_err(err)),
        }
    }

    let Some(split) = header_split else {
        return Err(LlmError::InvalidResponse("missing HTTP header terminator".to_string()));
    };
    let headers = String::from_utf8_lossy(&raw[..split]);
    let raw_body = &raw[split + 4..];

    let status_line = headers
        .lines()
        .next()
        .ok_or_else(|| LlmError::InvalidResponse("missing HTTP status line".to_string()))?;
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or_else(|| LlmError::InvalidResponse(format!("invalid status line: {status_line}")))?;
    if !(200..=299).contains(&status) {
        return Err(LlmError::HttpStatus(status));
    }

    let decoded_body = if is_chunked {
        decode_chunked_body(raw_body)?
    } else if let Some(expected) = content_length {
        if raw_body.len() < expected {
            return Err(LlmError::InvalidResponse("truncated HTTP body".to_string()));
        }
        raw_body[..expected].to_vec()
    } else {
        raw_body.to_vec()
    };

    let json: Value = serde_json::from_slice(&decoded_body)
        .map_err(|e| LlmError::InvalidResponse(format!("invalid JSON body: {e}")))?;
    let content = json
        .get("choices")
        .and_then(|c| c.as_array())
        .and_then(|arr| arr.first())
        .and_then(|item| item.get("message"))
        .and_then(|msg| msg.get("content"))
        .and_then(|v| v.as_str())
        .ok_or_else(|| LlmError::InvalidResponse("missing choices[0].message.content".to_string()))?;

    sanitize_llm_line(content).map_err(|reason| LlmError::RejectedByGuardrail(reason.to_string()))
}

fn try_decode_chunked_body(mut data: &[u8]) -> Result<Option<Vec<u8>>, LlmError> {
    let mut out = Vec::new();
    loop {
        let Some(pos) = data.windows(2).position(|w| w == b"\r\n") else {
            return Ok(None);
        };
        let size_text = std::str::from_utf8(&data[..pos])
            .map_err(|_| LlmError::InvalidResponse("non-utf8 chunk size".to_string()))?;
        let hex = size_text.split(';').next().unwrap_or("").trim();
        let len = usize::from_str_radix(hex, 16)
            .map_err(|_| LlmError::InvalidResponse(format!("bad chunk size: {hex}")))?;
        data = &data[pos + 2..];
        if len == 0 {
            if data.starts_with(b"\r\n") || data.windows(4).any(|w| w == b"\r\n\r\n") {
                return Ok(Some(out));
            }
            return Ok(None);
        }
        let Some(needed) = len.checked_add(2) else {
            return Err(LlmError::InvalidResponse("chunk size overflow".to_string()));
        };
        if out.len().saturating_add(len) > MAX_HTTP_RESPONSE_BYTES {
            return Err(LlmError::InvalidResponse("chunked response too large".to_string()));
        }
        if data.len() < needed {
            return Ok(None);
        }
        if &data[len..needed] != b"\r\n" {
            return Err(LlmError::InvalidResponse("missing chunk CRLF terminator".to_string()));
        }
        out.extend_from_slice(&data[..len]);
        data = &data[needed..];
    }
}

fn decode_chunked_body(data: &[u8]) -> Result<Vec<u8>, LlmError> {
    try_decode_chunked_body(data)?
        .ok_or_else(|| LlmError::InvalidResponse("truncated chunk payload".to_string()))
}

fn map_io_err(err: io::Error) -> LlmError {
    match err.kind() {
        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => LlmError::Timeout,
        _ => LlmError::Network(err.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    fn read_http_request(stream: &mut TcpStream) -> String {
        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
        let mut buf = Vec::new();
        let mut tmp = [0u8; 2048];
        let mut header_end = None;
        let mut content_length = 0usize;
        loop {
            match stream.read(&mut tmp) {
                Ok(0) => break,
                Ok(n) => {
                    buf.extend_from_slice(&tmp[..n]);
                    if header_end.is_none() {
                        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                            header_end = Some(pos + 4);
                            let head = String::from_utf8_lossy(&buf[..pos]);
                            for line in head.lines() {
                                if let Some(val) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                                    content_length = val.trim().parse().unwrap_or(0);
                                }
                            }
                        }
                    }
                    if let Some(end) = header_end {
                        if buf.len() >= end + content_length {
                            break;
                        }
                    }
                }
                Err(_) => break,
            }
        }
        String::from_utf8_lossy(&buf).into_owned()
    }

    fn spawn_mock_server(
        responses: Vec<(u16, String, bool, Duration)>,
    ) -> (String, Arc<Mutex<Vec<String>>>, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock server");
        let addr = listener.local_addr().expect("local addr");
        let seen = Arc::new(Mutex::new(Vec::new()));
        let seen_clone = Arc::clone(&seen);
        let handle = thread::spawn(move || {
            for (status, body, chunked, delay) in responses {
                let Ok((mut stream, _)) = listener.accept() else {
                    break;
                };
                let req = read_http_request(&mut stream);
                seen_clone.lock().unwrap().push(req);
                if !delay.is_zero() {
                    thread::sleep(delay);
                }
                let reason = match status {
                    200 => "OK",
                    500 => "Internal Server Error",
                    _ => "Status",
                };
                let resp = if chunked {
                    format!(
                        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n{:X}\r\n{body}\r\n0\r\n\r\n",
                        body.len()
                    )
                } else {
                    format!(
                        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    )
                };
                let _ = stream.write_all(resp.as_bytes());
                let _ = stream.flush();
            }
        });
        (format!("http://{addr}/v1/chat/completions"), seen, handle)
    }

    fn openai_body(content: &str) -> String {
        json!({
            "choices": [{
                "message": { "role": "assistant", "content": content }
            }]
        })
        .to_string()
    }

    fn test_vars<'a>() -> ChatVars<'a> {
        ChatVars {
            item: "Nhẫn Kháng",
            price: "50000",
            player: "LãngKhách",
            map: "Ba Lăng Huyện",
        }
    }

    #[test]
    fn disabled_config_falls_back_immediately_without_network() {
        let provider = LlmChatProvider::new(LlmChatConfig::default());
        let line = provider.generate(ChatContext::Sell, &test_vars(), 0);
        assert!(!line.is_empty());
        assert!(!line.is_ascii());
        let s = provider.stats();
        assert!(!s.enabled);
        assert_eq!(s.requests_total, 1);
        assert_eq!(s.fallbacks, 1);
        assert_eq!(s.cache_hits, 0);
        assert_eq!(s.cache_misses, 0);
        assert!((s.fallback_rate_pct() - 100.0).abs() < f64::EPSILON);
    }

    #[test]
    fn mock_openai_endpoint_success_populates_cache_and_nonblocking_generate_hits_cache() {
        let key_env = "JX_SIMBOT_LLM_TEST_KEY_606";
        std::env::set_var(key_env, "secret-token-606");
        let reply = "Bán Nhẫn Kháng đẹp giá mềm năm vạn, bằng hữu ghé xem!";
        let (endpoint, seen, handle) = spawn_mock_server(vec![
            (200, openai_body(reply), false, Duration::ZERO),
            (200, openai_body("Ai cần Nhẫn Kháng thì mật ngữ tại Ba Lăng Huyện nhé!"), false, Duration::ZERO),
        ]);
        let cfg = LlmChatConfig {
            enabled: true,
            endpoint,
            model: "qwen2.5:3b".to_string(),
            api_key_env: key_env.to_string(),
            timeout_ms: 1000,
            max_requests_per_min: 10,
            cache_size: 8,
        };
        let provider = LlmChatProvider::new(cfg);
        let vars = test_vars();

        // First call misses cache, returns template immediately, and queues background fetch.
        let t0 = Instant::now();
        let first = provider.generate(ChatContext::Sell, &vars, 0);
        assert!(t0.elapsed() < Duration::from_millis(50));
        assert!(!first.is_empty());

        // Wait briefly for the background worker to store the LLM response.
        let wait_deadline = Instant::now() + Duration::from_secs(2);
        while provider.stats().llm_ok == 0 && Instant::now() < wait_deadline {
            thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(provider.stats().llm_ok, 1);

        let second = provider.generate(ChatContext::Sell, &vars, 0);
        assert_eq!(second, reply);
        let s = provider.stats();
        assert!(s.enabled);
        assert_eq!(s.cache_hits, 1);
        assert_eq!(s.cache_misses, 1);
        assert_eq!(s.fallbacks, 1);
        assert!(s.last_latency_ms <= 1000);

        // Wait for the opportunistic refresh triggered by low cache watermark.
        let wait_deadline = Instant::now() + Duration::from_secs(2);
        while provider.stats().llm_ok < 2 && Instant::now() < wait_deadline {
            thread::sleep(Duration::from_millis(10));
        }
        handle.join().unwrap();
        let reqs = seen.lock().unwrap();
        assert!(reqs[0].contains("\"model\":\"qwen2.5:3b\""));
        assert!(reqs[0].contains("\"messages\""));
        assert!(reqs[0].contains("Authorization: Bearer secret-token-606"));
        std::env::remove_var(key_env);
    }

    #[test]
    fn timeout_mock_endpoint_falls_back_and_does_not_block_caller() {
        let (endpoint, _seen, handle) = spawn_mock_server(vec![
            (200, openai_body("Chào huynh đệ!"), false, Duration::from_millis(500)),
            (200, openai_body("Chào huynh đệ!"), false, Duration::from_millis(500)),
        ]);
        let cfg = LlmChatConfig {
            enabled: true,
            endpoint,
            model: "qwen2.5:3b".to_string(),
            api_key_env: String::new(),
            timeout_ms: 120,
            max_requests_per_min: 10,
            cache_size: 8,
        };
        let provider = LlmChatProvider::new(cfg);

        // Direct blocking fetch times out cleanly and records timeout telemetry.
        let err = provider.fetch_once_blocking(ChatContext::Buy, &test_vars());
        assert_eq!(err, Err(LlmError::Timeout));
        assert_eq!(provider.stats().llm_timeouts, 1);

        // Non-blocking generate() returns template immediately without waiting for network.
        let t0 = Instant::now();
        let line = provider.generate(ChatContext::Buy, &test_vars(), 0);
        assert!(t0.elapsed() < Duration::from_millis(30));
        assert!(!line.is_empty());
        assert!(!line.is_ascii());
        handle.join().unwrap();
    }

    #[test]
    fn rate_limit_enforces_max_requests_per_min_and_falls_back() {
        let (endpoint, _seen, handle) = spawn_mock_server(vec![
            (200, openai_body("Thu mua Nhẫn Kháng giá tốt đây anh em!"), false, Duration::ZERO),
            (200, openai_body("Cần mua gấp Nhẫn Kháng tại Ba Lăng!"), false, Duration::ZERO),
        ]);
        let cfg = LlmChatConfig {
            enabled: true,
            endpoint,
            model: "qwen2.5:3b".to_string(),
            api_key_env: String::new(),
            timeout_ms: 1000,
            max_requests_per_min: 2,
            cache_size: 8,
        };
        let provider = LlmChatProvider::new(cfg);
        assert!(provider.fetch_once_blocking(ChatContext::Buy, &test_vars()).is_ok());
        assert!(provider.fetch_once_blocking(ChatContext::Buy, &test_vars()).is_ok());
        assert_eq!(
            provider.fetch_once_blocking(ChatContext::Buy, &test_vars()),
            Err(LlmError::RateLimited)
        );
        assert_eq!(provider.stats().rate_limited, 1);

        // Uncached context falls back cleanly to template when rate-limited.
        let fallback = provider.generate(ChatContext::TongKim, &test_vars(), 0);
        assert!(!fallback.is_empty());
        assert!(!fallback.is_ascii());
        handle.join().unwrap();
    }

    #[test]
    fn guardrails_filter_too_long_control_chars_modern_slang_and_post_shxt() {
        let cleaned = sanitize_llm_line("Bot: \"Bán đồ\r\n\t\x07giá mềm anh em ơi!\"").unwrap();
        assert_eq!(cleaned, "Bán đồ giá mềm anh em ơi!");

        let too_long = "á".repeat(MAX_LLM_LINE_CHARS + 1);
        assert_eq!(sanitize_llm_line(&too_long), Err("too_long"));
        assert_eq!(sanitize_llm_line("Ban do gia re"), Err("missing_vietnamese_diacritics"));
        assert_eq!(sanitize_llm_line("Món {item} ngon quá!"), Err("forbidden_chars"));
        assert_eq!(sanitize_llm_line("Hôm nay flex đồ quá đỉnh!"), Err("forbidden_term"));
        assert_eq!(sanitize_llm_line("Kẻ kia chơi toxic lắm anh em!"), Err("forbidden_term"));
        assert_eq!(sanitize_llm_line("Tôi là ChatGPT giúp bạn đây!"), Err("forbidden_term"));
        assert_eq!(sanitize_llm_line("Ai bán đồ Bạch Kim giá rẻ?"), Err("forbidden_term"));
        assert_eq!(sanitize_llm_line("Đang luyện skill 120 ở bãi!"), Err("forbidden_term"));

        let (endpoint, _seen, handle) = spawn_mock_server(vec![(
            200,
            openai_body(&"đ".repeat(MAX_LLM_LINE_CHARS + 5)),
            false,
            Duration::ZERO,
        )]);
        let cfg = LlmChatConfig {
            enabled: true,
            endpoint,
            model: "qwen2.5:3b".to_string(),
            api_key_env: String::new(),
            timeout_ms: 1000,
            max_requests_per_min: 10,
            cache_size: 2,
        };
        let provider = LlmChatProvider::new(cfg);
        assert_eq!(
            provider.fetch_once_blocking(ChatContext::Sell, &test_vars()),
            Err(LlmError::RejectedByGuardrail("too_long".to_string()))
        );
        assert_eq!(provider.stats().llm_errors, 1);

        // Cache eviction strictly honors cache_size.
        let mut cache = ContextCache::default();
        cache.insert(ChatContext::Sell, "Câu một rất hay!".into(), 2);
        cache.insert(ChatContext::Buy, "Câu hai rất hay!".into(), 2);
        cache.insert(ChatContext::Bargain, "Câu ba rất hay!".into(), 2);
        assert_eq!(cache.len(), 2);
        assert!(cache.get(ChatContext::Sell, 0).is_none());
        assert!(cache.get(ChatContext::Buy, 0).is_some());
        assert!(cache.get(ChatContext::Bargain, 0).is_some());
        handle.join().unwrap();
    }

    #[test]
    fn chunked_transfer_encoding_and_http_error_handling() {
        let reply = "Báo danh Tống Kim nhanh lên anh em ơi!";
        let (endpoint, _seen, handle) = spawn_mock_server(vec![
            (200, openai_body(reply), true, Duration::ZERO),
            (500, r#"{"error":"boom"}"#.to_string(), false, Duration::ZERO),
        ]);
        let cfg = LlmChatConfig {
            enabled: true,
            endpoint,
            model: "qwen2.5:3b".to_string(),
            api_key_env: String::new(),
            timeout_ms: 1000,
            max_requests_per_min: 10,
            cache_size: 8,
        };
        let provider = LlmChatProvider::new(cfg);
        assert_eq!(
            provider.fetch_once_blocking(ChatContext::TongKim, &test_vars()).unwrap(),
            reply
        );
        assert_eq!(
            provider.fetch_once_blocking(ChatContext::BossCall, &test_vars()),
            Err(LlmError::HttpStatus(500))
        );
        assert_eq!(provider.stats().llm_errors, 1);
        handle.join().unwrap();
    }

    #[test]
    fn keep_alive_server_stops_reading_at_content_length_without_timeout() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind keep-alive mock");
        let addr = listener.local_addr().expect("local addr");
        let reply = "Bán Nhẫn Kháng giá mềm tại Ba Lăng Huyện!";
        let body = openai_body(reply);
        let handle = thread::spawn(move || {
            let Ok((mut stream, _)) = listener.accept() else {
                return;
            };
            let _ = read_http_request(&mut stream);
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: keep-alive\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(resp.as_bytes());
            let _ = stream.flush();
            // Intentionally keep socket open well past client timeout_ms.
            thread::sleep(Duration::from_millis(600));
        });

        let cfg = LlmChatConfig {
            enabled: true,
            endpoint: format!("http://{addr}/v1/chat/completions"),
            model: "qwen2.5:3b".to_string(),
            api_key_env: String::new(),
            timeout_ms: 250,
            max_requests_per_min: 10,
            cache_size: 4,
        };
        let provider = LlmChatProvider::new(cfg);
        let t0 = Instant::now();
        let got = provider.fetch_once_blocking(ChatContext::Sell, &test_vars()).unwrap();
        assert_eq!(got, reply);
        assert!(t0.elapsed() < Duration::from_millis(200));
        handle.join().unwrap();
    }

    #[test]
    fn guardrails_reject_cjk_emoji_only_and_strip_think_and_quoted_prefixes() {
        assert_eq!(
            sanitize_llm_line("<think>suy nghĩ nội bộ</think> \"Bot: Bán Nhẫn Kháng giá mềm!\"").unwrap(),
            "Bán Nhẫn Kháng giá mềm!"
        );
        assert_eq!(
            sanitize_llm_line("<think>chưa đóng thẻ Bán Nhẫn Kháng!"),
            Err("unclosed_think")
        );
        assert_eq!(sanitize_llm_line("出售戒指五万两，兄弟快来买！"), Err("cjk_characters"));
        assert_eq!(sanitize_llm_line("Bán Nhẫn Kháng 五万两!"), Err("cjk_characters"));
        assert_eq!(
            sanitize_llm_line("Ban do gia re 😀"),
            Err("missing_vietnamese_diacritics")
        );
        assert_eq!(
            sanitize_llm_line("Lên cấp trùng sinh đánh sướng quá!"),
            Err("forbidden_term")
        );
        assert_eq!(
            sanitize_llm_line("Mua phi phong giá cao tại Ba Lăng!"),
            Err("forbidden_term")
        );
        assert_eq!(
            sanitize_llm_line("Học kỹ năng 120 ở đâu vậy anh em?"),
            Err("forbidden_term")
        );
    }

    #[test]
    fn cache_size_one_does_not_retrigger_refresh_on_cache_hit() {
        let reply = "Bán Nhẫn Kháng giá mềm tại Ba Lăng Huyện!";
        let (endpoint, seen, handle) = spawn_mock_server(vec![(
            200,
            openai_body(reply),
            false,
            Duration::ZERO,
        )]);
        let cfg = LlmChatConfig {
            enabled: true,
            endpoint,
            model: "qwen2.5:3b".to_string(),
            api_key_env: String::new(),
            timeout_ms: 500,
            max_requests_per_min: 10,
            cache_size: 1,
        };
        let provider = LlmChatProvider::new(cfg);
        assert_eq!(
            provider.fetch_once_blocking(ChatContext::Sell, &test_vars()).unwrap(),
            reply
        );
        for seed in 0..5 {
            assert_eq!(provider.generate(ChatContext::Sell, &test_vars(), seed), reply);
        }
        thread::sleep(Duration::from_millis(50));
        assert_eq!(provider.stats().llm_ok, 1);
        assert_eq!(provider.stats().cache_hits, 5);
        assert_eq!(seen.lock().unwrap().len(), 1);
        handle.join().unwrap();
    }
}
