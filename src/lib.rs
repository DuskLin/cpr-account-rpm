//! 对 CPR 已选定的账号做滑动窗口准入和有界排队

use std::{
    collections::{BTreeSet, HashMap, VecDeque},
    num::NonZeroU32,
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};

use serde::{Deserialize, Serialize};
use tokio::{
    sync::Notify,
    time::{Instant, sleep_until},
};

const WINDOW: Duration = Duration::from_secs(60);
// SDK 会话上限为 256，给其他账号、响应流和管理调用留出容量
const MAX_TOTAL_WAITING: usize = 128;

/// 所有账号使用同一组参数，各自维护窗口和等待位置
#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Limits {
    rpm: NonZeroU32,
    #[serde(default = "default_waiting")]
    max_waiting: usize,
    #[serde(default = "default_timeout")]
    queue_timeout_seconds: u64,
}

fn default_waiting() -> usize {
    10
}
fn default_timeout() -> u64 {
    15
}

impl Limits {
    /// 安装时宿主校验清单，握手时再次校验计时器和队列边界
    pub fn valid(&self) -> bool {
        self.max_waiting <= MAX_TOTAL_WAITING && (1..=120).contains(&self.queue_timeout_seconds)
    }

    /// 单次尝试从入队开始计时
    pub fn timeout(&self) -> Duration {
        Duration::from_secs(self.queue_timeout_seconds)
    }
}

/// 显式区分全部账号与指定范围，空选不能退回全部账号
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "camelCase", deny_unknown_fields)]
pub enum AccountScope {
    All {},
    Selected {
        #[serde(rename = "accountIds")]
        account_ids: BTreeSet<String>,
    },
}

impl AccountScope {
    /// 只按宿主传入的稳定账号 ID 判断是否限流
    pub fn includes(&self, id: &str) -> bool {
        match self {
            Self::All {} => true,
            Self::Selected { account_ids } => account_ids.contains(id),
        }
    }

    /// 目录中的账号可能被移除，已保存的范围仍按原 ID 生效
    pub fn valid(&self) -> bool {
        match self {
            Self::All {} => true,
            Self::Selected { account_ids } => {
                !account_ids.is_empty()
                    && account_ids.iter().all(|id| {
                        id.starts_with("acct_") && id.len() <= 128 && !id.contains(char::is_control)
                    })
            }
        }
    }
}

/// 版本为空时只允许创建第一份范围配置
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    pub version: Option<u64>,
    pub scope: AccountScope,
}

impl Default for Selection {
    fn default() -> Self {
        Self {
            version: None,
            scope: AccountScope::All {},
        }
    }
}

/// 插件进程启动以来的累计次数，仅统计经过本实例的尝试
#[derive(Clone, Copy, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Totals {
    pub admitted: u64,
    pub queued: u64,
    pub timed_out: u64,
    pub queue_full: u64,
    pub cancelled: u64,
    pub released: u64,
    pub admitted_after_wait: u64,
    pub wait_ms: u64,
}

/// 最近 60 秒的放行数、当前队长及最早一条记录的剩余时间
#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    pub used: usize,
    pub waiting: usize,
    pub next_release_ms: Option<u64>,
}

/// 同一时刻的内存快照，不访问上游
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub selection: Selection,
    pub limits: Limits,
    pub totals: Totals,
    pub accounts: HashMap<String, Usage>,
}

/// 两种拒绝均发生在调用下游之前
#[derive(Debug, PartialEq, Eq)]
pub enum Rejection {
    QueueFull,
    Timeout,
}

#[derive(Default)]
struct Account {
    starts: VecDeque<Instant>,
    queue: VecDeque<Arc<Notify>>,
}

impl Account {
    fn prune(&mut self, now: Instant) {
        while self
            .starts
            .front()
            .is_some_and(|t| now.duration_since(*t) >= WINDOW)
        {
            self.starts.pop_front();
        }
    }

    fn try_start(&mut self, now: Instant, rpm: NonZeroU32) -> bool {
        self.prune(now);
        if self.starts.len() >= rpm.get() as usize {
            return false;
        }
        self.starts.push_back(now);
        true
    }

    fn next_release(&self) -> Option<Instant> {
        self.starts.front().map(|t| *t + WINDOW)
    }
}

struct State {
    selection: Selection,
    accounts: HashMap<String, Account>,
    last_cleanup: Instant,
    waiting: usize,
    totals: Totals,
}

/// 同一进程中的所有 Key 和模型按账号共享额度
pub struct Limiter {
    limits: Limits,
    state: Mutex<State>,
}

impl Limiter {
    /// 用握手配置建立空窗口
    pub fn new(limits: Limits) -> Self {
        Self {
            limits,
            state: Mutex::new(State {
                selection: Selection::default(),
                accounts: HashMap::new(),
                last_cleanup: Instant::now(),
                waiting: 0,
                totals: Totals::default(),
            }),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// 仅在宿主读取或提交成功后切换范围，保留原有的计数以防反复切换重置窗口
    pub fn apply_selection(&self, selection: Selection) {
        let mut state = self.state();
        let mut released = Vec::new();
        if let AccountScope::Selected { .. } = selection.scope {
            for (id, account) in &mut state.accounts {
                if !account.queue.is_empty() && !selection.scope.includes(id) {
                    released.extend(account.queue.drain(..));
                }
            }
        }
        state.waiting -= released.len();
        state.totals.released += released.len() as u64;
        state.selection = selection;
        drop(state);
        for signal in released {
            signal.notify_one();
        }
    }

    /// 只有放行才计入 RPM，等待中取消会立即释放位置
    ///
    /// # Errors
    ///
    /// 队列已满或到达等待期限时拒绝本次尝试
    pub async fn admit(&self, id: &str) -> Result<(), Rejection> {
        let Some(mut ticket) = self.enter(id)? else {
            return Ok(());
        };
        loop {
            let until = {
                let mut state = self.state();
                // 移出范围时原队位已被摘除，即使账号随即被重新选中，旧等待者也必须放行
                let Some(account) = state.accounts.get_mut(id) else {
                    return Ok(());
                };
                let Some(index) = account
                    .queue
                    .iter()
                    .position(|item| Arc::ptr_eq(item, &ticket.signal))
                else {
                    return Ok(());
                };
                let now = Instant::now();
                if now >= ticket.deadline {
                    ticket.settled = true;
                    state.totals.timed_out += 1;
                    return Err(Rejection::Timeout);
                }
                if index == 0 {
                    if account.try_start(now, self.limits.rpm) {
                        state.totals.admitted += 1;
                        state.totals.admitted_after_wait += 1;
                        state.totals.wait_ms += now.duration_since(ticket.start).as_millis() as u64;
                        ticket.settled = true;
                        return Ok(());
                    }
                    account
                        .next_release()
                        .unwrap_or(ticket.deadline)
                        .min(ticket.deadline)
                } else {
                    ticket.deadline
                }
            };
            // 仅队首按最早释放时间醒来，其他请求等待前驱出队或自己的期限
            tokio::select! {
                () = ticket.signal.notified() => {}
                () = sleep_until(until) => {}
            }
        }
    }

    fn enter<'a>(&'a self, id: &'a str) -> Result<Option<Ticket<'a>>, Rejection> {
        let mut state = self.state();
        if !state.selection.scope.includes(id) {
            return Ok(None);
        }
        let now = Instant::now();
        if now.duration_since(state.last_cleanup) >= WINDOW {
            state.accounts.retain(|_, item| {
                !item.queue.is_empty()
                    || item
                        .starts
                        .back()
                        .is_some_and(|t| now.duration_since(*t) < WINDOW)
            });
            state.last_cleanup = now;
        }
        let saturated = state.waiting >= MAX_TOTAL_WAITING;
        let account = state.accounts.entry(id.to_owned()).or_default();
        if account.queue.is_empty() && account.try_start(now, self.limits.rpm) {
            state.totals.admitted += 1;
            return Ok(None);
        }
        if saturated || account.queue.len() >= self.limits.max_waiting {
            state.totals.queue_full += 1;
            return Err(Rejection::QueueFull);
        }
        let signal = Arc::new(Notify::new());
        account.queue.push_back(Arc::clone(&signal));
        state.waiting += 1;
        state.totals.queued += 1;
        Ok(Some(Ticket {
            limiter: self,
            id,
            signal,
            start: now,
            deadline: now + self.limits.timeout(),
            settled: false,
        }))
    }

    /// 即使没有新请求，页面查询也会按当前时间移除过期记录
    pub fn snapshot(&self) -> Snapshot {
        let mut state = self.state();
        let now = Instant::now();
        let mut accounts = HashMap::new();
        let State {
            accounts: windows,
            selection,
            ..
        } = &mut *state;
        windows.retain(|id, account| {
            account.prune(now);
            if account.starts.is_empty() && account.queue.is_empty() {
                return false;
            }
            if !selection.scope.includes(id) {
                return true;
            }
            accounts.insert(
                id.clone(),
                Usage {
                    used: account.starts.len(),
                    waiting: account.queue.len(),
                    next_release_ms: account
                        .next_release()
                        .map(|t| t.duration_since(now).as_millis() as u64),
                },
            );
            true
        });
        Snapshot {
            selection: state.selection.clone(),
            limits: self.limits,
            totals: state.totals,
            accounts,
        }
    }
}

// SDK 取消父调用时会丢弃处理 future，释放队位不依赖异步清理任务
struct Ticket<'a> {
    limiter: &'a Limiter,
    id: &'a str,
    signal: Arc<Notify>,
    start: Instant,
    deadline: Instant,
    settled: bool,
}

impl Drop for Ticket<'_> {
    fn drop(&mut self) {
        let mut state = self.limiter.state();
        let Some(account) = state.accounts.get_mut(self.id) else {
            return;
        };
        let Some(index) = account
            .queue
            .iter()
            .position(|item| Arc::ptr_eq(item, &self.signal))
        else {
            return;
        };
        account.queue.remove(index);
        let next = if index == 0 {
            account.queue.front().cloned()
        } else {
            None
        };
        state.waiting -= 1;
        if !self.settled {
            state.totals.cancelled += 1;
        }
        drop(state);
        if let Some(next) = next {
            next.notify_one();
        }
    }
}
