//! 通过 CPR 私有状态保存账号范围，只有首次访问或写入结果不明时才回读

use account_rpm::{AccountScope, Limiter, Limits, Selection};
use gateway_plugin_sdk::{
    ErrorCode, PluginFault,
    call::host::{
        STATE_GET, STATE_PUT, StateGetRequest, StateGetResult, StatePutRequest, StatePutResult,
    },
    client::{HostClient, SessionError},
};
use tokio::sync::RwLock;

const NAMESPACE: &str = "scope";
const KEY: &str = "accounts";

pub(super) struct Runtime {
    limiter: Limiter,
    loaded: RwLock<bool>,
}

fn invalid() -> PluginFault {
    PluginFault::new(
        ErrorCode::Fault,
        "Unable to verify the account limit scope.",
    )
}

impl Runtime {
    pub(super) fn new(limits: Limits) -> Self {
        Self {
            limiter: Limiter::new(limits),
            loaded: RwLock::new(false),
        }
    }

    pub(super) async fn limiter(&self, host: &HostClient) -> Result<&Limiter, PluginFault> {
        if *self.loaded.read().await {
            return Ok(&self.limiter);
        }
        let mut loaded = self.loaded.write().await;
        if !*loaded {
            let query = StateGetRequest {
                namespace: NAMESPACE.into(),
                key: KEY.into(),
            };
            let reply = host
                .call(
                    STATE_GET,
                    serde_json::to_value(query).map_err(|_| invalid())?,
                    vec![],
                )
                .await
                .map_err(SessionError::into_plugin_fault)?;
            let result: StateGetResult =
                serde_json::from_value(reply.result).map_err(|_| invalid())?;
            let selection = match result.record {
                None => Selection::default(),
                Some(record) if record.schema_version == 1 => {
                    let scope: AccountScope =
                        serde_json::from_value(record.value).map_err(|_| invalid())?;
                    if !scope.valid() {
                        return Err(invalid());
                    }
                    Selection {
                        version: Some(record.version),
                        scope,
                    }
                }
                _ => return Err(invalid()),
            };
            self.limiter.apply_selection(selection);
            *loaded = true;
        }
        Ok(&self.limiter)
    }

    pub(super) async fn save(
        &self,
        host: &HostClient,
        selection: Selection,
    ) -> Result<&Limiter, PluginFault> {
        let query = StatePutRequest {
            namespace: NAMESPACE.into(),
            key: KEY.into(),
            expected_version: selection.version,
            value: serde_json::to_value(&selection.scope).map_err(|_| invalid())?,
        };
        let params = serde_json::to_value(query).map_err(|_| invalid())?;
        let mut loaded = self.loaded.write().await;
        // 保存中断、发生冲突或宿主未确认结果时，下一次访问必须重新读取
        *loaded = false;
        let reply = host
            .call(STATE_PUT, params, vec![])
            .await
            .map_err(SessionError::into_plugin_fault)?;
        let result: StatePutResult = serde_json::from_value(reply.result).map_err(|_| invalid())?;
        self.limiter.apply_selection(Selection {
            version: Some(result.version),
            scope: selection.scope,
        });
        *loaded = true;
        Ok(&self.limiter)
    }
}
