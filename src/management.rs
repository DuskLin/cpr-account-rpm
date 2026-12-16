//! 通过管理桥提供账号目录、限流范围和实时用量

use std::sync::Arc;

use crate::scope::Runtime;
use account_rpm::{AccountScope, Selection};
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
        routes: [
            ("GET", "api/accounts"),
            ("GET", "api/usage"),
            ("POST", "api/scope"),
        ]
        .into_iter()
        .map(|(method, path)| ManagementRoute {
            method: method.into(),
            path: path.into(),
            request_content_types: if method == "POST" {
                vec![JSON.into()]
            } else {
                vec![]
            },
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
            description: Some("选择适用账号，查看最近 60 秒的请求用量和当前排队情况".into()),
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

type Response = Result<TypedReply<ManagementResponse>, PluginFault>;

fn reply(status: u16, body: &impl Serialize) -> Response {
    let payload = serde_json::to_vec(body)
        .map_err(|_| PluginFault::new(ErrorCode::Fault, "无法生成监控数据"))?;
    Ok(TypedReply::new(ManagementResponse {
        status,
        content_type: JSON.into(),
        headers: vec![],
    })
    .with_payload(payload))
}

fn error(status: u16, message: &str) -> Response {
    reply(status, &serde_json::json!({"message":message}))
}

async fn save_scope(host: &HostClient, runtime: &Runtime, payload: &[u8]) -> Response {
    let Ok(selection) = serde_json::from_slice::<Selection>(payload) else {
        return error(400, "适用账号格式无效");
    };
    if !selection.scope.valid() {
        return error(400, "请选择至少一个有效账号");
    }
    if let AccountScope::Selected { account_ids } = &selection.scope {
        let rows = accounts(host).await?;
        let known = rows
            .iter()
            .map(|account| account.id.as_str())
            .collect::<std::collections::HashSet<_>>();
        if !account_ids.iter().all(|id| known.contains(id.as_str())) {
            return error(400, "所选账号已不在目录中，请刷新后重新选择");
        }
    }
    match runtime.save(host, selection).await {
        Ok(limiter) => reply(200, &limiter.snapshot()),
        Err(fault) => match fault.code {
            ErrorCode::Conflict => error(409, "适用账号已被其他页面修改，请重新加载后再编辑"),
            ErrorCode::Capacity => error(400, "已超出插件存储容量，请减少所选账号"),
            _ => error(503, "无法确认保存结果，请刷新后核对适用账号"),
        },
    }
}

pub(super) async fn handle(call: TypedCall<ManagementRequest>, runtime: Arc<Runtime>) -> Response {
    let request = &call.request;
    if !request.query.is_empty() || (request.method == "GET" && !call.payload.is_empty()) {
        return error(400, "监控查询不接受额外参数");
    }
    match (request.method.as_str(), request.path.as_str()) {
        ("GET", "api/accounts") => reply(200, &accounts(&call.host).await?),
        ("GET", "api/usage") => reply(200, &runtime.limiter(&call.host).await?.snapshot()),
        ("POST", "api/scope") => save_scope(&call.host, &runtime, &call.payload).await,
        _ => error(404, "未知监控接口"),
    }
}
