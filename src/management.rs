//! 通过管理桥分别提供账号目录和实时计数，轮询计数不查询宿主

use std::sync::Arc;

use account_rpm::Limiter;
use gateway_plugin_sdk::{
    ErrorCode, PluginFault,
    call::{
        data::AccountFactsQuery,
        management::{
            ManagementPage, ManagementRegistration, ManagementRequest, ManagementResource,
            ManagementResponse, ManagementRoute,
        },
    },
    client::{HostClient, TypedCall, TypedReply},
};
use serde::Serialize;

const JSON: &str = "application/json";

pub(super) fn registration() -> ManagementRegistration {
    ManagementRegistration {
        routes: ["api/accounts", "api/usage"]
            .into_iter()
            .map(|path| ManagementRoute {
                method: "GET".into(),
                path: path.into(),
                request_content_types: vec![],
                response_content_types: vec![JSON.into()],
            })
            .collect(),
        resources: ["web/index.html", "web/app.js", "web/app.css"]
            .into_iter()
            .map(|path| ManagementResource {
                path: path.into(),
                public: false,
            })
            .collect(),
        pages: vec![ManagementPage {
            id: "monitor".into(),
            title: "账号 RPM 监控".into(),
            description: Some("查看每个上游账号最近 60 秒的请求用量和当前排队情况".into()),
            entry: "web/index.html".into(),
            icon: None,
        }],
        callbacks: vec![],
    }
}

#[derive(Serialize)]
struct Account {
    id: String,
    name: String,
    provider: String,
    enabled: bool,
}

async fn accounts(host: &HostClient) -> Result<Vec<Account>, PluginFault> {
    let mut rows = Vec::new();
    let mut cursor = None;
    loop {
        let page = host
            .account_facts(AccountFactsQuery {
                provider_id: None,
                cursor,
                limit: 200,
            })
            .await?;
        rows.extend(page.accounts.into_iter().map(|item| Account {
            id: item.account_id,
            name: item.name,
            provider: item.provider_id,
            enabled: item.enabled,
        }));
        cursor = page.next_cursor;
        if cursor.is_none() {
            return Ok(rows);
        }
    }
}

pub(super) async fn handle(
    call: TypedCall<ManagementRequest>,
    limiter: Arc<Limiter>,
) -> Result<TypedReply<ManagementResponse>, PluginFault> {
    let request = &call.request;
    if request.method != "GET" || !request.query.is_empty() || !call.payload.is_empty() {
        return Err(PluginFault::new(
            ErrorCode::InvalidInput,
            "监控查询不接受额外参数",
        ));
    }
    let payload = match request.path.as_str() {
        "api/accounts" => serde_json::to_vec(&accounts(&call.host).await?),
        "api/usage" => serde_json::to_vec(&limiter.snapshot()),
        _ => return Err(PluginFault::new(ErrorCode::Unsupported, "未知监控接口")),
    }
    .map_err(|_| PluginFault::new(ErrorCode::Fault, "无法生成监控数据"))?;
    Ok(TypedReply::new(ManagementResponse {
        status: 200,
        content_type: JSON.into(),
        headers: vec![],
    })
    .with_payload(payload))
}
