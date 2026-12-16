//! 验证滑动窗口、先进先出、取消与限流统计

use std::{sync::Arc, time::Duration};

use account_rpm::{Limiter, Limits, Rejection};
use serde_json::{Value, json};
use tokio::{
    task::{JoinHandle, yield_now},
    time::{Instant, advance},
};

fn configured(options: Value) -> Arc<Limiter> {
    let limits: Limits = serde_json::from_value(options).unwrap();
    assert!(limits.valid());
    Arc::new(Limiter::new(limits))
}

async fn submit(limiter: &Arc<Limiter>, id: &'static str) -> JoinHandle<Result<(), Rejection>> {
    let limiter = Arc::clone(limiter);
    let job = tokio::spawn(async move { limiter.admit(id).await });
    yield_now().await;
    job
}

#[tokio::test(start_paused = true)]
async fn one_limit_applies_independently_to_every_account() {
    let limiter = configured(json!({"rpm": 2, "maxWaiting": 0}));
    for id in ["acct_a", "acct_b", "acct_a", "acct_b"] {
        limiter.admit(id).await.unwrap();
    }
    for id in ["acct_a", "acct_b"] {
        assert_eq!(limiter.admit(id).await, Err(Rejection::QueueFull));
    }
    assert_eq!(limiter.snapshot().totals.admitted, 4);
}

#[tokio::test(start_paused = true)]
async fn window_releases_one_slot_at_a_time_in_fifo_order() {
    let limiter = configured(json!({"rpm": 2}));
    limiter.admit("acct_a").await.unwrap();
    advance(Duration::from_secs(4)).await;
    limiter.admit("acct_a").await.unwrap();
    advance(Duration::from_secs(51)).await;
    let first = submit(&limiter, "acct_a").await;
    let second = submit(&limiter, "acct_a").await;
    let snapshot = limiter.snapshot();
    let a = &snapshot.accounts["acct_a"];
    assert_eq!((a.used, a.waiting, a.next_release_ms), (2, 2, Some(5000)));
    limiter.admit("acct_b").await.unwrap();
    advance(Duration::from_millis(4999)).await;
    assert!(!first.is_finished());
    advance(Duration::from_millis(1)).await;
    first.await.unwrap().unwrap();
    assert!(!second.is_finished());
    assert_eq!(limiter.snapshot().accounts["acct_a"].waiting, 1);
    advance(Duration::from_secs(4)).await;
    second.await.unwrap().unwrap();
    let stats = limiter.snapshot().totals;
    assert_eq!((stats.admitted, stats.queued, stats.wait_ms), (5, 2, 14000));
    advance(Duration::from_secs(60)).await;
    assert!(limiter.snapshot().accounts.is_empty());
}

#[tokio::test(start_paused = true)]
async fn queue_capacity_and_timeout_do_not_charge_rpm() {
    let limiter = configured(json!({"rpm": 1, "maxWaiting": 1, "queueTimeoutSeconds": 3}));
    limiter.admit("acct_a").await.unwrap();
    let queued = submit(&limiter, "acct_a").await;
    let start = Instant::now();
    assert_eq!(limiter.admit("acct_a").await, Err(Rejection::QueueFull));
    assert_eq!(start.elapsed(), Duration::ZERO);
    assert_eq!(queued.await.unwrap(), Err(Rejection::Timeout));
    assert_eq!(start.elapsed(), Duration::from_secs(3));
    let state = limiter.snapshot();
    assert_eq!(state.accounts["acct_a"].waiting, 0);
    assert_eq!(state.accounts["acct_a"].next_release_ms, Some(57000));
    assert_eq!(
        (
            state.totals.timed_out,
            state.totals.queue_full,
            state.totals.admitted
        ),
        (1, 1, 1)
    );
}

#[tokio::test(start_paused = true)]
async fn cancelling_head_and_middle_frees_slots_and_wakes_successor() {
    let limiter = configured(json!({"rpm": 1, "maxWaiting": 3}));
    limiter.admit("acct_a").await.unwrap();
    advance(Duration::from_secs(55)).await;
    let head = submit(&limiter, "acct_a").await;
    let middle = submit(&limiter, "acct_a").await;
    let tail = submit(&limiter, "acct_a").await;
    for job in [middle, head] {
        job.abort();
        assert!(job.await.unwrap_err().is_cancelled());
    }
    assert_eq!(limiter.snapshot().accounts["acct_a"].waiting, 1);
    let newcomer = submit(&limiter, "acct_a").await;
    advance(Duration::from_secs(5)).await;
    tail.await.unwrap().unwrap();
    assert_eq!(newcomer.await.unwrap(), Err(Rejection::Timeout));
    let stats = limiter.snapshot().totals;
    assert_eq!(
        (stats.cancelled, stats.timed_out, stats.admitted_after_wait),
        (2, 1, 1)
    );
}

#[tokio::test(start_paused = true)]
async fn simultaneous_arrivals_respect_both_caps_and_cleanup() {
    let limiter = configured(json!({"rpm": 3}));
    let mut tasks = Vec::new();
    for _ in 0..24 {
        let limiter = Arc::clone(&limiter);
        tasks.push(tokio::spawn(async move { limiter.admit("acct_a").await }));
    }
    yield_now().await;
    let state = limiter.snapshot();
    assert_eq!(
        (
            state.accounts["acct_a"].used,
            state.accounts["acct_a"].waiting
        ),
        (3, 10)
    );
    let mut counts = [0; 3];
    for task in tasks {
        match task.await.unwrap() {
            Ok(()) => counts[0] += 1,
            Err(Rejection::Timeout) => counts[1] += 1,
            Err(Rejection::QueueFull) => counts[2] += 1,
        }
    }
    assert_eq!(counts, [3, 10, 11]);
    assert_eq!(limiter.snapshot().accounts["acct_a"].waiting, 0);
}

#[tokio::test(start_paused = true)]
async fn global_cap_does_not_block_immediate_admission_elsewhere() {
    let limiter = configured(json!({"rpm": 1, "maxWaiting": 128}));
    limiter.admit("acct_a").await.unwrap();
    let mut tasks = Vec::new();
    for _ in 0..128 {
        tasks.push(submit(&limiter, "acct_a").await);
    }
    limiter.admit("acct_b").await.unwrap();
    assert_eq!(limiter.admit("acct_b").await, Err(Rejection::QueueFull));
    let head = tasks.remove(0);
    head.abort();
    assert!(head.await.unwrap_err().is_cancelled());
    assert_eq!(limiter.admit("acct_b").await, Err(Rejection::Timeout));
}

#[test]
fn invalid_configuration_cannot_disable_the_limit() {
    for options in [
        json!({}),
        json!({"rpm":-1}),
        json!({"rpm":0}),
        json!({"rpm":1.5}),
        json!({"rpm":4294967296_u64}),
        json!({"rpm":1,"unknown":true}),
        json!({"rpm":1,"maxWaiting":129}),
        json!({"rpm":1,"queueTimeoutSeconds":0}),
        json!({"rpm":1,"queueTimeoutSeconds":121}),
    ] {
        assert!(!serde_json::from_value::<Limits>(options).is_ok_and(|l| l.valid()));
    }
}

fn selected(ids: &[&str], version: u64) -> account_rpm::Selection {
    serde_json::from_value(json!({
        "version":version,"scope":{"mode":"selected","accountIds":ids}
    }))
    .unwrap()
}

#[tokio::test(start_paused = true)]
async fn selecting_accounts_never_limits_or_charges_other_accounts() {
    let limiter = configured(json!({"rpm":1,"maxWaiting":0}));
    limiter.apply_selection(selected(&["acct_a", "acct_b"], 1));
    for id in ["acct_a", "acct_b"] {
        limiter.admit(id).await.unwrap();
        assert_eq!(limiter.admit(id).await, Err(Rejection::QueueFull));
    }
    for _ in 0..10 {
        limiter.admit("acct_new").await.unwrap();
    }
    let before = limiter.snapshot();
    assert_eq!((before.accounts.len(), before.totals.admitted), (2, 2));
    assert!(!before.accounts.contains_key("acct_new"));
    limiter.apply_selection(account_rpm::Selection::default());
    limiter.admit("acct_new").await.unwrap();
    assert_eq!(limiter.admit("acct_new").await, Err(Rejection::QueueFull));
}

#[tokio::test(start_paused = true)]
async fn removing_account_releases_every_waiter_without_resetting_the_window() {
    let limiter = configured(json!({"rpm":1,"maxWaiting":3,"queueTimeoutSeconds":90}));
    for id in ["acct_a", "acct_b"] {
        limiter.admit(id).await.unwrap();
    }
    let a1 = submit(&limiter, "acct_a").await;
    let a2 = submit(&limiter, "acct_a").await;
    let b1 = submit(&limiter, "acct_b").await;
    let b2 = submit(&limiter, "acct_b").await;
    let start = Instant::now();
    limiter.apply_selection(selected(&["acct_b"], 1));
    let active = limiter.snapshot();
    assert_eq!(active.accounts["acct_b"].waiting, 2);
    assert!(!active.accounts.contains_key("acct_a"));
    assert_eq!(active.totals.released, 2);
    limiter.admit("acct_a").await.unwrap();
    // 旧队位还未重新被调度时已再次勾选该账号
    limiter.apply_selection(selected(&["acct_a", "acct_b"], 2));
    a1.await.unwrap().unwrap();
    a2.await.unwrap().unwrap();
    assert_eq!(start.elapsed(), Duration::ZERO);
    assert!(!b1.is_finished() && !b2.is_finished());
    let snapshot = limiter.snapshot();
    assert_eq!(snapshot.totals.admitted, 2);
    assert_eq!(snapshot.totals.cancelled, 0);
    assert_eq!(snapshot.accounts["acct_a"].used, 1);
    let later = submit(&limiter, "acct_a").await;
    assert!(!later.is_finished());
    advance(Duration::from_secs(60)).await;
    b1.await.unwrap().unwrap();
    later.await.unwrap().unwrap();
    assert!(!b2.is_finished());
    assert_eq!(b2.await.unwrap(), Err(Rejection::Timeout));
}

#[tokio::test(start_paused = true)]
async fn released_slots_immediately_restore_global_capacity_and_exclude_cancelled_calls() {
    let limiter = configured(json!({"rpm":1,"maxWaiting":128}));
    limiter.admit("acct_a").await.unwrap();
    limiter.admit("acct_b").await.unwrap();
    let mut jobs = Vec::new();
    for _ in 0..128 {
        jobs.push(submit(&limiter, "acct_a").await);
    }
    let cancelled = jobs.pop().unwrap();
    cancelled.abort();
    assert!(cancelled.await.unwrap_err().is_cancelled());
    limiter.apply_selection(selected(&["acct_b"], 1));
    let b = submit(&limiter, "acct_b").await;
    for job in jobs {
        job.await.unwrap().unwrap();
    }
    let state = limiter.snapshot();
    assert_eq!(
        (
            state.totals.released,
            state.totals.cancelled,
            state.accounts["acct_b"].waiting
        ),
        (127, 1, 1)
    );
    assert_eq!(b.await.unwrap(), Err(Rejection::Timeout));
}

#[test]
fn malformed_selections_cannot_expand_to_all_accounts() {
    for input in [
        json!({}),
        json!({"mode":"unknown"}),
        json!({"mode":"all","accountIds":[]}),
        json!({"mode":"selected"}),
        json!({"mode":"selected","accountIds":[]}),
        json!({"mode":"selected","accountIds":["key_1"]}),
    ] {
        assert!(
            !serde_json::from_value::<account_rpm::AccountScope>(input)
                .is_ok_and(|scope| scope.valid())
        );
    }
}
