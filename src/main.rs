//! 只在 CPR 完成选号后限速，管理页面读取同一个进程的窗口

mod management;

use std::sync::Arc;

use account_rpm::{Limiter, Limits, Rejection};
use gateway_plugin_sdk::{
    CallBudgets, ErrorCode, Manifest, PluginFault, ResolvedCallBudgets, Stage,
    client::{PluginBuilder, PluginSession, RequestCall, SessionConfig, SessionError},
};

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut session = PluginSession::accept(
        tokio::io::stdin(),
        tokio::io::stdout(),
        SessionConfig::default(),
    )
    .await?;
    let hello = session.handshake();
    let manifest = Manifest::from_author_slice(include_bytes!("../plugin.json"))?;
    if hello.plugin_id != manifest.plugin_id()? || hello.contributes != manifest.contributes {
        return Err(SessionError::Handshake.into());
    }
    let limits: Limits = serde_json::from_value(hello.configuration.clone())
        .map_err(|_| SessionError::Configuration)?;
    if !limits.valid() {
        return Err(SessionError::Configuration.into());
    }
    // 给队列超时后的错误交付留出处理时间，宿主请求截止时间仍优先
    let base = ResolvedCallBudgets::resolve(&CallBudgets::new())?.budget(Stage::Attempt);
    session.set_call_budgets(CallBudgets::from([(
        Stage::Attempt,
        (base + limits.timeout()).as_millis() as u64,
    )]))?;
    let limiter = Arc::new(Limiter::new(limits));
    let monitor = Arc::clone(&limiter);
    let plugin = PluginBuilder::from_manifest(manifest)?
        .management(management::registration(), move |call| {
            management::handle(call, Arc::clone(&monitor))
        })?
        .middleware(move |call: RequestCall| {
            let limiter = Arc::clone(&limiter);
            async move {
                let account = call.request.head.account_id.as_deref().ok_or_else(|| {
                    PluginFault::new(ErrorCode::Rejected, "Missing upstream account ID.")
                })?;
                limiter.admit(account).await.map_err(|reason| {
                    PluginFault::new(
                        ErrorCode::Rejected,
                        match reason {
                            Rejection::QueueFull => "The account rate limit queue is full.",
                            Rejection::Timeout => "The account rate limit wait timed out.",
                        },
                    )
                })?;
                call.next.run(call.request).await
            }
        })?
        .build()?;
    session.run(plugin).await?;
    Ok(())
}
